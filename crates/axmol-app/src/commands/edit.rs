//! Resolves shared editing commands into a validated replacement record.

use std::collections::HashSet;

use axmol_core::{AtomKey, BondOrder, Element, PositionAngstrom};
use axmol_io::{EditedRecord, ImportedStructure, NewAtom, RecordEdit};

pub use axmol_io::BondEdit;

use super::{CommandError, SelectionQuery, object_key};
use crate::{DistanceMode, Document, ObjectKey, scene::Molecule};

/// Input for adding an atom. Coordinates are Cartesian Å.
#[derive(Debug, Clone, Copy)]
pub struct AtomInput<'a> {
    pub name: &'a str,
    pub element: &'a str,
    pub position: PositionAngstrom,
}

/// An explicit structural operation, shared by the desktop, scripts, and Python.
#[derive(Debug, Clone, Copy)]
pub enum StructureEdit<'a> {
    AddHydrogens {
        selection: &'a str,
    },
    AddAtom {
        selection: &'a str,
        atom: AtomInput<'a>,
    },
    ChangeAtom {
        selection: &'a str,
        name: Option<&'a str>,
        element: Option<&'a str>,
        position: Option<PositionAngstrom>,
    },
    DeleteAtoms {
        selection: &'a str,
    },
    AddResidue {
        chain: &'a str,
        number: i32,
        insertion: Option<&'a str>,
        name: &'a str,
        atom: AtomInput<'a>,
    },
    RenameResidue {
        selection: &'a str,
        name: &'a str,
    },
    DeleteResidues {
        selection: &'a str,
    },
    Bond {
        selection: &'a str,
        action: BondEdit,
    },
}

fn edit_error(message: impl Into<String>) -> CommandError {
    CommandError::Edit(message.into())
}

/// Parses a bond order shared by script, desktop and Python commands.
///
/// # Errors
///
/// Reports unrecognized bond orders.
pub fn parse_bond_order(name: &str) -> Result<BondOrder, CommandError> {
    match name.to_ascii_lowercase().as_str() {
        "single" => Ok(BondOrder::Single),
        "double" => Ok(BondOrder::Double),
        "triple" => Ok(BondOrder::Triple),
        "aromatic" => Ok(BondOrder::Aromatic),
        _ => Err(edit_error(format!(
            "unknown bond order {name:?}; expected single, double, triple or aromatic"
        ))),
    }
}

/// Resolves an exact object name for a shared structural command.
///
/// # Errors
///
/// Reports an unknown name.
pub fn edit_object(document: &Document, name: &str) -> Result<ObjectKey, CommandError> {
    object_key(document, name).ok_or_else(|| CommandError::UnknownObjectName {
        name: name.to_owned(),
    })
}

fn element(symbol: &str) -> Result<Element, CommandError> {
    Element::from_symbol(symbol).ok_or_else(|| edit_error(format!("unknown element {symbol:?}")))
}

fn new_atom(input: AtomInput<'_>) -> Result<NewAtom<'_>, CommandError> {
    Ok(NewAtom {
        name: input.name,
        element: element(input.element)?,
        position: input.position,
    })
}

fn prepare_hydrogen_edit(
    structure: &ImportedStructure,
    frame: usize,
    keys: &HashSet<AtomKey>,
) -> Result<EditedRecord, CommandError> {
    if keys.is_empty() {
        return Err(edit_error("no atoms selected in this object"));
    }
    structure.validate_inline_edit(frame).map_err(edit_error)?;
    let data = structure
        .load_frame(frame)
        .map_err(|e| edit_error(e.to_string()))?;
    let plan = axmol_analysis::hydrogen::plan(
        structure.topology(),
        &data,
        keys,
        &std::sync::atomic::AtomicBool::new(false),
    )
    .map_err(|e| edit_error(e.to_string()))?;
    if let Some(key) = plan.unresolved.first() {
        return Err(edit_error(format!(
            "cannot place hydrogens at {key} ({} unresolved sites), check local geometry or narrow the selection",
            plan.unresolved.len()
        )));
    }
    if plan.additions.is_empty() {
        return Err(edit_error(
            "no missing hydrogens on selected standard protein atoms",
        ));
    }
    let hydrogen = element("H")?;
    let batch: Vec<_> = plan
        .additions
        .into_iter()
        .map(|h| {
            (
                h.parent,
                NewAtom {
                    name: h.name,
                    element: hydrogen,
                    position: h.position,
                },
            )
        })
        .collect();
    structure
        .edited(frame, RecordEdit::AttachAtoms(&batch))
        .map_err(edit_error)
}

fn exactly_one<T: Copy>(keys: &HashSet<T>, entity: &str) -> Result<T, CommandError> {
    match keys.iter().next() {
        Some(&key) if keys.len() == 1 => Ok(key),
        _ => Err(edit_error(format!(
            "expected one {entity} in the object, matched {}",
            keys.len()
        ))),
    }
}

/// Prepares a record edit, restricting the expression to the specified object.
///
/// # Errors
///
/// Reports invalid selectors, ambiguous targets, and incompatible records.
pub fn prepare_edit(
    document: &Document,
    object: ObjectKey,
    structure: &ImportedStructure,
    frame: usize,
    edit: StructureEdit<'_>,
) -> Result<EditedRecord, CommandError> {
    let topology = structure.topology();
    let selected = |expression: &str| -> Result<HashSet<_>, CommandError> {
        Ok(SelectionQuery(expression)
            .evaluate(document, DistanceMode::Cartesian)?
            .atom_refs(document)?
            .into_iter()
            .filter(|atom| atom.object() == object)
            .map(crate::SceneAtomRef::atom)
            .collect())
    };
    let residues = |expression: &str| -> Result<HashSet<_>, CommandError> {
        Ok(selected(expression)?
            .into_iter()
            .filter_map(|atom| topology.atom(atom).map(axmol_core::Atom::residue))
            .collect())
    };
    let edited = match edit {
        StructureEdit::AddHydrogens { selection } => {
            return prepare_hydrogen_edit(structure, frame, &selected(selection)?);
        }
        StructureEdit::AddAtom { selection, atom } => structure.edited(
            frame,
            RecordEdit::AddAtom {
                residue: exactly_one(&residues(selection)?, "residue")?,
                atom: new_atom(atom)?,
            },
        ),
        StructureEdit::ChangeAtom {
            selection,
            name,
            element: symbol,
            position,
        } => structure.edited(
            frame,
            RecordEdit::ChangeAtom {
                atom: exactly_one(&selected(selection)?, "atom")?,
                name,
                element: symbol.map(element).transpose()?,
                position,
            },
        ),
        StructureEdit::DeleteAtoms { selection } => {
            structure.edited(frame, RecordEdit::DeleteAtoms(&selected(selection)?))
        }
        StructureEdit::AddResidue {
            chain,
            number,
            insertion,
            name,
            atom,
        } => structure.edited(
            frame,
            RecordEdit::AddResidue {
                chain,
                number,
                insertion,
                name,
                atom: new_atom(atom)?,
            },
        ),
        StructureEdit::RenameResidue { selection, name } => structure.edited(
            frame,
            RecordEdit::RenameResidue {
                residue: exactly_one(&residues(selection)?, "residue")?,
                name,
            },
        ),
        StructureEdit::DeleteResidues { selection } => {
            structure.edited(frame, RecordEdit::DeleteResidues(&residues(selection)?))
        }
        StructureEdit::Bond { selection, action } => {
            let mut keys: Vec<_> = selected(selection)?.into_iter().collect();
            keys.sort_unstable_by_key(|&key| topology.atom_index(key));
            let endpoints = keys.try_into().map_err(|keys: Vec<_>| {
                edit_error(format!(
                    "expected two atoms in the object, matched {}",
                    keys.len()
                ))
            })?;
            structure.edited(
                frame,
                resolve_bond_edit(structure, frame, endpoints, action)?,
            )
        }
    };
    edited.map_err(edit_error)
}

fn resolve_bond_edit(
    structure: &ImportedStructure,
    frame: usize,
    endpoints: [AtomKey; 2],
    action: BondEdit,
) -> Result<RecordEdit<'static>, CommandError> {
    let topology = structure.topology();
    let [a, b] = endpoints;
    let topology_bond = topology.bonds().iter().any(|bond| {
        [bond.atom_a(), bond.atom_b()] == [a, b] || [bond.atom_b(), bond.atom_a()] == [a, b]
    });
    let mut edit = RecordEdit::Bond { endpoints, action };
    if !topology_bond
        && structure.infers_missing_bonds()
        && let (Some(a), Some(b)) = (topology.atom_index(a), topology.atom_index(b))
        && Molecule::from_structure(structure, frame, "")
            .bonds
            .iter()
            .any(|bond| (bond.a, bond.b) == (a.get(), b.get()))
    {
        edit = match action {
            BondEdit::Add(_) => {
                return Err(edit_error("a bond already connects the selected atoms"));
            }
            BondEdit::SetOrder(order) => RecordEdit::Bond {
                endpoints,
                action: BondEdit::Add(order),
            },
            BondEdit::Delete => RecordEdit::SuppressInferredBond(endpoints),
        };
    }
    Ok(edit)
}
