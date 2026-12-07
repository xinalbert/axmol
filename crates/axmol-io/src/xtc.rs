//! XDR frames with the original XTC coordinate codec (magic 1995).

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::Arc;

use axmol_core::{
    AtomMask, CoordinateFrame, FrameProperties, PositionAngstrom, Topology, UnitCell,
};

use crate::ImportResult;
use crate::gromacs::{ANGSTROM_PER_NM, invalid, read_float, read_i32, unit_cell_nm};
use crate::trajectory::{
    DecodeError, FrameLayout, TrajectoryFormat, TrajectoryImportError, TrajectorySource,
    decoded_frame_bytes, trajectory_topology,
};

/// Budget for decoded frame coordinates, presence masks, and frame metadata.
pub const XTC_DECODED_BYTE_LIMIT: usize = crate::trajectory::DECODED_BYTE_LIMIT;
const PACKED_FRAME_BYTE_LIMIT: usize = 64 * 1024 * 1024;
const XTC_MAGIC: i32 = 1995;
const FIRST_DELTA_INDEX: usize = 9;

#[cfg(test)]
mod tests;

// The XTC wire format indexes this table for the adaptive delta radix.
#[rustfmt::skip]
const DELTA_RADICES: [u32; 73] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0,
    8, 10, 12, 16, 20, 25, 32, 40, 50, 64, 80, 101, 128, 161, 203, 256, 322,
    406, 512, 645, 812, 1024, 1290, 1625, 2048, 2580, 3250, 4096, 5060, 6501,
    8192, 10321, 13003, 16384, 20642, 26007, 32768, 41285, 52015, 65536, 82570,
    104_031, 131_072, 165_140, 208_063, 262_144, 330_280, 416_127, 524_287, 660_561, 832_255,
    1_048_576, 1_321_122, 1_664_510, 2_097_152, 2_642_245, 3_329_021, 4_194_304, 5_284_491,
    6_658_042, 8_388_607, 10_568_983, 13_316_085, 16_777_216,
];

impl ImportResult {
    /// Replaces a GRO/PDB record's coordinates with frames from an XTC file.
    ///
    /// The caller supplies a topology source whose atom order matches the XTC.
    /// XTC supplies counts, coordinates, box vectors, steps and times but no atom identifiers.
    ///
    /// # Errors
    ///
    /// An unsupported topology, I/O or format error, mismatched atom count, or
    /// exceeded decoded byte budget leaves the record untouched.
    pub fn attach_xtc(
        &mut self,
        record: usize,
        path: &Path,
    ) -> Result<usize, TrajectoryImportError> {
        let failure = |frame, source| TrajectoryImportError {
            path: path.to_path_buf(),
            frame,
            source,
        };
        let structure = self
            .structures
            .get_mut(record)
            .ok_or_else(|| failure(None, invalid("no topology at the requested record")))?;
        let topology = trajectory_topology(structure, TrajectoryFormat::Xtc)
            .map_err(|source| failure(None, source))?;
        let file = File::open(path).map_err(|source| failure(None, source))?;
        let (frames, steps) = decode(BufReader::new(file), topology, XTC_DECODED_BYTE_LIMIT)
            .map_err(|(frame, source)| failure(frame, source))?;
        let count = frames.len();
        let mut model_numbers = Vec::new();
        model_numbers
            .try_reserve_exact(count)
            .map_err(|error| failure(None, io::Error::other(error)))?;
        model_numbers.resize(count, None);
        let reference_cell = crate::trajectory::trajectory_reference_cell(structure);
        structure.provenance.model_numbers = model_numbers;
        structure.chain_terminations.truncate(1);
        structure.frames = frames;
        structure.trajectory_source = Some(TrajectorySource {
            format: TrajectoryFormat::Xtc,
            reference_cell,
            notes: Arc::from([]),
            path: path.to_path_buf(),
            steps: steps.into(),
            index: None,
            projection: None,
        });
        Ok(count)
    }
}

fn decode(
    mut reader: impl BufRead,
    topology: &Topology,
    byte_limit: usize,
) -> Result<(Vec<CoordinateFrame>, Vec<i32>), DecodeError> {
    let atoms = topology.atom_count();
    let frame_bytes = decoded_frame_bytes(atoms)
        .and_then(|bytes| bytes.checked_add(size_of::<i32>() + size_of::<Option<i32>>()))
        .ok_or_else(|| (None, invalid("decoded frame size overflow")))?;
    let max_frames = byte_limit / frame_bytes;
    let mut frames = Vec::new();
    let mut steps = Vec::new();
    loop {
        let number = frames.len() + 1;
        let at_frame = |source| (Some(number), source);
        if reader.fill_buf().map_err(at_frame)?.is_empty() {
            break;
        }
        if number > max_frames {
            return Err(at_frame(invalid(format!(
                "decoded trajectory exceeds {byte_limit} bytes"
            ))));
        }
        if frames.len() == frames.capacity() {
            let capacity = number.saturating_mul(2).min(max_frames);
            let additional = capacity - frames.len();
            frames
                .try_reserve_exact(additional)
                .map_err(|error| at_frame(io::Error::other(error)))?;
            steps
                .try_reserve_exact(additional)
                .map_err(|error| at_frame(io::Error::other(error)))?;
        }
        let (frame, step) = decode_frame(&mut reader, topology).map_err(at_frame)?;
        frames.push(frame);
        steps.push(step);
    }
    if frames.is_empty() {
        return Err((None, invalid("XTC contains no frames")));
    }
    Ok((frames, steps))
}

pub(super) const HEADER_BYTES: u64 = 56;
pub(super) const PACKED_HEADER_BYTES: u64 = 36;

pub(super) fn scan_frame(reader: &mut impl Read, atoms: usize) -> io::Result<FrameLayout> {
    let header = read_header(reader, atoms)?;
    let (scanned_bytes, payload_bytes) = if atoms <= 9 {
        (HEADER_BYTES, 12 * atoms)
    } else {
        let packed = read_packed_header(reader, atoms)?;
        (
            HEADER_BYTES + PACKED_HEADER_BYTES,
            packed.length.next_multiple_of(4),
        )
    };
    Ok(FrameLayout {
        step: header.step,
        scanned_bytes,
        payload_bytes: u64::try_from(payload_bytes).map_err(io::Error::other)?,
        coordinates: true,
        omitted: [false; 4],
    })
}

struct FrameHeader {
    step: i32,
    time: f64,
    cell: Option<UnitCell>,
}

fn read_header(reader: &mut impl Read, atoms: usize) -> io::Result<FrameHeader> {
    let magic = read_i32(reader)?;
    if magic != XTC_MAGIC {
        return Err(invalid(format!(
            "unsupported XTC magic {magic} (expected {XTC_MAGIC})"
        )));
    }
    let header_count = read_i32(reader)?;
    if header_count <= 0 || usize::try_from(header_count).ok() != Some(atoms) {
        return Err(invalid(format!(
            "XTC has {header_count} atoms; topology has {atoms}"
        )));
    }
    let step = read_i32(reader)?;
    let time = read_float(reader)?;
    if !time.is_finite() {
        return Err(invalid("expected finite XTC frame time"));
    }
    let cell = unit_cell_nm([
        read_vector(reader)?,
        read_vector(reader)?,
        read_vector(reader)?,
    ])
    .map_err(invalid)?;
    let coordinate_count = read_i32(reader)?;
    if coordinate_count != header_count {
        return Err(invalid(format!(
            "coordinate count {coordinate_count} disagrees with header count {header_count}"
        )));
    }
    Ok(FrameHeader { step, time, cell })
}

pub(super) fn decode_frame(
    reader: &mut impl Read,
    topology: &Topology,
) -> io::Result<(CoordinateFrame, i32)> {
    let atoms = topology.atom_count();
    let FrameHeader { step, time, cell } = read_header(reader, atoms)?;
    let mut positions = Vec::new();
    positions
        .try_reserve_exact(atoms)
        .map_err(io::Error::other)?;
    if atoms <= 9 {
        for _ in 0..atoms {
            positions.push(read_vector(reader)?.map(|value| value * ANGSTROM_PER_NM));
        }
    } else {
        decode_packed(reader, atoms, &mut positions)?;
    }
    let mut frame = CoordinateFrame::new(
        topology,
        positions,
        AtomMask::all(atoms),
        FrameProperties::empty(),
    )
    .and_then(|frame| frame.with_time_ps(time))
    .map_err(io::Error::other)?;
    if let Some(cell) = cell {
        frame = frame.with_unit_cell(cell);
    }
    Ok((frame, step))
}

struct PackedHeader {
    precision: f64,
    minima: [i64; 3],
    maxima: [i64; 3],
    widths: [u32; 3],
    delta_index: usize,
    length: usize,
}

fn read_packed_header(reader: &mut impl Read, atoms: usize) -> io::Result<PackedHeader> {
    let precision = read_float(reader)?;
    if !precision.is_finite() || precision <= 0.0 {
        return Err(invalid("expected positive finite XTC coordinate precision"));
    }
    let minima = read_int_vector(reader)?;
    let maxima = read_int_vector(reader)?;
    let mut widths = [0; 3];
    for axis in 0..3 {
        let width = maxima[axis] - minima[axis] + 1;
        widths[axis] = u32::try_from(width)
            .ok()
            .filter(|width| *width > 0)
            .ok_or_else(|| invalid("invalid packed XTC coordinate bounds"))?;
    }
    let delta_index =
        usize::try_from(read_i32(reader)?).map_err(|_| invalid("invalid XTC delta index"))?;
    delta_radix(delta_index)?;
    let length = usize::try_from(read_i32(reader)?)
        .ok()
        // Three 32-bit components and six control bits bound the cost per atom.
        .filter(|length| {
            *length > 0 && *length <= PACKED_FRAME_BYTE_LIMIT.min(atoms.saturating_mul(13))
        })
        .ok_or_else(|| invalid("invalid or oversized packed XTC frame"))?;
    Ok(PackedHeader {
        precision,
        minima,
        maxima,
        widths,
        delta_index,
        length,
    })
}

fn decode_packed(
    reader: &mut impl Read,
    atoms: usize,
    positions: &mut Vec<PositionAngstrom>,
) -> io::Result<()> {
    let PackedHeader {
        precision,
        minima,
        maxima,
        widths,
        mut delta_index,
        length,
    } = read_packed_header(reader, atoms)?;
    let mut packed = Vec::new();
    packed.try_reserve_exact(length).map_err(io::Error::other)?;
    packed.resize(length, 0);
    reader.read_exact(&mut packed)?;
    reader.read_exact(&mut [0; 3][..(4 - length % 4) % 4])?;
    let mut bits = Bits {
        bytes: &packed,
        offset: 0,
    };
    let absolute_bits = if widths.iter().any(|width| *width > 0x00ff_ffff) {
        None
    } else {
        let product = widths.map(u128::from).into_iter().product::<u128>();
        Some((u128::BITS - product.leading_zeros()) as usize)
    };
    let mut run = 0;
    while positions.len() < atoms {
        let offsets = if let Some(count) = absolute_bits {
            bits.triplet(count, widths)?
        } else {
            let [x, y, z] = widths.map(|width| (u32::BITS - width.leading_zeros()) as usize);
            [bits.take(x)?, bits.take(y)?, bits.take(z)?]
        };
        let base = std::array::from_fn(|axis| minima[axis] + i64::from(offsets[axis]));
        let mut adjustment = 0;
        if bits.take(1)? != 0 {
            let descriptor = bits.take(5)?;
            run = (descriptor / 3) as usize;
            adjustment = [-1, 0, 1][(descriptor % 3) as usize];
        }
        if run >= atoms - positions.len() {
            return Err(invalid("packed XTC run exceeds coordinate count"));
        }
        let mut previous = base;
        let radix = delta_radix(delta_index)?;
        for index in 0..run {
            let delta = bits.triplet(delta_index, [radix; 3])?;
            previous = std::array::from_fn(|axis| {
                previous[axis] + i64::from(delta[axis]) - i64::from(radix / 2)
            });
            push_position(positions, previous, minima, maxima, precision)?;
            // The writer swaps the first two coordinates in a delta run.
            if index == 0 {
                push_position(positions, base, minima, maxima, precision)?;
            }
        }
        if run == 0 {
            push_position(positions, base, minima, maxima, precision)?;
        }
        delta_index = delta_index
            .checked_add_signed(adjustment)
            .ok_or_else(|| invalid("invalid XTC delta index"))?;
        delta_radix(delta_index)?;
    }
    if packed.len() * 8 - bits.offset >= 8 {
        return Err(invalid("extra bytes in packed XTC coordinates"));
    }
    Ok(())
}

fn push_position(
    positions: &mut Vec<PositionAngstrom>,
    xyz: [i64; 3],
    minima: [i64; 3],
    maxima: [i64; 3],
    precision: f64,
) -> io::Result<()> {
    if (0..3).any(|axis| !(minima[axis]..=maxima[axis]).contains(&xyz[axis])) {
        return Err(invalid("packed XTC coordinate outside declared bounds"));
    }
    let [x, y, z] = xyz.map(i32::try_from);
    let outside = |_| invalid("packed XTC coordinate outside signed 32-bit range");
    let xyz = [
        x.map_err(outside)?,
        y.map_err(outside)?,
        z.map_err(outside)?,
    ];
    positions.push(xyz.map(|value| f64::from(value) / precision * ANGSTROM_PER_NM));
    Ok(())
}

fn delta_radix(index: usize) -> io::Result<u32> {
    DELTA_RADICES
        .get(index)
        .copied()
        .filter(|_| index >= FIRST_DELTA_INDEX)
        .ok_or_else(|| invalid("invalid XTC delta index"))
}

struct Bits<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Bits<'_> {
    fn take(&mut self, mut count: usize) -> io::Result<u32> {
        let mut result = 0;
        while count != 0 {
            let byte = self
                .bytes
                .get(self.offset / 8)
                .ok_or_else(|| invalid("truncated packed XTC coordinates"))?;
            let available = 8 - self.offset % 8;
            let take = available.min(count);
            let mask = (1_u32 << take) - 1;
            result = (result << take) | ((u32::from(*byte) >> (available - take)) & mask);
            self.offset += take;
            count -= take;
        }
        Ok(result)
    }

    fn triplet(&mut self, count: usize, widths: [u32; 3]) -> io::Result<[u32; 3]> {
        // Each group is MSB-first in the bitstream. Groups form a little-endian mixed-radix integer.
        let mut packed = 0_u128;
        for offset in (0..count).step_by(8) {
            packed |= u128::from(self.take((count - offset).min(8))?) << offset;
        }
        let [x, y, z] = widths.map(u128::from);
        let last = packed % z;
        packed /= z;
        let middle = packed % y;
        let first = packed / y;
        if first >= x {
            return Err(invalid("packed XTC integer outside declared bounds"));
        }
        let outside = |_| invalid("packed XTC integer outside unsigned 32-bit range");
        Ok([
            u32::try_from(first).map_err(outside)?,
            u32::try_from(middle).map_err(outside)?,
            u32::try_from(last).map_err(outside)?,
        ])
    }
}

fn read_int_vector(reader: &mut impl Read) -> io::Result<[i64; 3]> {
    Ok([read_i32(reader)?, read_i32(reader)?, read_i32(reader)?].map(i64::from))
}

fn read_vector(reader: &mut impl Read) -> io::Result<[f64; 3]> {
    Ok([
        read_float(reader)?,
        read_float(reader)?,
        read_float(reader)?,
    ])
}
