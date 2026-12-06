use std::io::{self, BufRead, Read};

use axmol_core::{AtomMask, CoordinateFrame, FrameProperties, Topology, UnitCell};

use super::{DecodeError, invalid};

const FIELD_WIDTH: usize = 8;
const FIELDS_PER_ROW: usize = 10;
const ROW_LIMIT: usize = FIELDS_PER_ROW * FIELD_WIDTH + 2;
const TITLE_LIMIT: usize = 4096;

/// Periodic box layout for an AMBER ASCII coordinate trajectory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MdcrdBox {
    /// Determine the layout from the complete file, rejecting ambiguity.
    #[default]
    Auto,
    /// Coordinates only.
    None,
    /// Three box lengths per frame, with angles supplied by the reference structure.
    Lengths,
    /// Three box lengths followed by three angles per frame.
    LengthsAndAngles,
}

impl MdcrdBox {
    const fn fields(self) -> usize {
        match self {
            Self::Auto | Self::None => 0,
            Self::Lengths => 3,
            Self::LengthsAndAngles => 6,
        }
    }
}

#[derive(Debug)]
pub(super) struct Layout {
    box_fields: usize,
    reference_angles: [f64; 3],
}

pub(super) struct Index {
    pub(super) layout: Layout,
    pub(super) offsets: Vec<(u64, usize)>,
    pub(super) notes: Vec<String>,
}

impl Layout {
    pub(super) fn index(
        reader: &mut impl BufRead,
        atoms: usize,
        requested: MdcrdBox,
        source_angles: Option<[f64; 3]>,
        frame_limit: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Index, DecodeError> {
        let shape = Shape::new(atoms).map_err(|error| (None, error))?;
        let mut line = Vec::new();
        let mut offset = read_title(reader, &mut line).map_err(|error| (None, error))?;
        let mut candidates: Vec<_> = [
            MdcrdBox::None,
            MdcrdBox::Lengths,
            MdcrdBox::LengthsAndAngles,
        ]
        .into_iter()
        .filter(|&mode| requested == MdcrdBox::Auto || requested == mode)
        .map(Candidate::new)
        .collect();
        let mut line_number = 1;
        loop {
            super::indexed::check_cancelled(cancelled).map_err(|error| (None, error))?;
            line_number += 1;
            let count = read_line(reader, &mut line).map_err(|error| {
                (
                    None,
                    invalid(format!("AMBER ASCII line {line_number}: {error}")),
                )
            })?;
            if count == 0 {
                break;
            }
            visit_line(&mut candidates, &line, shape, offset, frame_limit)
                .map_err(|error| (None, error))?;
            if candidates.is_empty() {
                return Err((
                    None,
                    invalid(format!(
                        "AMBER ASCII line {line_number} does not match the coordinate rows for {atoms} atoms or the selected box layout"
                    )),
                ));
            }
            if candidates.iter().all(|candidate| candidate.exceeded_limit) {
                return Err((
                    None,
                    invalid(format!("AMBER ASCII index exceeds {frame_limit} frames")),
                ));
            }
            offset += count as u64;
        }
        candidates.retain(|candidate| candidate.row == 0 && !candidate.offsets.is_empty());
        if candidates.len() > 1 {
            return Err((
                None,
                invalid(
                    "ambiguous AMBER ASCII box layout; specify whether frames have 0, 3 or 6 box fields",
                ),
            ));
        }
        let candidate = candidates.pop().ok_or_else(|| {
            (
                None,
                invalid(
                    "AMBER ASCII contains no complete trajectory or has a truncated final frame",
                ),
            )
        })?;
        if candidate.exceeded_limit {
            return Err((
                None,
                invalid(format!("AMBER ASCII index exceeds {frame_limit} frames")),
            ));
        }
        let box_fields = candidate.mode.fields();
        let mut notes = Vec::new();
        if box_fields == 3 && source_angles.is_none() {
            notes.push("AMBER ASCII box has lengths only; using 90° angles because the source structure has no cell".into());
        }
        Ok(Index {
            layout: Self {
                box_fields,
                reference_angles: source_angles.unwrap_or([90.0; 3]),
            },
            offsets: candidate.offsets,
            notes,
        })
    }

    pub(super) fn decode(
        &self,
        reader: &mut impl BufRead,
        topology: &Topology,
    ) -> io::Result<CoordinateFrame> {
        let atoms = topology.atom_count();
        let shape = Shape::new(atoms)?;
        let mut coordinates = Vec::new();
        coordinates
            .try_reserve_exact(atoms)
            .map_err(io::Error::other)?;
        let mut line = Vec::new();
        let mut position = [0.0; 3];
        let mut axis = 0;
        for row in 0..shape.rows {
            let count = shape.fields(row);
            read_line(reader, &mut line)?;
            if line.len() != count * FIELD_WIDTH {
                return Err(invalid("invalid AMBER ASCII coordinate row width"));
            }
            for field in line.chunks_exact(FIELD_WIDTH) {
                position[axis] = number(field, "coordinate")?;
                axis += 1;
                if axis == 3 {
                    coordinates.push(position);
                    axis = 0;
                }
            }
        }
        let frame = CoordinateFrame::new(
            topology,
            coordinates,
            AtomMask::all(atoms),
            FrameProperties::empty(),
        )
        .map_err(io::Error::other)?;
        if self.box_fields == 0 {
            return Ok(frame);
        }
        read_line(reader, &mut line)?;
        let stride = box_stride(&line, self.box_fields)
            .ok_or_else(|| invalid("invalid AMBER ASCII box row width"))?;
        let mut box_values = [0.0; 6];
        box_values[3..].copy_from_slice(&self.reference_angles);
        for (i, value) in box_values[..self.box_fields].iter_mut().enumerate() {
            let start = i * stride;
            *value = number(&line[start..start + FIELD_WIDTH], "box value")?;
        }
        let [a, b, c, alpha, beta, gamma] = box_values;
        let cell = UnitCell::new([a, b, c], [alpha, beta, gamma])
            .map_err(|error| invalid(format!("invalid AMBER ASCII cell: {error}")))?;
        Ok(frame.with_unit_cell(cell))
    }
}

#[derive(Clone, Copy)]
struct Shape {
    rows: usize,
    last: usize,
}

impl Shape {
    fn new(atoms: usize) -> io::Result<Self> {
        let fields = atoms
            .checked_mul(3)
            .filter(|&fields| fields != 0)
            .ok_or_else(|| invalid("invalid AMBER ASCII atom count"))?;
        Ok(Self {
            rows: fields.div_ceil(FIELDS_PER_ROW),
            last: (fields - 1) % FIELDS_PER_ROW + 1,
        })
    }

    fn fields(self, row: usize) -> usize {
        if row + 1 == self.rows {
            self.last
        } else {
            FIELDS_PER_ROW
        }
    }
}

struct Candidate {
    mode: MdcrdBox,
    offsets: Vec<(u64, usize)>,
    row: usize,
    start: u64,
    exceeded_limit: bool,
}

impl Candidate {
    fn new(mode: MdcrdBox) -> Self {
        Self {
            mode,
            offsets: Vec::new(),
            row: 0,
            start: 0,
            exceeded_limit: false,
        }
    }

    fn matches(&self, line: &[u8], shape: Shape) -> bool {
        if self.row < shape.rows {
            line.len() == shape.fields(self.row) * FIELD_WIDTH
        } else {
            box_stride(line, self.mode.fields()).is_some()
        }
    }
}

fn visit_line(
    candidates: &mut Vec<Candidate>,
    line: &[u8],
    shape: Shape,
    offset: u64,
    limit: usize,
) -> io::Result<()> {
    candidates.retain(|candidate| candidate.matches(line, shape));
    for candidate in candidates {
        if candidate.row == 0 {
            candidate.start = offset;
        }
        candidate.row += 1;
        let rows = shape.rows + usize::from(candidate.mode != MdcrdBox::None);
        if candidate.row == rows {
            candidate.row = 0;
            if candidate.offsets.len() == limit {
                // Keep checking shape to distinguish a complete file from a truncated one.
                candidate.exceeded_limit = true;
            } else {
                candidate.offsets.try_reserve(1).map_err(io::Error::other)?;
                let frame = candidate.offsets.len() + 1;
                candidate.offsets.push((candidate.start, frame));
            }
        }
    }
    Ok(())
}

// cpptraj uses adjacent Fortran fields; MDTraj adds one space between box fields.
fn box_stride(line: &[u8], fields: usize) -> Option<usize> {
    if line.len() == fields * FIELD_WIDTH {
        Some(FIELD_WIDTH)
    } else if fields == 3
        && line.len() == 3 * (FIELD_WIDTH + 1) - 1
        && line[8] == b' '
        && line[17] == b' '
    {
        Some(FIELD_WIDTH + 1)
    } else {
        None
    }
}

fn read_title(reader: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<u64> {
    line.clear();
    let count = reader
        .take(TITLE_LIMIT as u64 + 1)
        .read_until(b'\n', line)?;
    if count == 0
        || count > TITLE_LIMIT
        || line.last() != Some(&b'\n')
        || !line
            .iter()
            .all(|&byte| byte.is_ascii_graphic() || matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    {
        return Err(invalid(
            "expected a bounded ASCII title line in AMBER ASCII trajectory",
        ));
    }
    Ok(count as u64)
}

fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<usize> {
    line.clear();
    let count = reader.take(ROW_LIMIT as u64 + 1).read_until(b'\n', line)?;
    if count > ROW_LIMIT {
        return Err(invalid("AMBER ASCII row exceeds 80 columns"));
    }
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    if line.len() > FIELDS_PER_ROW * FIELD_WIDTH {
        return Err(invalid("AMBER ASCII row exceeds 80 columns"));
    }
    Ok(count)
}

fn number(bytes: &[u8], context: &str) -> io::Result<f64> {
    std::str::from_utf8(bytes)
        .ok()
        .filter(|text| text.contains('.'))
        .and_then(|text| text.trim_matches(' ').parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .ok_or_else(|| {
            invalid(format!(
                "invalid AMBER ASCII {context} in eight-column field"
            ))
        })
}

#[cfg(test)]
mod tests;
