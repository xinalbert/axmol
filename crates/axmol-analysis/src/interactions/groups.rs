use super::{
    AtomicBool, BTreeMap, HashMap, Interaction, InteractionError, Kind, Point, Ring, Site, Status,
    distance, linked, pairs,
};
use crate::elements::vdw_radius;

pub(super) fn clash(a: &Site<'_>, b: &Site<'_>) -> bool {
    match (vdw_radius(a.z), vdw_radius(b.z)) {
        (Some(x), Some(y)) => distance(a.p, b.p) < 0.75 * (f64::from(x) + f64::from(y)),
        _ => false,
    }
}

pub(super) fn center(s: &[Site<'_>], ids: &[usize]) -> Point {
    #[allow(clippy::cast_precision_loss)] // Group size is bounded by one residue.
    let n = ids.len() as f64;
    std::array::from_fn(|k| ids.iter().map(|&i| s[i].p[k] / n).sum())
}

#[derive(Clone, Copy)]
enum Role {
    Charge(i8, bool),
    Alkyl,
    Ring(usize),
}
struct Group {
    ids: Vec<usize>,
    center: Point,
    role: Role,
}

fn charges(s: &[Site<'_>]) -> Vec<Group> {
    let mut groups = Vec::new();
    let mut used = vec![false; s.len()];
    let mut named = BTreeMap::new();
    for (i, a) in s.iter().enumerate() {
        if matches!(
            (a.comp, a.name),
            ("ARG", "CZ" | "NH1" | "NH2" | "NE")
                | ("ASP", "CG" | "OD1" | "OD2")
                | ("GLU", "CD" | "OE1" | "OE2")
        ) {
            named.entry(a.res).or_insert_with(Vec::new).push(i);
        }
    }
    let mut add = |ids: Vec<usize>| {
        if ids.iter().any(|&i| used[i]) {
            return;
        }
        let mut explicit = 0i32;
        let mut inferred = 0i32;
        for &i in &ids {
            used[i] = true;
            explicit += i32::from(s[i].formal.unwrap_or_default());
            inferred += i32::from(s[i].charge);
        }
        let sign = if explicit != 0 { explicit } else { inferred };
        if sign != 0 {
            groups.push(Group {
                center: center(s, &ids),
                ids,
                role: Role::Charge(if sign > 0 { 1 } else { -1 }, explicit != 0),
            });
        }
    };
    for ids in named.into_values() {
        add(ids);
    }
    for (i, a) in s.iter().enumerate().filter(|(_, a)| matches!(a.z, 6 | 15)) {
        for (element, count, sign) in [(8, 2, -1), (7, 3, 1), (8, 4, -1)] {
            if (a.z == 15) != (count == 4) {
                continue;
            }
            let mut ids: Vec<_> = a
                .neighbors
                .iter()
                .map(|&(j, _)| j)
                .filter(|&j| s[j].res == a.res && s[j].z == element)
                .collect();
            if ids.len() == count && ids.iter().any(|&j| s[j].charge.signum() == sign) {
                ids.push(i);
                ids.sort_unstable();
                add(ids);
            }
        }
    }
    for (i, a) in s.iter().enumerate() {
        if a.charge != 0 {
            add(vec![i]);
        }
    }
    groups
}

fn alkyl(s: &[Site<'_>], rings: &[Ring]) -> Vec<Group> {
    let mut available: Vec<_> = s.iter().map(|a| a.alkyl(s)).collect();
    for &i in rings.iter().flat_map(|r| &r.members) {
        available[i] = false;
    }
    let mut groups = Vec::new();
    for i in 0..s.len() {
        if !std::mem::take(&mut available[i]) {
            continue;
        }
        let mut ids = vec![i];
        let mut cursor = 0;
        while cursor < ids.len() {
            for &(j, _) in &s[ids[cursor]].neighbors {
                if s[i].res == s[j].res && std::mem::take(&mut available[j]) {
                    ids.push(j);
                }
            }
            cursor += 1;
        }
        ids.sort_unstable();
        groups.push(Group {
            center: center(s, &ids),
            ids,
            role: Role::Alkyl,
        });
    }
    groups
}

pub(super) fn perceive(s: &[Site<'_>], rings: &[Ring]) -> Vec<super::features::FeatureGroup> {
    use super::features::{FeatureGroup, GroupKind};
    charges(s)
        .into_iter()
        .chain(alkyl(s, rings))
        .filter_map(|group| {
            let kind = match group.role {
                Role::Charge(sign, known) => GroupKind::Charge {
                    sign,
                    explicit: known,
                },
                Role::Alkyl => GroupKind::Alkyl,
                Role::Ring(_) => return None,
            };
            Some(FeatureGroup {
                kind,
                atoms: group.ids.into_iter().map(|i| s[i].key).collect(),
            })
        })
        .collect()
}

fn evaluate(s: &[Site<'_>], rings: &[Ring], a: &Group, b: &Group, d: f64) -> Option<Interaction> {
    use Role::{Alkyl, Charge, Ring};
    if s[a.ids[0]].res == s[b.ids[0]].res {
        return None;
    }
    let metal = a.ids.iter().chain(&b.ids).any(|&i| s[i].metal());
    let mut off_axis = false;
    let (kind, known, angle) = match (a.role, b.role) {
        (Charge(x, k), Charge(y, l)) if d <= 5.5 && !metal => (
            if x == y {
                Kind::ElectrostaticRepulsion
            } else {
                Kind::SaltBridge
            },
            k && l,
            None,
        ),
        (Charge(x, k), Ring(r)) if d >= 2. => {
            let angle = rings[r].axis(a.center, d);
            off_axis = d > 6. || angle > 30.;
            if off_axis && (x < 0 || metal || angle > 45.) {
                return None;
            }
            (
                if x > 0 { Kind::CationPi } else { Kind::AnionPi },
                x > 0 && k && !metal && !off_axis,
                Some(angle),
            )
        }
        (Alkyl, Alkyl) if d <= 5.5 => (Kind::AlkylAlkyl, true, None),
        (Alkyl, Ring(_)) if d <= 5.5 => (Kind::PiAlkyl, true, None),
        _ => return None,
    };
    let mut nearest = f64::INFINITY;
    for &i in &a.ids {
        for &j in &b.ids {
            if linked(s, i, j, 3) || clash(&s[i], &s[j]) {
                return None;
            }
            nearest = nearest.min(distance(s[i].p, s[j].p));
        }
    }
    if (matches!(a.role, Alkyl) && nearest > 4.5) || (off_axis && nearest > 5.5) {
        return None;
    }
    let mut participants = [a, b].map(|g| g.ids.iter().map(|&i| s[i].key).collect());
    if kind == Kind::PiAlkyl {
        participants.swap(0, 1);
    }
    Some(Interaction {
        kind,
        participants,
        status: if known {
            Status::Accepted
        } else {
            Status::Uncertain
        },
        site_fit: None,
        via: None,
        distance_angstrom: d,
        angle_degrees: angle,
    })
}

pub(super) fn detect(
    s: &[Site<'_>],
    rings: &[Ring],
    out: &mut Vec<Interaction>,
    flag: &AtomicBool,
) -> Result<(), InteractionError> {
    let residues: HashMap<_, _> = s.iter().map(|a| (a.key, a.res)).collect();
    let mut stacked = std::collections::HashSet::new();
    for event in out.iter().filter(|e| e.kind == Kind::BaseStacking) {
        for &a in &event.participants[0] {
            for &b in &event.participants[1] {
                stacked.insert((a, b));
                stacked.insert((b, a));
            }
        }
    }
    let mut shortest = BTreeMap::new();
    out.retain(|event| {
        if event.kind != Kind::Hydrophobic {
            return true;
        }
        if stacked.contains(&(event.participants[0][0], event.participants[1][0])) {
            return false;
        }
        let mut key = event.participants.each_ref().map(|p| residues[&p[0]]);
        key.sort_unstable();
        let best = shortest.entry(key).or_insert_with(|| event.clone());
        if event.distance_angstrom < best.distance_angstrom {
            best.clone_from(event);
        }
        false
    });
    out.extend(shortest.into_values());
    let mut groups = charges(s);
    groups.extend(alkyl(s, rings));
    groups.extend(rings.iter().enumerate().map(|(i, r)| Group {
        ids: r.members.clone(),
        center: r.center,
        role: Role::Ring(i),
    }));
    pairs(groups.iter().map(|g| g.center), 7., flag, |i, j, d| {
        if let Some(event) = evaluate(s, rings, &groups[i], &groups[j], d) {
            out.push(event);
        }
    })
}
