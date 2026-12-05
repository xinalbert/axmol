//! XDR coordinate frames from GROMACS TRR files.

use std::io::{self, Read, Seek, SeekFrom};

use axmol_core::{AtomMask, CoordinateFrame, FrameProperties, Topology};

use crate::gromacs::{ANGSTROM_PER_NM, invalid, read_float, read_i32, unit_cell_nm};
use crate::trajectory::FrameLayout;

const TRR_MAGIC: i32 = 1993;
const VERSION: &[u8; 12] = b"GMX_trn_file";

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
enum Precision {
    Single,
    Double,
}

impl Precision {
    fn width(self) -> u32 {
        match self {
            Self::Single => 4,
            Self::Double => 8,
        }
    }

    fn read(self, reader: &mut impl Read) -> io::Result<f64> {
        match self {
            Self::Single => read_float(reader),
            Self::Double => {
                let mut bytes = [0; 8];
                reader.read_exact(&mut bytes)?;
                Ok(f64::from_be_bytes(bytes))
            }
        }
    }

    fn vector(self, reader: &mut impl Read) -> io::Result<[f64; 3]> {
        Ok([self.read(reader)?, self.read(reader)?, self.read(reader)?])
    }
}

struct Header {
    layout: FrameLayout,
    precision: Precision,
    time: f64,
    box_present: bool,
    bytes_before_positions: i64,
}

fn read_header(reader: &mut impl Read, atoms: usize) -> io::Result<Header> {
    let magic = read_i32(reader)?;
    if magic != TRR_MAGIC {
        return Err(invalid(format!(
            "unsupported TRR magic {magic} (expected {TRR_MAGIC})"
        )));
    }
    // GROMACS writes a C string length before the XDR string length.
    if read_i32(reader)? != 13 || read_i32(reader)? != 12 {
        return Err(invalid("unsupported TRR version length"));
    }
    let mut version = [0; VERSION.len()];
    reader.read_exact(&mut version)?;
    if &version != VERSION {
        return Err(invalid("unsupported TRR version string"));
    }
    let mut sizes = [0_u32; 10];
    for size in &mut sizes {
        *size = u32::try_from(read_i32(reader)?).map_err(|_| invalid("negative TRR block size"))?;
    }
    let [
        input,
        energy,
        cell,
        virial,
        pressure,
        topology,
        symmetry,
        positions,
        velocities,
        forces,
    ] = sizes;
    if [input, energy, topology, symmetry]
        .into_iter()
        .any(|size| size != 0)
    {
        return Err(invalid("TRR contains unsupported legacy blocks"));
    }
    let count = read_i32(reader)?;
    if count <= 0 || usize::try_from(count).ok() != Some(atoms) {
        return Err(invalid(format!(
            "TRR has {count} atoms; topology has {atoms}"
        )));
    }
    let step = read_i32(reader)?;
    let _energy_terms = read_i32(reader)?;
    let components = u64::try_from(atoms).map_err(io::Error::other)? * 3;
    let Some((size, values)) = [
        (cell, 9),
        (positions, components),
        (velocities, components),
        (forces, components),
    ]
    .into_iter()
    .find(|&(size, _)| size != 0) else {
        return Err(invalid(
            "TRR frame has no box, positions, velocities or forces to determine precision",
        ));
    };
    let precision = if u64::from(size) == 4 * values {
        Precision::Single
    } else if u64::from(size) == 8 * values {
        Precision::Double
    } else {
        return Err(invalid(
            "invalid TRR block size for single or double precision",
        ));
    };
    let width = u64::from(precision.width());
    for (field, size, values) in [
        ("box", cell, 9),
        ("virial", virial, 9),
        ("pressure", pressure, 9),
        ("positions", positions, components),
        ("velocities", velocities, components),
        ("forces", forces, components),
    ] {
        if size != 0 && u64::from(size) != values * width {
            return Err(invalid(format!(
                "inconsistent TRR {field} block size {size}"
            )));
        }
    }
    let time = precision.read(reader)?;
    let _lambda = precision.read(reader)?;
    if !time.is_finite() {
        return Err(invalid("expected finite TRR frame time"));
    }
    Ok(Header {
        layout: FrameLayout {
            step,
            scanned_bytes: 76 + 2 * width,
            payload_bytes: sizes.into_iter().map(u64::from).sum(),
            coordinates: positions != 0,
            omitted: [virial, pressure, velocities, forces].map(|size| size != 0),
        },
        precision,
        time,
        box_present: cell != 0,
        bytes_before_positions: i64::from(virial) + i64::from(pressure),
    })
}

pub(super) fn scan_frame(reader: &mut impl Read, atoms: usize) -> io::Result<FrameLayout> {
    Ok(read_header(reader, atoms)?.layout)
}

pub(super) fn decode_frame(
    reader: &mut (impl Read + Seek),
    topology: &Topology,
) -> io::Result<CoordinateFrame> {
    let atoms = topology.atom_count();
    let header = read_header(reader, atoms)?;
    if !header.layout.coordinates {
        return Err(invalid("TRR frame has no coordinates"));
    }
    let cell = if header.box_present {
        unit_cell_nm([
            header.precision.vector(reader)?,
            header.precision.vector(reader)?,
            header.precision.vector(reader)?,
        ])
        .map_err(invalid)?
    } else {
        None
    };
    if header.bytes_before_positions != 0 {
        reader.seek(SeekFrom::Current(header.bytes_before_positions))?;
    }
    let mut positions = Vec::new();
    positions
        .try_reserve_exact(atoms)
        .map_err(io::Error::other)?;
    for _ in 0..atoms {
        positions.push(
            header
                .precision
                .vector(reader)?
                .map(|value| value * ANGSTROM_PER_NM),
        );
    }
    let mut frame = CoordinateFrame::new(
        topology,
        positions,
        AtomMask::all(atoms),
        FrameProperties::empty(),
    )
    .and_then(|frame| frame.with_time_ps(header.time))
    .map_err(io::Error::other)?;
    if let Some(cell) = cell {
        frame = frame.with_unit_cell(cell);
    }
    Ok(frame)
}
