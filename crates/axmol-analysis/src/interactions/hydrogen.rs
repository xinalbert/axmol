//! Fixed-state standard protein hydrogen placement in Cartesian angstroms.
//! All atoms provide context. Only selected parents receive new hydrogen atoms.
//! No pH prediction, energy minimization, periodic images or heavy-atom motion.

use super::{InteractionError, Site, check, pairs, sites};
use axmol_core::{AtomKey, CoordinateFrame, PositionAngstrom as Point, Topology};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, PartialEq)]
pub struct Hydrogen {
    pub parent: AtomKey,
    pub name: &'static str,
    pub position: Point,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub additions: Vec<Hydrogen>,
    /// Sites with incomplete, degenerate or ambiguous local geometry.
    pub unresolved: Vec<AtomKey>,
}

fn standard(comp: &str) -> bool {
    matches!(
        comp,
        "ALA"
            | "ARG"
            | "ASN"
            | "ASP"
            | "CYS"
            | "CYX"
            | "CYM"
            | "GLN"
            | "GLU"
            | "GLY"
            | "HIS"
            | "HID"
            | "HIE"
            | "HIP"
            | "ILE"
            | "LEU"
            | "LYS"
            | "MET"
            | "PHE"
            | "PRO"
            | "SER"
            | "THR"
            | "TRP"
            | "TYR"
            | "VAL"
    )
}

// Name, expected heavy-neighbor count and PDB hydrogen names. HIS defaults to HIE.
fn template(a: &Site<'_>, peptide: bool, bridged: bool) -> Option<(usize, &'static str)> {
    if !standard(a.comp)
        || a.name.as_bytes().first().copied()
            != match a.z {
                6 => Some(b'C'),
                7 => Some(b'N'),
                8 => Some(b'O'),
                16 => Some(b'S'),
                _ => None,
            }
        || !matches!(a.z, 6 | 7 | 8 | 16)
    {
        return None;
    }
    Some(match (a.comp, a.name) {
        ("PRO", "N") if !peptide => (2, "H2 H3"),
        ("PRO", "N") => return None,
        (_, "N") if peptide => (2, "H"),
        (_, "N") => (1, "H1 H2 H3"),
        ("GLY", "CA") => (2, "HA2 HA3"),
        (_, "CA") => (3, "HA"),
        ("ALA", "CB") => (1, "HB1 HB2 HB3"),
        ("VAL" | "ILE" | "THR", "CB") => (3, "HB"),
        (_, "CB") => (2, "HB2 HB3"),
        ("ARG" | "GLN" | "GLU" | "LYS" | "MET" | "PRO", "CG") => (2, "HG2 HG3"),
        ("ARG" | "LYS" | "PRO", "CD") => (2, "HD2 HD3"),
        ("LYS", "CE") => (2, "HE2 HE3"),
        ("LYS", "NZ") => (1, "HZ1 HZ2 HZ3"),
        ("ARG", "NE") => (2, "HE"),
        ("ARG", "NH1") => (1, "HH11 HH12"),
        ("ARG", "NH2") => (1, "HH21 HH22"),
        ("ASN", "ND2") => (1, "HD21 HD22"),
        ("GLN", "NE2") => (1, "HE21 HE22"),
        ("CYS", "SG") if !bridged && a.charge >= 0 => (1, "HG"),
        ("SER", "OG") => (1, "HG"),
        ("THR", "OG1") => (1, "HG1"),
        ("TYR", "OH") => (1, "HH"),
        ("LEU", "CG") => (3, "HG"),
        ("ILE", "CG1") => (2, "HG12 HG13"),
        ("VAL", "CG1") => (1, "HG11 HG12 HG13"),
        ("VAL" | "ILE" | "THR", "CG2") => (1, "HG21 HG22 HG23"),
        ("ILE" | "LEU", "CD1") => (1, "HD11 HD12 HD13"),
        ("LEU", "CD2") => (1, "HD21 HD22 HD23"),
        ("MET", "CE") => (1, "HE1 HE2 HE3"),
        ("PHE" | "TYR" | "TRP", "CD1") | ("HID" | "HIP", "ND1") => (2, "HD1"),
        ("PHE" | "TYR" | "HIS" | "HID" | "HIE" | "HIP", "CD2") => (2, "HD2"),
        ("PHE" | "TYR" | "HIS" | "HID" | "HIE" | "HIP", "CE1") | ("TRP", "NE1") => (2, "HE1"),
        ("PHE" | "TYR", "CE2") | ("HIS" | "HIE" | "HIP", "NE2") => (2, "HE2"),
        ("PHE", "CZ") => (2, "HZ"),
        ("TRP", "CE3") => (2, "HE3"),
        ("TRP", "CZ2") => (2, "HZ2"),
        ("TRP", "CZ3") => (2, "HZ3"),
        ("TRP", "CH2") => (2, "HH2"),
        _ => return None,
    })
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mix(a: Point, x: f64, b: Point, y: f64) -> Point {
    std::array::from_fn(|i| x * a[i] + y * b[i])
}
fn cross([a, b, c]: Point, [d, e, f]: Point) -> Point {
    [b * f - c * e, c * d - a * f, a * e - b * d]
}
fn unit(v: Point) -> Option<Point> {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    (length > 1e-7).then(|| v.map(|x| x / length))
}

fn directions(
    center: Point,
    heavy: &[Point],
    count: usize,
    reference: Option<Point>,
) -> Option<Vec<Point>> {
    let vectors = heavy
        .iter()
        .map(|&p| unit(sub(p, center)))
        .collect::<Option<Vec<_>>>()?;
    let axis = unit(vectors.iter().fold([0.; 3], |sum, &v| sub(sum, v)))?;
    match vectors.as_slice() {
        [_] => {
            // A second-shell atom fixes the staggered torsion or the amide plane.
            let side = reference
                .and_then(|p| unit(cross(axis, sub(p, center))))
                .or_else(|| unit(cross(axis, [1., 0., 0.])))
                .or_else(|| unit(cross(axis, [0., 1., 0.])))?;
            let radial = cross(axis, side);
            let (cos, angles): (f64, &[f64]) = match count {
                2 => (0.5, &[0., 180.]),
                3 => (1. / 3., &[0., 120., 240.]),
                _ => (1. / 3., &[0.]),
            };
            Some(
                angles
                    .iter()
                    .map(|angle| {
                        let (sin_phi, cos_phi) = angle.to_radians().sin_cos();
                        mix(
                            axis,
                            cos,
                            mix(radial, cos_phi, side, sin_phi),
                            (1. - cos * cos).sqrt(),
                        )
                    })
                    .collect(),
            )
        }
        [u, v] if count == 2 => {
            let normal = unit(cross(*u, *v))?;
            Some(
                [-1., 1.]
                    .map(|sign| {
                        mix(
                            axis,
                            (1_f64 / 3.).sqrt(),
                            normal,
                            sign * (2_f64 / 3.).sqrt(),
                        )
                    })
                    .to_vec(),
            )
        }
        _ => Some(vec![axis]),
    }
}

fn neighbors(s: &[Site<'_>], cancelled: &AtomicBool) -> Result<Vec<Vec<usize>>, InteractionError> {
    let mut graph: Vec<Vec<_>> = s
        .iter()
        .map(|a| a.neighbors.iter().map(|&(i, _)| i).collect())
        .collect();
    pairs(s.iter().map(|a| a.p), 2.35, cancelled, |i, j, d| {
        let (a, b) = (&s[i], &s[j]);
        if graph[i].contains(&j) || d < 0.6 {
            return;
        }
        let names = (a.name, b.name);
        let peptide = matches!(names, ("N", "C") | ("C", "N")) && d <= 1.65;
        let bridge = names == ("SG", "SG") && d <= 2.35;
        if a.res != b.res && !peptide && !bridge {
            return;
        }
        let limit = match (a.z, b.z) {
            (1, 1) => return,
            (1, 16) | (16, 1) => 1.5,
            (1, _) | (_, 1) => 1.22,
            (16, 16) => 2.35,
            (16, _) | (_, 16) => 2.02,
            _ => 1.85,
        };
        if d <= limit {
            graph[i].push(j);
            graph[j].push(i);
        }
    })?;
    Ok(graph)
}

/// Plan missing hydrogens for selected heavy atoms. An empty selection adds none.
/// Uses a charged free N terminus, anionic Asp/Glu, protonated Lys/Arg, and
/// epsilon-protonated HIS unless an explicit variant or hydrogen indicates otherwise.
///
/// # Errors
/// Rejects foreign frames or atom keys, mixed conformers and cancellation.
pub fn plan(
    top: &Topology,
    frame: &CoordinateFrame,
    selected: &HashSet<AtomKey, impl std::hash::BuildHasher>,
    cancelled: &AtomicBool,
) -> Result<Plan, InteractionError> {
    check(cancelled)?;
    if !frame.is_compatible_with(top) {
        return Err(InteractionError::FrameTopologyMismatch);
    }
    for &key in selected {
        if top.atom(key).is_none() {
            return Err(InteractionError::UnknownAtom(key));
        }
    }
    let s = sites(top, frame, None, cancelled)?;
    let graph = neighbors(&s, cancelled)?;
    let names: HashMap<_, _> = top
        .atoms()
        .iter()
        .map(|a| ((a.residue(), a.name().trim()), a.key()))
        .collect();
    let mut result = Plan::default();
    for (i, a) in s.iter().enumerate() {
        check(cancelled)?;
        if !selected.contains(&a.key) || a.z == 1 {
            continue;
        }
        let heavy: Vec<_> = graph[i].iter().copied().filter(|&j| s[j].z != 1).collect();
        let peptide = heavy.iter().any(|&j| s[j].name == "C" && s[j].res != a.res);
        let bridged = heavy.iter().any(|&j| s[j].z == 16);
        let Some((required, labels)) = template(a, peptide, bridged) else {
            continue;
        };
        if a.comp == "HIS" && a.name == "NE2" && names.contains_key(&(a.res, "HD1")) {
            continue;
        }
        let existing: Vec<_> = graph[i].iter().copied().filter(|&j| s[j].z == 1).collect();
        let count = labels.split_whitespace().count();
        if existing.len() >= count {
            continue;
        }
        let mut missing = labels
            .split_whitespace()
            .filter(|&name| !names.contains_key(&(a.res, name)));
        let reference = heavy
            .first()
            .and_then(|&j| graph[j].iter().find(|&&k| k != i && s[k].z != 1))
            .map(|&k| s[k].p);
        let positions: Vec<_> = heavy.iter().map(|&j| s[j].p).collect();
        let Some(mut dirs) =
            directions(a.p, &positions, count, reference).filter(|_| heavy.len() == required)
        else {
            result.unresolved.push(a.key);
            continue;
        };
        for j in existing {
            let v = sub(s[j].p, a.p);
            if let Some((slot, _)) = dirs.iter().enumerate().min_by(|(_, u), (_, w)| {
                let error = |dir: Point| sub(dir, v).iter().map(|x| x * x).sum::<f64>();
                error(**u).total_cmp(&error(**w))
            }) {
                dirs.remove(slot);
            }
        }
        let length = match a.z {
            7 => 1.01,
            8 => 0.96,
            16 => 1.34,
            _ => 1.09,
        };
        for direction in dirs {
            let Some(name) = missing.next() else {
                result.unresolved.push(a.key);
                break;
            };
            result.additions.push(Hydrogen {
                parent: a.key,
                name,
                position: mix(a.p, 1., direction, length),
            });
        }
    }
    Ok(result)
}
