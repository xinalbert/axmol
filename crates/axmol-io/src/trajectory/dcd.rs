//! Bounded reader for 32-bit record markers and three-axis DCD coordinates.

use std::io::{self, BufReader, Read, Seek, Write};

use axmol_core::{AtomMask, CoordinateFrame, FrameProperties, Topology, UnitCell};

use super::{FrameLayout, invalid};

const HEADER_BYTES: i32 = 84;
const CELL_BYTES: i32 = 48;

pub(super) fn write_header(
    writer: &mut dyn Write,
    atoms: usize,
    frames: usize,
    start: i32,
    stride: i32,
) -> io::Result<()> {
    let mut control = [0_i32; 20];
    control[0] = i32::try_from(frames).map_err(io::Error::other)?;
    control[1] = start;
    control[2] = stride;
    control[9] = 1.0_f32.to_bits().cast_signed();
    control[10] = 1; // Write the cell record for every frame, including empty cells.
    control[19] = 24; // CHARMM-style unit-cell records.
    writer.write_all(&HEADER_BYTES.to_le_bytes())?;
    writer.write_all(b"CORD")?;
    for word in control {
        writer.write_all(&word.to_le_bytes())?;
    }
    writer.write_all(&HEADER_BYTES.to_le_bytes())?;
    writer.write_all(&84_i32.to_le_bytes())?;
    writer.write_all(&1_i32.to_le_bytes())?;
    let mut title = [b' '; 80];
    title[..5].copy_from_slice(b"AXMol");
    writer.write_all(&title)?;
    writer.write_all(&84_i32.to_le_bytes())?;
    writer.write_all(&4_i32.to_le_bytes())?;
    writer.write_all(
        &i32::try_from(atoms)
            .map_err(io::Error::other)?
            .to_le_bytes(),
    )?;
    writer.write_all(&4_i32.to_le_bytes())
}

pub(super) fn write_frame(
    writer: &mut dyn Write,
    frame: &CoordinateFrame,
    atoms: usize,
) -> io::Result<()> {
    let values = frame.unit_cell().map_or([0.0; 6], |cell| {
        let [a, b, c] = cell.lengths_angstrom();
        let [alpha, beta, gamma] = cell.angles_degrees().map(|angle| angle.to_radians().cos());
        [a, gamma, b, beta, alpha, c]
    });
    writer.write_all(&CELL_BYTES.to_le_bytes())?;
    for value in values {
        writer.write_all(&value.to_le_bytes())?;
    }
    writer.write_all(&CELL_BYTES.to_le_bytes())?;
    let marker = axis_bytes(atoms)?.to_le_bytes();
    for axis in 0..3 {
        writer.write_all(&marker)?;
        for (_, position) in frame.present_positions() {
            #[allow(clippy::cast_possible_truncation)]
            let value = position[axis] as f32;
            if !value.is_finite() {
                return Err(invalid("DCD coordinate exceeds float32 range"));
            }
            writer.write_all(&value.to_le_bytes())?;
        }
        writer.write_all(&marker)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn i32(self, bytes: [u8; 4]) -> i32 {
        match self {
            Self::Little => i32::from_le_bytes(bytes),
            Self::Big => i32::from_be_bytes(bytes),
        }
    }

    fn read_i32(self, reader: &mut impl Read) -> io::Result<i32> {
        let mut bytes = [0; 4];
        reader.read_exact(&mut bytes)?;
        Ok(self.i32(bytes))
    }

    fn expect_marker(self, reader: &mut impl Read, expected: i32, field: &str) -> io::Result<()> {
        let length = self.read_i32(reader)?;
        if length != expected {
            return Err(invalid(format!(
                "DCD {field} record marker is {length} bytes, expected {expected}"
            )));
        }
        Ok(())
    }

    fn read_f64(self, reader: &mut impl Read) -> io::Result<f64> {
        let mut bytes = [0; 8];
        reader.read_exact(&mut bytes)?;
        Ok(match self {
            Self::Little => f64::from_le_bytes(bytes),
            Self::Big => f64::from_be_bytes(bytes),
        })
    }
}

#[derive(Debug)]
pub(super) struct Header {
    endian: Endian,
    start_step: i32,
    stride: i32,
    declared_frames: i32,
    cell: bool,
    free: Option<Vec<usize>>,
}

impl Header {
    pub(super) fn read(
        reader: &mut BufReader<impl Read + Seek>,
        atoms: usize,
        file_len: u64,
    ) -> io::Result<Self> {
        let mut marker = [0; 4];
        reader.read_exact(&mut marker)?;
        let endian = if i32::from_le_bytes(marker) == HEADER_BYTES {
            Endian::Little
        } else if i32::from_be_bytes(marker) == HEADER_BYTES {
            Endian::Big
        } else {
            return Err(invalid("expected 32-bit DCD record markers"));
        };
        let mut signature = [0; 4];
        reader.read_exact(&mut signature)?;
        if &signature != b"CORD" {
            return Err(invalid(
                "expected DCD CORD signature with 32-bit record markers",
            ));
        }
        let mut control = [0; 20];
        for word in &mut control {
            *word = endian.read_i32(reader)?;
        }
        endian.expect_marker(reader, HEADER_BYTES, "header")?;
        let charmm = control[19] != 0;
        if charmm && (control[11] != 0 || control[12] != 0) {
            return Err(invalid(
                "unsupported DCD fourth coordinate or charge records",
            ));
        }
        if control[2] <= 0 {
            return Err(invalid("expected a positive DCD step interval"));
        }

        let title_length = endian.read_i32(reader)?;
        let titles = endian.read_i32(reader)?;
        let text_length = titles
            .checked_mul(80)
            .filter(|&length| length >= 0 && length.checked_add(4) == Some(title_length))
            .ok_or_else(|| invalid("invalid DCD title block length or count"))?;
        // Include the title trailer and the atom-count record in the remaining-size check.
        if reader
            .stream_position()?
            .saturating_add(u64::try_from(text_length).map_err(io::Error::other)? + 16)
            > file_len
        {
            return Err(invalid("truncated DCD title or atom-count record"));
        }
        reader.seek_relative(i64::from(text_length))?;
        endian.expect_marker(reader, title_length, "title")?;
        endian.expect_marker(reader, 4, "atom count")?;
        let count = endian.read_i32(reader)?;
        if count <= 0 || usize::try_from(count).ok() != Some(atoms) {
            return Err(invalid(format!(
                "DCD has {count} atoms; topology has {atoms}"
            )));
        }
        endian.expect_marker(reader, 4, "atom count")?;
        let fixed = usize::try_from(control[8])
            .ok()
            .filter(|&fixed| fixed <= atoms)
            .ok_or_else(|| invalid("invalid DCD fixed atom count"))?;
        let free = if fixed != 0 {
            let free_count = atoms - fixed;
            let length = axis_bytes(free_count)?;
            let block_bytes = u64::try_from(length).map_err(io::Error::other)? + 8;
            if reader.stream_position()?.saturating_add(block_bytes) > file_len {
                return Err(invalid("truncated DCD free atom list"));
            }
            endian.expect_marker(reader, length, "free atom list")?;
            let mut free = Vec::new();
            free.try_reserve_exact(free_count)
                .map_err(io::Error::other)?;
            let mut seen = vec![false; atoms];
            for _ in 0..free_count {
                let raw = endian.read_i32(reader)?;
                let index = usize::try_from(raw)
                    .ok()
                    .and_then(|one_based| one_based.checked_sub(1))
                    .filter(|&index| index < atoms)
                    .ok_or_else(|| invalid(format!("DCD free atom index {raw} out of range")))?;
                if std::mem::replace(&mut seen[index], true) {
                    return Err(invalid(format!("duplicate DCD free atom index {raw}")));
                }
                free.push(index);
            }
            endian.expect_marker(reader, length, "free atom list")?;
            Some(free)
        } else {
            None
        };
        Ok(Self {
            endian,
            start_step: control[1],
            stride: control[2],
            declared_frames: control[0],
            cell: charmm && control[10] != 0,
            free,
        })
    }

    pub(super) fn needs_seed(&self) -> bool {
        self.free.is_some()
    }

    pub(super) fn notes(&self, frames: usize, notes: &mut Vec<String>) {
        if usize::try_from(self.declared_frames).ok() != Some(frames) && self.declared_frames != 0 {
            notes.push(format!(
                "DCD header reports {} frames; indexed {frames}",
                self.declared_frames
            ));
        }
        notes.push("DCD time omitted because its unit is unspecified".into());
    }

    fn free_indices(&self, index: usize) -> Option<&[usize]> {
        self.free.as_deref().filter(|_| index != 0)
    }

    pub(super) fn scan_frame(
        &self,
        reader: &mut BufReader<impl Read + Seek>,
        atoms: usize,
        index: usize,
        remaining: u64,
    ) -> io::Result<FrameLayout> {
        let frame_index = i64::try_from(index).map_err(io::Error::other)?;
        let step = i32::try_from(i64::from(self.start_step) + frame_index * i64::from(self.stride))
            .map_err(|_| invalid("DCD step exceeds the supported 32-bit range"))?;
        let length = axis_bytes(self.free_indices(index).map_or(atoms, <[usize]>::len))?;
        let frame_bytes = 3 * (u64::try_from(length).map_err(io::Error::other)? + 8)
            + if self.cell { 56 } else { 0 };
        if frame_bytes > remaining {
            return Err(invalid("truncated DCD frame records"));
        }
        let mut skip_record = |length, field| {
            self.endian.expect_marker(reader, length, field)?;
            reader.seek_relative(i64::from(length))?;
            self.endian.expect_marker(reader, length, field)
        };
        if self.cell {
            skip_record(CELL_BYTES, "cell")?;
        }
        for axis in ["X", "Y", "Z"] {
            skip_record(length, axis)?;
        }
        Ok(FrameLayout {
            step,
            scanned_bytes: frame_bytes,
            payload_bytes: 0,
            coordinates: true,
            omitted: [false; 4],
        })
    }

    pub(super) fn decode_frame(
        &self,
        reader: &mut impl Read,
        topology: &Topology,
        index: usize,
        seed: Option<&CoordinateFrame>,
    ) -> io::Result<CoordinateFrame> {
        let cell = if self.cell {
            self.read_cell(reader)?
        } else {
            None
        };
        let atoms = topology.atom_count();
        let free = self.free_indices(index);
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(atoms)
            .map_err(io::Error::other)?;
        if free.is_some() {
            let seed = seed.ok_or_else(|| io::Error::other("missing DCD fixed atom seed frame"))?;
            positions.extend(seed.present_positions().map(|(_, position)| position));
        } else {
            positions.resize(atoms, [0.0; 3]);
        }
        let count = free.map_or(atoms, <[usize]>::len);
        let length = axis_bytes(count)?;
        for (axis, field) in ["X", "Y", "Z"].into_iter().enumerate() {
            self.endian.expect_marker(reader, length, field)?;
            for slot in 0..count {
                let value = f32::from_bits(self.endian.read_i32(reader)?.cast_unsigned());
                let atom = free.map_or(slot, |indices| indices[slot]);
                positions[atom][axis] = f64::from(value);
            }
            self.endian.expect_marker(reader, length, field)?;
        }
        let frame = CoordinateFrame::new(
            topology,
            positions,
            AtomMask::all(atoms),
            FrameProperties::empty(),
        )
        .map_err(io::Error::other)?;
        Ok(match cell {
            Some(cell) => frame.with_unit_cell(cell),
            None => frame,
        })
    }

    fn read_cell(&self, reader: &mut impl Read) -> io::Result<Option<UnitCell>> {
        self.endian.expect_marker(reader, CELL_BYTES, "cell")?;
        let mut values = [0.0; 6];
        for value in &mut values {
            *value = self.endian.read_f64(reader)?;
        }
        self.endian.expect_marker(reader, CELL_BYTES, "cell")?;
        if values.iter().all(|&value| value == 0.0) {
            return Ok(None);
        }
        let [a, gamma, b, beta, alpha, c] = values;
        let mut angles = [alpha, beta, gamma];
        if angles.iter().all(|angle| (-1.0..=1.0).contains(angle)) {
            angles = angles.map(|angle| angle.acos().to_degrees());
        }
        UnitCell::new([a, b, c], angles)
            .map(Some)
            .map_err(|error| invalid(format!("invalid or unsupported DCD cell: {error}")))
    }
}

fn axis_bytes(atoms: usize) -> io::Result<i32> {
    atoms
        .checked_mul(size_of::<f32>())
        .and_then(|bytes| i32::try_from(bytes).ok())
        .ok_or_else(|| invalid("DCD coordinate record exceeds the 32-bit marker range"))
}
