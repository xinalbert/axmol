//! File-declared and coordinate-derived polymer sequences.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use axmol_core::{Residue, Topology};

use crate::{FastaRecord, FileImportError, ImportedStructure};

/// A polymer chain and the component IDs at its ordered sequence positions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainSequence {
    pub(crate) author_chain: Option<String>,
    pub(crate) label_chain: Option<String>,
    pub(crate) monomers: Arc<[Vec<String>]>,
}

impl ChainSequence {
    /// Author chain ID, when supplied.
    pub fn author_chain(&self) -> Option<&str> {
        self.author_chain.as_deref()
    }

    /// `PDBx` label chain ID, when supplied.
    pub fn label_chain(&self) -> Option<&str> {
        self.label_chain.as_deref()
    }

    /// Source component IDs per position. Multiple IDs represent alternatives
    /// at one position, as in an mmCIF microheterogeneous polymer sequence.
    pub fn monomers(&self) -> &[Vec<String>] {
        &self.monomers
    }

    /// Converts the chain to FASTA. Positions whose component IDs cannot be
    /// reduced to the same recognized letter are represented by X.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid FASTA definition or empty chain.
    pub fn to_fasta(&self, header: impl Into<String>) -> Result<FastaRecord, FileImportError> {
        let sequence: String = self
            .monomers
            .iter()
            .map(|alternatives| {
                let code = alternatives.first().and_then(|name| residue_letter(name));
                match code {
                    Some(letter)
                        if alternatives.iter().all(|name| residue_letter(name) == code) =>
                    {
                        letter
                    }
                    _ => 'X',
                }
            })
            .collect();
        FastaRecord::new(header, sequence)
    }
}

impl ImportedStructure {
    /// Returns the source-declared sequences for this structure's input block.
    /// These sequences can include positions with no coordinates in any model.
    pub fn declared_chain_sequences(&self) -> &[ChainSequence] {
        &self.declared_sequences
    }
}

/// Extracts observed polymer residues from a topology, ordered by label or
/// author residue number when every retained residue has that numbering.
/// Recognizes standard residues and common modifications. Unrecognized
/// components require polymer label numbering or recognizable backbone atoms.
pub fn observed_chain_sequences(topology: &Topology) -> Vec<ChainSequence> {
    let mut atom_names = HashMap::<_, HashSet<_>>::new();
    for atom in topology.atoms() {
        atom_names
            .entry(atom.residue())
            .or_default()
            .insert(atom.name());
    }
    let mut by_chain = HashMap::<_, Vec<_>>::new();
    for residue in topology.residues() {
        let Some(atoms) = atom_names.get(&residue.key()) else {
            continue;
        };
        if ["HOH", "WAT", "H2O", "SOL", "DOD"]
            .iter()
            .any(|name| residue.name().eq_ignore_ascii_case(name))
        {
            continue;
        }
        if residue_letter(residue.name()).is_some()
            || residue
                .label_sequence()
                .is_some_and(|number| number.numeric().is_some())
            || ["N", "CA", "C"].iter().all(|name| atoms.contains(name))
            || ["C1'", "C3'", "C4'"]
                .iter()
                .all(|name| atoms.contains(name))
        {
            by_chain.entry(residue.chain()).or_default().push(residue);
        }
    }
    topology
        .chains()
        .iter()
        .filter_map(|chain| {
            let mut residues = by_chain.remove(&chain.key())?;
            if residues
                .iter()
                .all(|residue| label_number(residue).is_some())
            {
                residues.sort_by_key(|residue| label_number(residue));
            } else if residues
                .iter()
                .all(|residue| author_number(residue).is_some())
            {
                residues.sort_by(|left, right| {
                    author_number(left)
                        .cmp(&author_number(right))
                        .then(left.insertion_code().cmp(&right.insertion_code()))
                });
            }
            Some(ChainSequence {
                author_chain: chain.auth_asym_id().map(str::to_owned),
                label_chain: chain.label_asym_id().map(str::to_owned),
                monomers: residues
                    .into_iter()
                    .map(|residue| vec![residue.name().into()])
                    .collect(),
            })
        })
        .collect()
}

fn label_number(residue: &Residue) -> Option<i32> {
    residue.label_sequence()?.numeric()
}

fn author_number(residue: &Residue) -> Option<i32> {
    residue.auth_sequence()?.numeric()
}

fn residue_letter(name: &str) -> Option<char> {
    Some(match name.to_ascii_uppercase().as_str() {
        "ALA" | "A" | "DA" | "APN" => 'A',
        "ARG" => 'R',
        "ASN" => 'N',
        "ASP" => 'D',
        "ASX" => 'B',
        "CYS" | "CYX" | "C" | "DC" | "CPN" => 'C',
        "GLN" => 'Q',
        "GLU" => 'E',
        "GLX" => 'Z',
        "GLY" | "G" | "DG" | "GPN" => 'G',
        "HIS" | "HID" | "HIE" | "HIP" => 'H',
        "ILE" | "I" | "DI" | "IPN" => 'I',
        "LEU" => 'L',
        "LYS" => 'K',
        "MET" | "MSE" | "MEE" => 'M',
        "PHE" => 'F',
        "PRO" => 'P',
        "SEC" | "U" | "DU" | "PSU" => 'U',
        "PYL" => 'O',
        "SER" | "SEP" => 'S',
        "THR" | "TPO" | "T" | "DT" | "TPN" => 'T',
        "TRP" => 'W',
        "TYR" | "PTR" => 'Y',
        "VAL" => 'V',
        "UNK" | "N" | "DN" => 'X',
        _ => return None,
    })
}
