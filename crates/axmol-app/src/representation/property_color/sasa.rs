//! Solvent-accessible area estimated by sampling expanded atomic spheres.

use std::{collections::HashMap, f64::consts::PI};

use crate::{jobs::Cancellation, scene::Molecule, surface::SurfaceKind};

const SAMPLES: u32 = 960;

#[derive(Clone, Copy)]
struct Sphere {
    center: [f64; 3],
    radius: f64,
}

type Cell = [i64; 3];

#[expect(
    clippy::cast_possible_truncation,
    reason = "integer cells from finite model coordinates"
)]
fn cell(center: [f64; 3], width: f64) -> Cell {
    center.map(|value| (value / width).floor() as i64)
}

fn directions(samples: u32) -> Vec<[f64; 3]> {
    let angle = PI * (3.0 - 5.0_f64.sqrt());
    (0..samples)
        .map(|index| {
            let index = f64::from(index);
            let z = 1.0 - (2.0 * index + 1.0) / f64::from(samples);
            let radial = (1.0 - z * z).sqrt();
            let (sine, cosine) = (angle * index).sin_cos();
            [radial * cosine, radial * sine, z]
        })
        .collect()
}

pub(in crate::representation) fn areas(
    molecule: &Molecule,
    selected: &[bool],
    cancel: &Cancellation,
) -> Result<Vec<Option<f64>>, String> {
    areas_at_resolution(molecule, selected, cancel, SAMPLES)
}

fn areas_at_resolution(
    molecule: &Molecule,
    selected: &[bool],
    cancel: &Cancellation,
    samples: u32,
) -> Result<Vec<Option<f64>>, String> {
    let spheres: Vec<_> = molecule
        .atoms
        .iter()
        .map(|atom| {
            (atom.present && atom.z != 0 && atom.vdw.is_finite() && atom.vdw > 0.0).then(|| {
                Sphere {
                    center: atom.pos.map(f64::from),
                    radius: f64::from(atom.vdw) + f64::from(SurfaceKind::Sas.probe_radius()),
                }
            })
        })
        .collect();
    let width = 2.0
        * spheres
            .iter()
            .flatten()
            .map(|sphere| sphere.radius)
            .fold(1.0_f64, f64::max);
    let mut cells: HashMap<Cell, Vec<usize>> = HashMap::new();
    for (slot, sphere) in spheres.iter().enumerate() {
        if slot.is_multiple_of(1024) {
            cancel.check()?;
        }
        if let Some(sphere) = sphere {
            cells
                .entry(cell(sphere.center, width))
                .or_default()
                .push(slot);
        }
    }

    let directions = directions(samples);
    let mut areas = vec![None; spheres.len()];
    let mut neighbors = Vec::new();
    'atoms: for (slot, sphere) in spheres.iter().enumerate() {
        if slot.is_multiple_of(32) {
            cancel.check()?;
        }
        let Some(sphere) = sphere.filter(|_| selected[slot]) else {
            continue;
        };
        neighbors.clear();
        let [x, y, z] = cell(sphere.center, width);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let neighbor = [
                        x.saturating_add(dx),
                        y.saturating_add(dy),
                        z.saturating_add(dz),
                    ];
                    if let Some(slots) = cells.get(&neighbor) {
                        for &other in slots {
                            let candidate = spheres[other].expect("indexed occupied sphere");
                            if other == slot {
                                continue;
                            }
                            let displacement: [f64; 3] =
                                std::array::from_fn(|i| candidate.center[i] - sphere.center[i]);
                            let distance_squared: f64 = displacement.iter().map(|d| d * d).sum();
                            let radius_gap = candidate.radius - sphere.radius;
                            if radius_gap > 0.0 && distance_squared <= radius_gap.powi(2)
                                || distance_squared == 0.0 && radius_gap == 0.0 && other < slot
                            {
                                areas[slot] = Some(0.0);
                                continue 'atoms;
                            }
                            if distance_squared > radius_gap.powi(2)
                                && distance_squared < (sphere.radius + candidate.radius).powi(2)
                            {
                                // A sphere covers directions inside a spherical cap.
                                let threshold = (distance_squared + sphere.radius.powi(2)
                                    - candidate.radius.powi(2))
                                    / (2.0 * sphere.radius);
                                neighbors.push((displacement, threshold));
                            }
                        }
                    }
                }
            }
        }
        let mut visible = 0;
        for direction in &directions {
            if !neighbors.iter().any(|(delta, threshold)| {
                delta[0] * direction[0] + delta[1] * direction[1] + delta[2] * direction[2]
                    > *threshold
            }) {
                visible += 1;
            }
        }
        areas[slot] =
            Some(4.0 * PI * sphere.radius.powi(2) * f64::from(visible) / f64::from(samples));
    }
    Ok(areas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_io::{ImportFormat, import_text};

    #[test]
    fn solvent_area_matches_isolated_sphere_and_overlap_approximation() {
        let structures =
            import_text(ImportFormat::Xyz, "2\ncarbon spheres\nC 0 0 0\nC 3 0 0\n").unwrap();
        let structure = &structures.structures()[0];
        let mut molecule = Molecule::from_frame(structure, structure.frames().first(), "carbon");
        let radius = f64::from(molecule.atoms[0].vdw) + f64::from(SurfaceKind::Sas.probe_radius());
        let cancel = Cancellation::default();
        molecule.visible[1] = false;
        let areas_both_present = areas(&molecule, &[true, false], &cancel).unwrap();
        let cap_height = radius - 1.5;
        let expected = 4.0 * PI * radius.powi(2) - 2.0 * PI * radius * cap_height;
        let measured = areas_both_present[0].unwrap();
        assert!(
            (measured - expected).abs() < 3.0,
            "{measured} vs {expected}"
        );
        assert!(areas_both_present[1].is_none());
        molecule.atoms[1].present = false;
        let isolated = areas(&molecule, &[true, true], &cancel).unwrap();
        assert!((isolated[0].unwrap() - 4.0 * PI * radius.powi(2)).abs() < 1e-10);
        assert!(isolated[1].is_none());
    }
}

#[cfg(test)]
#[test]
#[ignore = "writes reference comparison inputs to AXMOL_SASA_QA"]
fn export_qa_inputs() {
    let folder = std::env::var("AXMOL_SASA_QA").unwrap();
    for (name, pdb) in [
        (
            "1crn",
            include_str!("../../../../axmol-io/tests/fixtures/rcsb/1crn.pdb"),
        ),
        ("1tii", include_str!("../../../assets/1tii.pdb")),
    ] {
        use std::{fs::File, io::Write as _};
        let result = axmol_io::import_text(axmol_io::ImportFormat::Pdb, pdb).unwrap();
        let structure = &result.structures()[0];
        let molecule = Molecule::from_frame(structure, structure.frames().first(), name);
        let selected = vec![true; molecule.atoms.len()];
        let values = [256, 512, 960].map(|samples| {
            areas_at_resolution(&molecule, &selected, &Cancellation::default(), samples).unwrap()
        });
        let mut output = File::create(format!("{folder}/{name}.tsv")).unwrap();
        for (slot, atom) in molecule.atoms.iter().enumerate() {
            if let [Some(a), Some(b), Some(c)] = values.each_ref().map(|column| column[slot]) {
                let [x, y, z] = atom.pos.map(f64::from);
                writeln!(
                    output,
                    "{x:.17}\t{y:.17}\t{z:.17}\t{:.17}\t{}\t{a:.12}\t{b:.12}\t{c:.12}",
                    f64::from(atom.vdw),
                    atom.residue_key.get()
                )
                .unwrap();
            }
        }
    }
}
