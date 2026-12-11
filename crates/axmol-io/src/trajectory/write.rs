use std::path::Path;

use crate::export::{invalid, write_atomic};
use crate::{ExportFrames, ImportedStructure, StructureExportError};

use super::{dcd, trr};

/// Streams one or all frames to an uncompressed GROMACS TRR or CHARMM DCD
/// trajectory in topology atom order. The filename selects the format.
/// TRR stores double-precision coordinates, cell and time in ps, with zero for
/// missing time. DCD stores float32 coordinates, cells and uniform steps.
/// Missing step numbers default to zero-based frame indices.
///
/// # Errors
///
/// Rejects missing coordinates, incompatible steps or unsupported output paths.
/// If writing fails, the destination is preserved.
pub fn export_trajectory(
    structure: &ImportedStructure,
    frames: ExportFrames,
    path: impl AsRef<Path>,
) -> Result<usize, StructureExportError> {
    let path = path.as_ref();
    let extension = path.extension().and_then(|extension| extension.to_str());
    let is_dcd = extension.is_some_and(|extension| extension.eq_ignore_ascii_case("dcd"));
    if !is_dcd && !extension.is_some_and(|extension| extension.eq_ignore_ascii_case("trr")) {
        return Err(invalid("expected .trr or .dcd"));
    }
    let count = structure.frame_count();
    let frames = match frames {
        ExportFrames::All if count > 0 => 0..count,
        ExportFrames::One(index) if index < count => index..index + 1,
        _ => return Err(invalid("no matching trajectory frames")),
    };
    let atom_count = structure.topology().atom_count();
    if atom_count == 0 {
        return Err(invalid("trajectory requires at least one atom"));
    }
    let source_steps = structure
        .trajectory_source()
        .map_or(&[][..], super::TrajectorySource::steps);
    let step = |index: usize| match source_steps.get(index) {
        Some(&step) => Ok(step),
        None => {
            i32::try_from(index).map_err(|_| invalid("trajectory step exceeds the 32-bit range"))
        }
    };
    write_atomic(path, false, |writer| {
        let start = step(frames.start)?;
        let stride = if is_dcd && frames.len() > 1 {
            step(frames.start + 1)?
                .checked_sub(start)
                .filter(|&value| value > 0)
                .ok_or_else(|| invalid("DCD requires increasing, equally spaced steps"))?
        } else {
            1
        };
        if is_dcd {
            dcd::write_header(writer, atom_count, frames.len(), start, stride)?;
        }
        for index in frames.clone() {
            let frame = structure.load_frame(index)?;
            if frame.present().count_present() != atom_count {
                return Err(invalid(format!("missing coordinates in frame {index}")));
            }
            let number = step(index)?;
            if is_dcd {
                let offset = i32::try_from(index - frames.start)
                    .map_err(|_| invalid("frame index exceeds the 32-bit range"))?;
                if stride
                    .checked_mul(offset)
                    .and_then(|delta| start.checked_add(delta))
                    != Some(number)
                {
                    return Err(invalid("DCD requires increasing, equally spaced steps"));
                }
                dcd::write_frame(writer, &frame, atom_count)?;
            } else {
                trr::write_frame(writer, &frame, atom_count, number)?;
            }
        }
        Ok(())
    })?;
    Ok(frames.len())
}
