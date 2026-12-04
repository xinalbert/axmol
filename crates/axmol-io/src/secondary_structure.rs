use std::collections::HashMap;

use axmol_core::{ChainKey, Residue, ResidueKey, Topology};

use crate::{ImportDiagnostic, ImportDiagnosticCode, ImportLocation};

/// A protein secondary-structure class declared by the input file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecondaryStructureKind {
    /// A protein helix, regardless of the source helix subclass.
    Helix,
    /// One strand of a beta sheet.
    Strand,
}

/// One source range. Adjacent strands retain separate entries and termini.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecondaryStructureSegment {
    /// Class of the annotated range.
    pub kind: SecondaryStructureKind,
    /// Resolved residues in sequence order, including both endpoints.
    pub residues: Vec<ResidueKey>,
    /// Source line of the record, relative to the imported file.
    pub location: ImportLocation,
}

#[derive(Debug)]
pub(crate) struct Endpoint {
    pub chain: String,
    pub sequence: String,
    pub insertion: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Annotation {
    pub kind: SecondaryStructureKind,
    pub line: usize,
    pub label: Option<[Endpoint; 2]>,
    pub author: Option<[Endpoint; 2]>,
}

pub(crate) fn resolve(
    topology: &Topology,
    annotations: &[Annotation],
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Vec<SecondaryStructureSegment> {
    if annotations.is_empty() {
        return Vec::new();
    }
    let mut chains: HashMap<ChainKey, Vec<&Residue>> = HashMap::new();
    for residue in topology.residues() {
        chains.entry(residue.chain()).or_default().push(residue);
    }
    annotations
        .iter()
        .filter_map(|annotation| {
            let residues = annotation
                .label
                .as_ref()
                .and_then(|ends| resolve_range(topology, &chains, ends, true))
                .or_else(|| resolve_range(topology, &chains, annotation.author.as_ref()?, false));
            if residues.is_none() {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnresolvedSecondaryStructure,
                    annotation.line,
                    "secondary-structure range could not identify ordered endpoints in one chain",
                ));
            }
            Some(SecondaryStructureSegment {
                kind: annotation.kind,
                residues: residues?,
                location: ImportLocation::new(annotation.line),
            })
        })
        .collect()
}

fn sequence(residue: &Residue, label: bool) -> Option<&axmol_core::ResidueNumber> {
    if label {
        residue.label_sequence()
    } else {
        residue.auth_sequence()
    }
}

fn resolve_range(
    topology: &Topology,
    chains: &HashMap<ChainKey, Vec<&Residue>>,
    [start, end]: &[Endpoint; 2],
    label: bool,
) -> Option<Vec<ResidueKey>> {
    if start.chain != end.chain {
        return None;
    }
    let mut matches = topology.chains().iter().filter_map(|chain| {
        let id = if label {
            chain.label_asym_id()
        } else {
            chain.auth_asym_id()
        };
        if id != Some(start.chain.as_str()) {
            return None;
        }
        let mut residues: Vec<_> = chains
            .get(&chain.key())?
            .iter()
            .copied()
            .filter(|residue| {
                sequence(residue, label)
                    .and_then(axmol_core::ResidueNumber::numeric)
                    .is_some()
            })
            .collect();
        residues.sort_by_key(|residue| {
            (
                sequence(residue, label).and_then(axmol_core::ResidueNumber::numeric),
                residue.insertion_code(),
            )
        });
        let index = |endpoint: &Endpoint| {
            let sequence_number = endpoint.sequence.parse::<i32>().ok()?;
            let mut indices = residues.iter().enumerate().filter_map(|(i, residue)| {
                let number = sequence(residue, label)?;
                (number.numeric() == Some(sequence_number)
                    && (label || residue.insertion_code() == endpoint.insertion.as_deref()))
                .then_some(i)
            });
            let first = indices.next()?;
            indices.next().is_none().then_some(first)
        };
        Some(
            residues
                .get(index(start)?..=index(end)?)?
                .iter()
                .map(|residue| residue.key())
                .collect(),
        )
    });
    let residues = matches.next()?;
    matches.next().is_none().then_some(residues)
}
