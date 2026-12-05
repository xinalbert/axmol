use std::io::{self, Read, Seek, SeekFrom};

use axmol_core::{AtomMask, CoordinateFrame, FrameProperties, Topology, UnitCell};

use super::invalid;
use classic::{Attribute, Attributes, Classic, Type, read_bytes};

mod classic;

#[cfg(test)]
mod tests;

pub(super) use classic::Records;

#[derive(Debug)]
pub(super) struct Header {
    pub(super) records: Records,
    coordinates: Field,
    time: Option<Field>,
    cell: Option<(Field, Field)>,
    pub(super) notes: Vec<String>,
}

impl Header {
    pub(super) fn read(
        reader: &mut impl Read,
        atoms: usize,
        file_len: u64,
        frame_limit: usize,
    ) -> io::Result<Self> {
        let classic = Classic::read(reader, file_len, frame_limit)?;
        let conventions = text_attribute(&classic.attributes, "Conventions")?;
        if !conventions
            .split(|character: char| character == ',' || character.is_ascii_whitespace())
            .any(|token| token == "AMBER")
            || text_attribute(&classic.attributes, "ConventionVersion")?.trim() != "1.0"
        {
            return Err(invalid("expected AMBER NetCDF trajectory convention 1.0"));
        }
        let frame = classic.dimension("frame", 0)?;
        let atom = classic.dimension("atom", atoms)?;
        let spatial = classic.dimension("spatial", 3)?;
        let records = classic.records(file_len)?;
        let coordinates = Field::new(&classic, "coordinates", &[frame, atom, spatial], "angstrom")?;
        let time = classic
            .variables
            .contains_key("time")
            .then(|| Field::new(&classic, "time", &[frame], "picosecond"))
            .transpose()?;
        let cell = read_cell_fields(&classic, frame)?;
        let omitted: Vec<_> = ["velocities", "forces"]
            .into_iter()
            .filter(|name| classic.variables.contains_key(*name))
            .collect();
        let notes = if omitted.is_empty() {
            Vec::new()
        } else {
            vec![format!("AMBER NetCDF omitted {}", omitted.join(", "))]
        };
        Ok(Self {
            records,
            coordinates,
            time,
            cell,
            notes,
        })
    }

    pub(super) fn decode_frame(
        &self,
        reader: &mut (impl Read + Seek),
        topology: &Topology,
        offset: u64,
    ) -> io::Result<CoordinateFrame> {
        let shift = offset - self.records.first;
        self.coordinates.seek(reader, shift)?;
        let atoms = topology.atom_count();
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(atoms)
            .map_err(io::Error::other)?;
        for _ in 0..atoms {
            positions.push(self.coordinates.read_triplet(reader)?);
        }
        let mut frame = CoordinateFrame::new(
            topology,
            positions,
            AtomMask::all(atoms),
            FrameProperties::empty(),
        )
        .map_err(io::Error::other)?;
        if let Some(time) = self.time {
            time.seek(reader, shift)?;
            frame = frame
                .with_time_ps(time.read(reader)?)
                .map_err(io::Error::other)?;
        }
        if let Some((lengths, angles)) = self.cell {
            lengths.seek(reader, shift)?;
            let lengths = lengths.read_triplet(reader)?;
            angles.seek(reader, shift)?;
            let angles = angles.read_triplet(reader)?;
            let cell = UnitCell::new(lengths, angles)
                .map_err(|error| invalid(format!("invalid AMBER NetCDF cell: {error}")))?;
            frame = frame.with_unit_cell(cell);
        }
        Ok(frame)
    }
}

fn read_cell_fields(classic: &Classic, frame: usize) -> io::Result<Option<(Field, Field)>> {
    match (
        classic.variables.contains_key("cell_lengths"),
        classic.variables.contains_key("cell_angles"),
    ) {
        (false, false) => Ok(None),
        (true, true) => {
            let spatial = classic.dimension("cell_spatial", 3)?;
            let angular = classic.dimension("cell_angular", 3)?;
            Ok(Some((
                Field::new(classic, "cell_lengths", &[frame, spatial], "angstrom")?,
                Field::new(classic, "cell_angles", &[frame, angular], "degree")?,
            )))
        }
        _ => Err(invalid(
            "AMBER NetCDF requires both cell_lengths and cell_angles",
        )),
    }
}

#[derive(Clone, Copy, Debug)]
enum Real {
    Float,
    Double,
}

impl Real {
    fn fill(self, attribute: Option<&Attribute>, name: &str) -> io::Result<f64> {
        match (self, attribute) {
            (Self::Float, None) => Ok(f64::from(f32::from_bits(0x7cf0_0000))),
            (Self::Double, None) => Ok(f64::from_bits(0x479e_0000_0000_0000)),
            (Self::Float, Some(attribute)) if attribute.kind == Type::Float => attribute
                .bytes
                .as_slice()
                .try_into()
                .map(|bytes| f64::from(f32::from_be_bytes(bytes)))
                .map_err(|_| invalid(format!("invalid AMBER NetCDF {name} _FillValue"))),
            (Self::Double, Some(attribute)) if attribute.kind == Type::Double => attribute
                .bytes
                .as_slice()
                .try_into()
                .map(f64::from_be_bytes)
                .map_err(|_| invalid(format!("invalid AMBER NetCDF {name} _FillValue"))),
            _ => Err(invalid(format!("invalid AMBER NetCDF {name} _FillValue"))),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Field {
    name: &'static str,
    begin: u64,
    kind: Real,
    fill: f64,
}

impl Field {
    fn new(
        classic: &Classic,
        name: &'static str,
        dimensions: &[usize],
        units: &str,
    ) -> io::Result<Self> {
        let variable = classic
            .variables
            .get(name)
            .ok_or_else(|| invalid(format!("missing AMBER NetCDF {name} variable")))?;
        let kind = match variable.kind {
            Type::Float => Real::Float,
            Type::Double => Real::Double,
            _ => {
                return Err(invalid(format!(
                    "AMBER NetCDF {name} must be float or double"
                )));
            }
        };
        if variable.dimensions != dimensions {
            return Err(invalid(format!(
                "unexpected AMBER NetCDF dimensions for {name}"
            )));
        }
        let actual = text_attribute(&variable.attributes, "units")
            .map_err(|error| invalid(format!("AMBER NetCDF {name}: {error}")))?;
        if actual.trim() != units {
            return Err(invalid(format!(
                "AMBER NetCDF {name} units must be {units}, got {actual:?}"
            )));
        }
        for attribute in ["scale_factor", "add_offset", "missing_value"] {
            if variable.attributes.contains_key(attribute) {
                return Err(invalid(format!(
                    "AMBER NetCDF {name} {attribute} is unsupported"
                )));
            }
        }
        Ok(Self {
            name,
            begin: variable.begin,
            kind,
            fill: kind.fill(variable.attributes.get("_FillValue"), name)?,
        })
    }

    fn seek(self, reader: &mut impl Seek, shift: u64) -> io::Result<()> {
        reader.seek(SeekFrom::Start(self.begin + shift))?;
        Ok(())
    }

    #[allow(clippy::float_cmp, reason = "NetCDF fill values use exact equality")]
    fn read(self, reader: &mut impl Read) -> io::Result<f64> {
        let value = match self.kind {
            Real::Float => f64::from(f32::from_be_bytes(read_bytes(reader)?)),
            Real::Double => f64::from_be_bytes(read_bytes(reader)?),
        };
        if value == self.fill || !value.is_finite() {
            return Err(invalid(format!(
                "missing or non-finite AMBER NetCDF {}",
                self.name
            )));
        }
        Ok(value)
    }

    fn read_triplet(self, reader: &mut impl Read) -> io::Result<[f64; 3]> {
        Ok([self.read(reader)?, self.read(reader)?, self.read(reader)?])
    }
}

fn text_attribute<'a>(attributes: &'a Attributes, name: &str) -> io::Result<&'a str> {
    attributes
        .get(name)
        .filter(|attribute| attribute.kind == Type::Char)
        .and_then(|attribute| std::str::from_utf8(&attribute.bytes).ok())
        .ok_or_else(|| invalid(format!("missing or invalid NetCDF {name} text attribute")))
}
