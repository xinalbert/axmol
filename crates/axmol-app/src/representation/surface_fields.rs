//! Molecular inputs for surface fields, independent of the graphics backend.

use std::collections::BTreeMap;

use axmol_core::BondOrder;

#[cfg(any(feature = "offscreen", test))]
use crate::scene::{AtomView, cross, dot};
use crate::{
    jobs::Cancellation,
    representation::property_color::{ionizable_values, sasa},
    scene::{Molecule, SurfaceField},
};

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum SpatialField {
    Mlp,
    AromaticFaceEdge,
    IonizableSurface,
    SurfaceSasa,
}

#[derive(Clone, Debug)]
pub enum SurfaceFieldSource {
    Coulombic(Vec<f32>),
    Mlp(Vec<(usize, f32)>),
    AromaticFaceEdge(Vec<Vec<usize>>),
    IonizableSurface(Vec<(usize, f32)>),
    SurfaceSasa(Vec<(usize, f32)>),
}

impl SpatialField {
    pub fn prepare(
        self,
        molecule: &Molecule,
        cancel: &Cancellation,
    ) -> Result<SurfaceFieldSource, String> {
        match self {
            Self::Mlp => {
                let mut contributors = Vec::new();
                for (slot, atom) in molecule.atoms.iter().enumerate() {
                    if slot % 1024 == 0 {
                        cancel.check()?;
                    }
                    if let Some(coefficient) = lipophilicity(&atom.residue_name, &atom.name) {
                        contributors.push((slot, 100.0 * coefficient));
                    }
                    if contributors.len() > SurfaceField::MAX_ATOMS {
                        return Err(format!(
                            "MLP supports up to {} supported protein atoms per object",
                            SurfaceField::MAX_ATOMS
                        ));
                    }
                }
                if contributors.is_empty() {
                    return Err("MLP requires recognized protein heavy atoms".into());
                }
                Ok(SurfaceFieldSource::Mlp(contributors))
            }
            Self::AromaticFaceEdge => {
                let rings = aromatic_rings(molecule, cancel)?;
                if rings.is_empty() {
                    return Err(
                        "Aromatic Face / Edge requires a complete aromatic ring in the object"
                            .into(),
                    );
                }
                Ok(SurfaceFieldSource::AromaticFaceEdge(rings))
            }
            Self::IonizableSurface => {
                let sites = ionizable_values(molecule);
                let sites: Vec<_> = sites
                    .into_iter()
                    .enumerate()
                    .filter_map(|(slot, value)| match value {
                        Some(value) if value < 0.0 => Some((slot, -1.0)),
                        Some(value) if value > 0.0 => Some((slot, 1.0)),
                        _ => None,
                    })
                    .collect();
                bounded_samples(&sites, "Ionizability")?;
                Ok(SurfaceFieldSource::IonizableSurface(sites))
            }
            Self::SurfaceSasa => {
                let mask = vec![true; molecule.atoms.len()];
                let areas = sasa::areas(molecule, &mask, cancel)?;
                let samples: Vec<_> = areas
                    .into_iter()
                    .enumerate()
                    .filter_map(|(slot, area)| {
                        // The sampled area of one expanded atomic sphere fits in f32.
                        #[expect(clippy::cast_possible_truncation)]
                        let area = area? as f32;
                        Some((slot, area))
                    })
                    .collect();
                if samples.is_empty() {
                    return Err("Surface SASA has no supported contributors in this object".into());
                }
                Ok(SurfaceFieldSource::SurfaceSasa(samples))
            }
        }
    }
}

impl SurfaceFieldSource {
    pub const fn spatial_field(&self) -> Option<SpatialField> {
        match self {
            Self::Coulombic(_) => None,
            Self::Mlp(_) => Some(SpatialField::Mlp),
            Self::AromaticFaceEdge(_) => Some(SpatialField::AromaticFaceEdge),
            Self::IonizableSurface(_) => Some(SpatialField::IonizableSurface),
            Self::SurfaceSasa(_) => Some(SpatialField::SurfaceSasa),
        }
    }

    pub fn bytes(&self) -> usize {
        match self {
            Self::Coulombic(charges) => std::mem::size_of_val(charges.as_slice()),
            Self::Mlp(atoms) | Self::IonizableSurface(atoms) | Self::SurfaceSasa(atoms) => {
                std::mem::size_of_val(atoms.as_slice())
            }
            Self::AromaticFaceEdge(rings) => {
                std::mem::size_of_val(rings.as_slice())
                    + rings
                        .iter()
                        .map(|ring| std::mem::size_of_val(ring.as_slice()))
                        .sum::<usize>()
            }
        }
    }
}

fn bounded_samples(samples: &[(usize, f32)], name: &str) -> Result<(), String> {
    if samples.len() > SurfaceField::MAX_ATOMS {
        return Err(format!(
            "{name} supports up to {} contributors per object",
            SurfaceField::MAX_ATOMS
        ));
    }
    if samples.is_empty() {
        return Err(format!(
            "{name} has no supported contributors in this object"
        ));
    }
    Ok(())
}

// Ghose et al. (1998), DOI 10.1021/jp980230o. Heavy-atom coefficients with the
// attached hydrogen contributions folded in, cross-checked against ChimeraX
// ce6f2b3fe31388d98a76a9a435da8a91a61179bb, defaults.fidatadefault.
#[expect(
    clippy::too_many_lines,
    reason = "keep the residue coefficient table together"
)]
fn lipophilicity(residue: &str, atom: &str) -> Option<f32> {
    let residue = match residue {
        "HID" | "HIE" | "HIP" => "HIS",
        "CYX" => "CYS",
        other => other,
    };
    let side_chain = match residue {
        "ALA" => &[("CB", 0.4395)][..],
        "ARG" => &[
            ("CB", 0.3212),
            ("CG", 0.3212),
            ("CD", 0.0116),
            ("CZ", 0.5142),
            ("NE", -0.1425),
            ("NH1", -0.5995),
            ("NH2", -0.5995),
        ],
        "ASN" => &[
            ("CB", 0.0348),
            ("CG", -0.1002),
            ("ND2", -0.7185),
            ("OD1", -0.0233),
        ],
        "ASP" => &[
            ("CB", 0.0348),
            ("CG", -0.1002),
            ("OD1", -0.4087),
            ("OD2", -0.4087),
        ],
        "CYS" => &[("CB", 0.0116), ("SG", 0.5110)],
        "GLN" => &[
            ("CB", 0.3212),
            ("CG", 0.0348),
            ("CD", -0.1002),
            ("NE2", -0.7185),
            ("OE1", -0.0233),
        ],
        "GLU" => &[
            ("CB", 0.3212),
            ("CG", 0.0348),
            ("CD", -0.1002),
            ("OE1", -0.4087),
            ("OE2", -0.4087),
        ],
        "GLY" | "UNK" => &[],
        "HIS" => &[
            ("CB", 0.0348),
            ("CG", 0.2361),
            ("CD2", 0.5185),
            ("CE1", 0.1443),
            ("ND1", -0.2660),
            ("NE2", -0.2660),
        ],
        "HYP" => &[
            ("CB", 0.3212),
            ("CG", -0.0504),
            ("CD", 0.0116),
            ("OD1", -0.4603),
        ],
        "ILE" => &[
            ("CB", -0.0015),
            ("CG1", 0.4562),
            ("CG2", 0.6420),
            ("CD1", 0.6420),
        ],
        "LEU" => &[
            ("CB", 0.3212),
            ("CG", 0.0660),
            ("CD1", 0.6420),
            ("CD2", 0.6420),
        ],
        "LYS" => &[
            ("CB", 0.3212),
            ("CG", 0.4562),
            ("CD", 0.4562),
            ("CE", 0.0116),
            ("NZ", -0.8535),
        ],
        "MET" => &[
            ("CB", 0.3212),
            ("CG", 0.0116),
            ("CE", 0.1023),
            ("SD", 0.5906),
        ],
        "MSE" => &[
            ("CB", 0.3212),
            ("CG", 0.0116),
            ("CE", 0.1023),
            ("SE", 0.6601),
        ],
        "PCA" => &[
            ("CB", 0.3212),
            ("CG", 0.0348),
            ("CD", -0.1002),
            ("OE", -0.0233),
        ],
        "PHE" => &[
            ("CB", 0.3212),
            ("CG", 0.1492),
            ("CD1", 0.3050),
            ("CD2", 0.3050),
            ("CE1", 0.3050),
            ("CE2", 0.3050),
            ("CZ", 0.3050),
        ],
        "PRO" => &[("CB", 0.3212), ("CG", 0.3212), ("CD", 0.0116)],
        "SER" => &[("CB", 0.0116), ("OG", -0.4603)],
        "THR" => &[("CB", -0.0514), ("CG2", 0.4395), ("OG1", -0.4603)],
        "TRP" => &[
            ("CB", 0.0348),
            ("CG", 0.1492),
            ("CD1", 0.5185),
            ("CD2", 0.1492),
            ("CE2", 0.1539),
            ("CE3", 0.3050),
            ("CH2", 0.3050),
            ("CZ2", 0.3050),
            ("CZ3", 0.3050),
            ("NE1", 0.0223),
        ],
        "TYR" => &[
            ("CB", 0.3212),
            ("CG", 0.1492),
            ("CD1", 0.3050),
            ("CD2", 0.3050),
            ("CE1", 0.3050),
            ("CE2", 0.3050),
            ("CZ", 0.1539),
            ("OH", -0.1163),
        ],
        "VAL" => &[("CB", -0.0015), ("CG1", 0.6420), ("CG2", 0.6420)],
        "ACE" => {
            return match atom {
                "C" => Some(-0.1002),
                "CH3" => Some(0.0099),
                "O" => Some(-0.0233),
                _ => None,
            };
        }
        "NME" => {
            return match atom {
                "N" => Some(-0.6149),
                "C" => Some(0.1023),
                _ => None,
            };
        }
        "NH2" => return (atom == "N").then_some(-0.7185),
        _ => return None,
    };
    match atom {
        "C" => Some(-0.1002),
        "CA" if residue == "GLY" => Some(-0.2018),
        "CA" => Some(-0.1571),
        "O" => Some(-0.0233),
        "N" if matches!(residue, "PRO" | "HYP") => Some(-0.5113),
        "N" => Some(-0.6149),
        _ => side_chain
            .iter()
            .find_map(|&(name, value)| (atom == name).then_some(value)),
    }
}

pub(super) fn protein_rings(residue: &str) -> &'static [&'static [&'static str]] {
    match residue {
        "PHE" | "TYR" => &[&["CG", "CD1", "CE1", "CZ", "CE2", "CD2"]],
        "HIS" | "HID" | "HIE" | "HIP" => &[&["CG", "ND1", "CE1", "NE2", "CD2"]],
        "TRP" => &[
            &["CG", "CD1", "NE1", "CE2", "CD2"],
            &["CD2", "CE2", "CZ2", "CH2", "CZ3", "CE3"],
        ],
        _ => &[],
    }
}

fn aromatic_rings(molecule: &Molecule, cancel: &Cancellation) -> Result<Vec<Vec<usize>>, String> {
    let mut protein = BTreeMap::new();
    let mut graph = BTreeMap::<usize, Vec<usize>>::new();
    for (slot, atom) in molecule.atoms.iter().enumerate() {
        if slot % 1024 == 0 {
            cancel.check()?;
        }
        if !protein_rings(&atom.residue_name).is_empty() {
            protein
                .entry(atom.residue_key)
                .or_insert_with(Vec::new)
                .push(slot);
        }
    }
    let mut rings = Vec::new();
    for slots in protein.values() {
        let residue = &molecule.atoms[slots[0]].residue_name;
        for names in protein_rings(residue) {
            let ring = names
                .iter()
                .map(|name| {
                    slots
                        .iter()
                        .copied()
                        .find(|&slot| molecule.atoms[slot].name == *name)
                })
                .collect::<Option<Vec<_>>>();
            if let Some(ring) = ring {
                rings.push(ring);
            }
        }
    }
    for bond in &molecule.bonds {
        if bond.order == BondOrder::Aromatic
            && ![bond.a, bond.b].into_iter().any(|slot| {
                protein_rings(&molecule.atoms[slot].residue_name)
                    .iter()
                    .any(|ring| ring.contains(&molecule.atoms[slot].name.as_str()))
            })
        {
            graph.entry(bond.a).or_default().push(bond.b);
            graph.entry(bond.b).or_default().push(bond.a);
        }
    }
    for &start in graph.keys() {
        cancel.check()?;
        find_aromatic_cycles(&graph, start, &mut vec![start], &mut rings);
        if rings.len() > SurfaceField::MAX_ATOMS {
            return Err(format!(
                "Aromatic Face / Edge supports up to {} rings per object",
                SurfaceField::MAX_ATOMS
            ));
        }
    }
    if rings.len() > SurfaceField::MAX_ATOMS {
        return Err(format!(
            "Aromatic Face / Edge supports up to {} rings per object",
            SurfaceField::MAX_ATOMS
        ));
    }
    Ok(rings)
}

// Enumerate simple, chordless aromatic cycles of five or six bonds, once each.
fn find_aromatic_cycles(
    graph: &BTreeMap<usize, Vec<usize>>,
    start: usize,
    path: &mut Vec<usize>,
    rings: &mut Vec<Vec<usize>>,
) {
    let end = path[path.len() - 1];
    let neighbors = &graph[&end];
    if neighbors.len() > 3 || rings.len() > SurfaceField::MAX_ATOMS {
        return;
    }
    if path.len() > 2 && neighbors.contains(&start) {
        if path.len() >= 5 && path[1] < end {
            rings.push(path.clone());
        }
        return;
    }
    if path.len() == 6 {
        return;
    }
    for &next in neighbors {
        if next > start
            && !path.contains(&next)
            && !path[1..path.len().saturating_sub(1).max(1)]
                .iter()
                .any(|earlier| graph[&next].contains(earlier))
        {
            path.push(next);
            find_aromatic_cycles(graph, start, path, rings);
            path.pop();
        }
    }
}

#[cfg(any(feature = "offscreen", test))]
pub(crate) fn ring_plane(ring: &[usize], atoms: &[AtomView]) -> Option<([f32; 3], [f32; 3])> {
    if !ring.iter().all(|&slot| atoms[slot].present) {
        return None;
    }
    let mut center = [0.0; 3];
    for &slot in ring {
        for (sum, coordinate) in center.iter_mut().zip(atoms[slot].pos) {
            *sum += coordinate;
        }
    }
    let divisor = if ring.len() == 5 { 5.0 } else { 6.0 };
    center = center.map(|sum| sum / divisor);
    let relative = |slot: usize| std::array::from_fn(|axis| atoms[slot].pos[axis] - center[axis]);
    let mut normal = [0.0; 3];
    for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        for (sum, coordinate) in normal.iter_mut().zip(cross(relative(a), relative(b))) {
            *sum += coordinate;
        }
    }
    let length = dot(normal, normal).sqrt();
    (length.is_finite() && length > 1e-5).then(|| (center, normal.map(|value| value / length)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mlp_distinguishes_atoms_within_one_amino_acid() {
        assert!((lipophilicity("LYS", "NZ").unwrap() + 0.8535).abs() < 1e-6);
        assert!((lipophilicity("LYS", "CG").unwrap() - 0.4562).abs() < 1e-6);
        assert!(lipophilicity("LYS", "HZ1").is_none());
        assert!(lipophilicity("HOH", "O").is_none());
    }

    #[test]
    fn explicit_fused_aromatic_rings_have_two_separate_planes() {
        let graph = BTreeMap::from([
            (0, vec![1, 4, 5]),
            (1, vec![0, 2, 8]),
            (2, vec![1, 3]),
            (3, vec![2, 4]),
            (4, vec![3, 0]),
            (5, vec![0, 6]),
            (6, vec![5, 7]),
            (7, vec![6, 8]),
            (8, vec![7, 1]),
        ]);
        let mut rings = Vec::new();
        for &start in graph.keys() {
            find_aromatic_cycles(&graph, start, &mut vec![start], &mut rings);
        }
        assert_eq!(rings, [vec![0, 1, 2, 3, 4], vec![0, 1, 8, 7, 6, 5]]);
        let structure = axmol_io::import_text(
            axmol_io::ImportFormat::Xyz,
            "5\nplanar ring\nC 2 1 3\nC 1 2 3\nC 0 1 3\nC 0 0 3\nC 1 0 3\n",
        )
        .unwrap();
        let mut molecule = Molecule::from_structure(&structure.structures()[0], 0, "ring");
        let (center, normal) = ring_plane(&rings[0], &molecule.atoms).unwrap();
        assert!(
            center
                .into_iter()
                .zip([0.8, 0.8, 3.0])
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        assert!((normal[2].abs() - 1.0).abs() < 1e-6);
        molecule.atoms[1].present = false;
        assert!(ring_plane(&rings[0], &molecule.atoms).is_none());
    }
}
