use std::{io::Write, ops::Range};

use super::{ExportAtom, Result, invalid};
use crate::ImportedStructure;

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: Range<usize>,
    atoms: &[ExportAtom<'_>],
) -> Result<()> {
    let title = structure.record().map_or("", |record| record.name.as_str());
    if title.contains(['\r', '\n']) {
        return Err(invalid("invalid XYZ title"));
    }
    for index in frames {
        let frame = structure.load_frame(index)?;
        writeln!(writer, "{}\n{title}", atoms.len())?;
        for row in atoms {
            let symbol = row.atom.element().symbol().ok_or_else(|| {
                invalid(format!("{} has no element for XYZ export", row.atom.key()))
            })?;
            let [x, y, z] = row.position(&frame, index)?;
            writeln!(writer, "{symbol} {x} {y} {z}")?;
        }
    }
    Ok(())
}
