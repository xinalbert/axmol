//! Solvent-accessible areas for the displayed molecule.

use axmol_analysis::sasa::{AtomSphere, SasaOptions, calculate_spheres};

use crate::{jobs::Cancellation, scene::Molecule, surface::SurfaceKind};

pub(in crate::representation) fn areas(
    molecule: &Molecule,
    selected: &[bool],
    cancel: &Cancellation,
) -> Result<Vec<Option<f64>>, String> {
    areas_at_resolution(molecule, selected, cancel, SasaOptions::default().samples)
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
                AtomSphere {
                    center_angstrom: atom.pos.map(f64::from),
                    radius_angstrom: f64::from(atom.vdw),
                }
            })
        })
        .collect();
    calculate_spheres(
        &spheres,
        Some(selected),
        SasaOptions {
            probe_radius_angstrom: f64::from(SurfaceKind::Sas.probe_radius()),
            samples,
        },
        cancel.flag(),
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_io::{ImportFormat, import_text};
    use std::f64::consts::PI;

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
