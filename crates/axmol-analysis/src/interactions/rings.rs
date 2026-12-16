use super::{
    AtomKey, AtomicBool, BTreeMap, BTreeSet, BondOrder, Interaction, InteractionError, Kind, Point,
    Site, Status, angle_degrees, check, distance, groups, linked,
};

pub(super) struct Ring {
    pub members: Vec<usize>,
    pub center: Point,
    normal: Point,
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn angle(cos: f64) -> f64 {
    cos.abs().min(1.).acos().to_degrees()
}

impl Ring {
    pub(super) fn axis(&self, p: Point, d: f64) -> f64 {
        angle(dot(sub(p, self.center), self.normal) / d)
    }
    fn nucleotide(&self, s: &[Site<'_>]) -> bool {
        matches!(
            s[self.members[0]].comp,
            "A" | "G" | "C" | "T" | "U" | "DA" | "DG" | "DC" | "DT" | "DU"
        )
    }
    fn new(members: Vec<usize>, s: &[Site<'_>]) -> Option<Self> {
        let n = match members.len() {
            5 => 5.,
            6 => 6.,
            _ => return None,
        };
        let center = std::array::from_fn(|k| members.iter().map(|&i| s[i].p[k] / n).sum());
        let mut normal = [0.; 3];
        for (&i, &j) in members.iter().zip(members.iter().cycle().skip(1)) {
            if !(1.1..=1.95).contains(&distance(s[i].p, s[j].p)) {
                return None;
            }
            let [x, y, z] = sub(s[i].p, center);
            let [u, v, w] = sub(s[j].p, center);
            normal[0] += y * w - z * v;
            normal[1] += z * u - x * w;
            normal[2] += x * v - y * u;
        }
        let length = dot(normal, normal).sqrt();
        if length < 1e-6 {
            return None;
        }
        let normal = normal.map(|x| x / length);
        if members
            .iter()
            .any(|&i| dot(sub(s[i].p, center), normal).abs() > 0.2)
        {
            return None;
        }
        Some(Self {
            members,
            center,
            normal,
        })
    }
    fn keys(&self, s: &[Site<'_>]) -> Vec<AtomKey> {
        self.members.iter().map(|&i| s[i].key).collect()
    }
    fn excluded(&self, s: &[Site<'_>], i: usize) -> bool {
        s[self.members[0]].res == s[i].res || self.members.iter().any(|&j| linked(s, i, j, 3))
    }
    pub(super) fn pair(&self, b: &Self, s: &[Site<'_>], base: bool) -> Option<Interaction> {
        let d = distance(self.center, b.center);
        if d < 2. || (!base && d > 5.5) || b.members.iter().any(|&i| self.excluded(s, i)) {
            return None;
        }
        let tilt = angle(dot(self.normal, b.normal));
        let delta = sub(self.center, b.center);
        let heights = [self.normal, b.normal].map(|n| dot(delta, n).abs());
        let kind = if base {
            if tilt > 30. || heights.iter().any(|&h| h > 1.5) {
                return None;
            }
            Kind::BasePair
        } else {
            // Parallel planes use the larger lateral offset, T-shaped pairs the smaller.
            let height = if tilt <= 30. {
                heights[0].min(heights[1])
            } else {
                heights[0].max(heights[1])
            };
            if (tilt > 30. && tilt < 60.)
                || d * d - height * height > 2.5 * 2.5
                || self
                    .members
                    .iter()
                    .any(|&i| b.members.iter().any(|&j| groups::clash(&s[i], &s[j])))
            {
                return None;
            }
            if tilt <= 30. && self.nucleotide(s) && b.nucleotide(s) {
                Kind::BaseStacking
            } else {
                Kind::PiStacking
            }
        };
        Some(Interaction {
            status: Status::Accepted,
            site_fit: None,
            kind,
            participants: [self.keys(s), b.keys(s)],
            via: None,
            distance_angstrom: d,
            angle_degrees: Some(tilt),
        })
    }
    pub(super) fn atom(&self, s: &[Site<'_>], i: usize, d: f64, out: &mut Vec<Interaction>) {
        let a = &s[i];
        if a.z != 6
            || a.charge != 0
            || d < 2.
            || self.excluded(s, i)
            || a.neighbors.iter().any(|&(_, o)| o == BondOrder::Aromatic)
            || self.members.iter().any(|&j| groups::clash(a, &s[j]))
        {
            return;
        }
        let axis = self.axis(a.p, d);
        let event = |kind, via, dist, deg| Interaction {
            status: Status::Accepted,
            site_fit: None,
            kind,
            participants: [vec![a.key], self.keys(s)],
            via,
            distance_angstrom: dist,
            angle_degrees: deg,
        };
        if axis <= 45. {
            for &(k, _) in &a.neighbors {
                let h = &s[k];
                let hd = distance(h.p, self.center);
                if h.z == 1
                    && (1.7..=4.1).contains(&hd)
                    && !self.members.iter().any(|&j| groups::clash(h, &s[j]))
                    && let Ok(deg) = angle_degrees([a.p, h.p, self.center])
                    && deg >= 160.
                {
                    out.push(event(Kind::PiSigma, Some(h.key), hd, Some(deg)));
                }
            }
        }
    }
}

fn templates(comp: &str) -> &'static [&'static str] {
    match comp {
        "PHE" | "TYR" => &["CG CD1 CE1 CZ CE2 CD2"],
        "TRP" => &["CG CD1 NE1 CE2 CD2", "CD2 CE2 CZ2 CH2 CZ3 CE3"],
        "HIS" | "HID" | "HIE" | "HIP" => &["CG ND1 CE1 NE2 CD2"],
        "A" | "G" | "DA" | "DG" => &["N1 C2 N3 C4 C5 C6", "C4 C5 N7 C8 N9"],
        "C" | "T" | "U" | "DC" | "DT" | "DU" => &["N1 C2 N3 C4 C5 C6"],
        _ => &[],
    }
}

// Only traverse explicit aromatic edges, starting at the smallest slot of a cycle.
fn cycles(s: &[Site<'_>], path: &mut Vec<usize>, found: &mut Vec<Vec<usize>>) {
    let start = path[0];
    let last = path[path.len() - 1];
    for &(j, order) in &s[last].neighbors {
        if order != BondOrder::Aromatic || s[j].res != s[start].res {
            continue;
        }
        if j == start && path.len() >= 5 && path[1] < last {
            found.push(path.clone());
        } else if j > start && path.len() < 6 && !path.contains(&j) {
            path.push(j);
            cycles(s, path, found);
            path.pop();
        }
    }
}

pub(super) fn find(s: &[Site<'_>], flag: &AtomicBool) -> Result<Vec<Ring>, InteractionError> {
    let mut residues = BTreeMap::new();
    let mut candidates = vec![];
    for (i, a) in s.iter().enumerate() {
        check(flag)?;
        if !templates(a.comp).is_empty() {
            residues.entry(a.res).or_insert_with(Vec::new).push(i);
        }
        if a.neighbors.iter().any(|&(_, o)| o == BondOrder::Aromatic) {
            cycles(s, &mut vec![i], &mut candidates);
        }
    }
    for ids in residues.values() {
        for template in templates(s[ids[0]].comp) {
            if let Some(ring) = template
                .split_whitespace()
                .map(|name| ids.iter().copied().find(|&i| s[i].name == name))
                .collect::<Option<Vec<_>>>()
            {
                candidates.push(ring);
            }
        }
    }
    let mut systems: BTreeMap<_, Vec<Ring>> = BTreeMap::new();
    for mut ring in candidates.into_iter().filter_map(|ids| Ring::new(ids, s)) {
        let local = systems.entry(s[ring.members[0]].res).or_default();
        let mut ids: BTreeSet<_> = ring.members.iter().copied().collect();
        let mut merged = false;
        local.retain(|other| {
            if other.members.iter().filter(|i| ids.contains(*i)).count() < 2
                || angle(dot(other.normal, ring.normal)) > 15.
            {
                return true;
            }
            ids.extend(&other.members);
            merged = true;
            false
        });
        if merged {
            ring.members = ids.into_iter().collect();
            ring.center = groups::center(s, &ring.members);
        }
        local.push(ring);
    }
    Ok(systems.into_values().flatten().collect())
}
