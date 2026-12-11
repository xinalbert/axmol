//! Maps computed secondary structure to molecular representations.

use axmol_core::{CoordinateFrame, ResidueKey, Topology};
use axmol_io::SecondaryStructureKind;

use axmol_analysis::dssp::ResidueState;
pub use axmol_analysis::dssp::{Assignment, calculate};

use super::{Annotation, index};

pub(super) fn annotate(assignment: &Assignment, shapes: &mut [Option<Annotation>]) {
    let mut segment = 0;
    for chain in assignment.segments() {
        let mut previous: Option<(usize, SecondaryStructureKind)> = None;
        for key in chain {
            let slot = index(key);
            let shape = match assignment.state(key) {
                Some(ResidueState::Complete { code, .. }) => match code.as_char() {
                    'H' | 'G' | 'I' | 'P' => Some(SecondaryStructureKind::Helix),
                    'B' | 'E' => Some(SecondaryStructureKind::Strand),
                    _ => None,
                },
                _ => None,
            };
            if let Some(kind) = shape {
                if let Some((previous_slot, previous_kind)) = previous
                    && previous_kind == kind
                    && let Some(annotation) = &mut shapes[previous_slot]
                {
                    annotation.last = false;
                } else {
                    segment += 1;
                }
                shapes[slot] = Some(Annotation {
                    kind,
                    segment,
                    last: true,
                });
            }
            previous = shape.map(|kind| (slot, kind));
        }
    }
}

/// Assigns secondary structure and checks the background job's cancellation flag.
///
/// # Errors
///
/// Reports cancellation or incompatible input.
pub fn calculate_cancellable(
    topology: &Topology,
    frame: &CoordinateFrame,
    terminated: &[ResidueKey],
    cancel: &crate::jobs::Cancellation,
) -> Result<Assignment, String> {
    calculate(topology, frame, terminated, cancel.flag())
}

#[cfg(test)]
#[test]
fn annotations_map_dssp_codes_to_cartoon_shapes() {
    use std::sync::atomic::AtomicBool;

    use crate::{representation::Backbone, scene::Molecule};

    let pdb = include_str!("../../../axmol-io/tests/fixtures/rcsb/1crn.pdb");
    let imported = axmol_io::import_pdb_text(pdb).unwrap();
    let structure = &imported.structures()[0];
    let assignment = calculate(
        structure.topology(),
        &structure.frames()[0],
        structure.chain_terminations(0),
        &AtomicBool::default(),
    )
    .unwrap();
    let mut shapes = vec![None; 46];
    annotate(&assignment, &mut shapes);
    assert!(
        shapes[33].is_some_and(|shape| shape.kind == SecondaryStructureKind::Strand && shape.last)
    );
    assert!(shapes[41].is_some_and(|shape| shape.kind == SecondaryStructureKind::Helix));
    assert!(shapes[0].is_none());
    let molecule = Molecule::from_structure(structure, 0, "1CRN");
    let backbone = Backbone::build_frame(
        structure,
        0,
        &structure.frames()[0],
        &molecule,
        Some(&assignment),
    )
    .unwrap();
    assert!(!backbone.spans.is_empty());

    let other = axmol_io::import_pdb_text(pdb).unwrap();
    let other = &other.structures()[0];
    assert!(
        Backbone::build_frame(other, 0, &other.frames()[0], &molecule, Some(&assignment)).is_err()
    );
}
