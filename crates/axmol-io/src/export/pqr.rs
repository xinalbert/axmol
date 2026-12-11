use std::{io::Write, ops::Range};

use crate::{CoordinateRecord, ImportedStructure};

use super::{ExportAtom, Result, invalid, pdb::write_cell};

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: Range<usize>,
    atoms: &[ExportAtom<'_>],
) -> Result<()> {
    let metadata = structure
        .record()
        .ok_or_else(|| invalid("PQR requires source charges and radii"))?;
    let topology = structure.topology();
    if let Some(cell) = structure.load_frame(frames.start)?.unit_cell() {
        write_cell(writer, cell)?;
    }
    let multiple = frames.len() > 1;
    for (model, index) in frames.enumerate() {
        let frame = structure.load_frame(index)?;
        if multiple {
            writeln!(writer, "MODEL {}", model + 1)?;
        }
        for (offset, row) in atoms.iter().enumerate() {
            let data = metadata
                .atoms
                .get(row.index.get())
                .ok_or_else(|| invalid("missing PQR atom annotation"))?;
            let charge = data
                .partial_charge
                .filter(|value| value.is_finite())
                .ok_or_else(|| invalid("PQR requires a finite partial charge"))?;
            let radius = data
                .radius_angstrom
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or_else(|| invalid("PQR requires a nonnegative radius"))?;
            let residue = topology
                .residue(row.atom.residue())
                .ok_or_else(|| invalid("PQR atom has no residue"))?;
            let chain = topology
                .chain(residue.chain())
                .ok_or_else(|| invalid("PQR atom has no chain"))?;
            let chain = chain.auth_asym_id().or(chain.label_asym_id()).unwrap_or("");
            let number = residue
                .auth_sequence()
                .or(residue.label_sequence())
                .and_then(axmol_core::ResidueNumber::numeric)
                .ok_or_else(|| invalid("PQR requires an integer residue number"))?;
            let insertion = residue.insertion_code().unwrap_or("");
            if [row.atom.name(), residue.name(), chain]
                .into_iter()
                .any(|field| !field.bytes().all(|byte| byte.is_ascii_graphic()))
                || insertion.len() > 1
                || !insertion.bytes().all(|byte| byte.is_ascii_alphabetic())
            {
                return Err(invalid("invalid PQR atom or residue identifiers"));
            }
            let kind = match structure.coordinate_records.get(row.index.get()) {
                Some(CoordinateRecord::Atom) => "ATOM",
                _ => "HETATM",
            };
            let serial = offset + 1;
            let name = row.atom.name();
            let residue = residue.name();
            let [x, y, z] = row.position(&frame, index)?;
            if chain.is_empty() {
                writeln!(
                    writer,
                    "{kind} {serial} {name} {residue} {number}{insertion} {x} {y} {z} {charge} {radius}"
                )?;
            } else {
                writeln!(
                    writer,
                    "{kind} {serial} {name} {residue} {chain} {number}{insertion} {x} {y} {z} {charge} {radius}"
                )?;
            }
        }
        if multiple {
            writeln!(writer, "ENDMDL")?;
        }
    }
    writeln!(writer, "END")?;
    Ok(())
}
