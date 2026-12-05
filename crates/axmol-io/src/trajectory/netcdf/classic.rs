use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

use super::invalid;

const HEADER_LIMIT: u64 = 16 * 1024 * 1024;
const LIST_LIMIT: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Type {
    Byte,
    Char,
    Short,
    Int,
    Float,
    Double,
}

impl Type {
    fn read(reader: &mut impl Read) -> io::Result<Self> {
        match read_u32(reader)? {
            1 => Ok(Self::Byte),
            2 => Ok(Self::Char),
            3 => Ok(Self::Short),
            4 => Ok(Self::Int),
            5 => Ok(Self::Float),
            6 => Ok(Self::Double),
            kind => Err(invalid(format!("invalid classic NetCDF type {kind}"))),
        }
    }

    fn width(self) -> u64 {
        match self {
            Self::Byte | Self::Char => 1,
            Self::Short => 2,
            Self::Int | Self::Float => 4,
            Self::Double => 8,
        }
    }
}

#[derive(Debug)]
pub(super) struct Attribute {
    pub(super) kind: Type,
    pub(super) bytes: Vec<u8>,
}

pub(super) type Attributes = BTreeMap<String, Attribute>;

#[derive(Debug)]
pub(super) struct Variable {
    pub(super) dimensions: Vec<usize>,
    pub(super) attributes: Attributes,
    pub(super) kind: Type,
    pub(super) begin: u64,
    vsize: u32,
}

#[derive(Debug)]
pub(super) struct Classic {
    pub(super) frames: usize,
    pub(super) dimensions: Vec<(String, u32)>,
    pub(super) attributes: Attributes,
    pub(super) variables: BTreeMap<String, Variable>,
    end: u64,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::trajectory) struct Records {
    pub(crate) first: u64,
    pub(crate) stride: u64,
    pub(crate) len: usize,
}

impl Classic {
    pub(super) fn read(
        reader: &mut impl Read,
        file_len: u64,
        frame_limit: usize,
    ) -> io::Result<Self> {
        let limit = file_len.min(HEADER_LIMIT);
        let mut reader = reader.take(limit);
        let mut magic = [0; 4];
        reader.read_exact(&mut magic)?;
        let wide = match &magic {
            b"CDF\x01" => false,
            b"CDF\x02" => true,
            _ => return Err(invalid("expected classic NetCDF CDF-1 or CDF-2")),
        };
        let records = read_u32(&mut reader)?;
        if records == u32::MAX {
            return Err(invalid("streaming NetCDF record count is unsupported"));
        }
        let frames = records as usize;
        if frames == 0 || frames > frame_limit {
            return Err(invalid(format!(
                "AMBER NetCDF frame count must be 1–{frame_limit}"
            )));
        }

        let count = read_list_len(&mut reader, 10)?;
        let mut dimensions = Vec::with_capacity(count);
        let mut names = BTreeSet::new();
        let mut unlimited = false;
        for _ in 0..count {
            let name = read_name(&mut reader)?;
            let size = read_u32(&mut reader)?;
            if !names.insert(name.clone()) {
                return Err(invalid(format!("duplicate NetCDF dimension {name}")));
            }
            if size == 0 && std::mem::replace(&mut unlimited, true) {
                return Err(invalid("multiple unlimited NetCDF dimensions"));
            }
            dimensions.push((name, size));
        }

        let attributes = read_attributes(&mut reader)?;
        let count = read_list_len(&mut reader, 11)?;
        let mut variables = BTreeMap::new();
        for _ in 0..count {
            let name = read_name(&mut reader)?;
            let variable = read_variable(&mut reader, wide)?;
            if variables.insert(name.clone(), variable).is_some() {
                return Err(invalid(format!("duplicate NetCDF variable {name}")));
            }
        }
        Ok(Self {
            frames,
            dimensions,
            attributes,
            variables,
            end: limit - reader.limit(),
        })
    }

    pub(super) fn dimension(&self, name: &str, expected: usize) -> io::Result<usize> {
        self.dimensions
            .iter()
            .position(|(key, length)| key == name && *length as usize == expected)
            .ok_or_else(|| {
                invalid(format!(
                    "expected NetCDF dimension {name} of length {expected}"
                ))
            })
    }

    /// Validate the complete physical layout, including fields the AMBER reader skips.
    pub(super) fn records(&self, file_len: u64) -> io::Result<Records> {
        let mut fixed = Vec::new();
        let mut records = Vec::new();
        for (name, variable) in &self.variables {
            let (bytes, record) = self.variable_size(name, variable)?;
            let padded = padded_size(bytes)?;
            let vsize = u32::try_from(padded).unwrap_or(u32::MAX);
            if variable.vsize != vsize || variable.begin < self.end || variable.begin % 4 != 0 {
                return Err(invalid(format!("invalid NetCDF size or offset for {name}")));
            }
            if record {
                records.push((variable.begin, bytes, padded));
            } else {
                fixed.push((variable.begin, padded));
            }
        }

        fixed.sort_unstable();
        records.sort_unstable();
        let &(first, _, _) = records
            .first()
            .ok_or_else(|| invalid("NetCDF contains no record variables"))?;
        let mut end = self.end;
        for (begin, bytes) in fixed {
            if begin < end {
                return Err(invalid("overlapping fixed NetCDF variables"));
            }
            end = checked_end(begin, bytes)?;
        }
        if end > first {
            return Err(invalid("NetCDF fixed variables overlap the records"));
        }

        end = first;
        for &(begin, bytes, padded) in &records {
            if begin != end {
                return Err(invalid("NetCDF record variables are not contiguous"));
            }
            // Classic NetCDF omits padding when it has only one record variable.
            end = checked_end(begin, if records.len() == 1 { bytes } else { padded })?;
        }
        let stride = end - first;
        let required = stride
            .checked_mul(self.frames as u64)
            .and_then(|bytes| first.checked_add(bytes))
            .ok_or_else(|| invalid("NetCDF record range overflow"))?;
        if required > file_len {
            return Err(invalid("truncated NetCDF records"));
        }
        Ok(Records {
            first,
            stride,
            len: self.frames,
        })
    }

    fn variable_size(&self, name: &str, variable: &Variable) -> io::Result<(u64, bool)> {
        let mut bytes = variable.kind.width();
        let mut record = false;
        for (axis, &id) in variable.dimensions.iter().enumerate() {
            let Some((_, length)) = self.dimensions.get(id) else {
                return Err(invalid(format!("invalid NetCDF dimension ID in {name}")));
            };
            if *length == 0 {
                if axis != 0 {
                    return Err(invalid(format!(
                        "unlimited NetCDF dimension must be first in {name}"
                    )));
                }
                record = true;
            } else {
                bytes = bytes
                    .checked_mul(u64::from(*length))
                    .ok_or_else(|| invalid(format!("NetCDF variable size overflow for {name}")))?;
            }
        }
        Ok((bytes, record))
    }
}

fn read_variable(reader: &mut io::Take<impl Read>, wide: bool) -> io::Result<Variable> {
    let count = read_count(reader)?;
    let dimensions = (0..count)
        .map(|_| read_u32(reader).map(|id| id as usize))
        .collect::<io::Result<_>>()?;
    let attributes = read_attributes(reader)?;
    let kind = Type::read(reader)?;
    let vsize = read_u32(reader)?;
    let begin = if wide {
        u64::from_be_bytes(read_bytes(reader)?)
    } else {
        u64::from(read_u32(reader)?)
    };
    Ok(Variable {
        dimensions,
        attributes,
        kind,
        begin,
        vsize,
    })
}

fn read_attributes(reader: &mut io::Take<impl Read>) -> io::Result<Attributes> {
    let count = read_list_len(reader, 12)?;
    let mut attributes = BTreeMap::new();
    for _ in 0..count {
        let name = read_name(reader)?;
        let kind = Type::read(reader)?;
        let bytes = u64::from(read_u32(reader)?) * kind.width();
        if padded_size(bytes)? > reader.limit() {
            return Err(invalid(format!(
                "NetCDF attribute {name} exceeds header bounds"
            )));
        }
        let bytes = usize::try_from(bytes).map_err(io::Error::other)?;
        let bytes = read_value(reader, bytes)?;
        if attributes
            .insert(name.clone(), Attribute { kind, bytes })
            .is_some()
        {
            return Err(invalid(format!("duplicate NetCDF attribute {name}")));
        }
    }
    Ok(attributes)
}

fn read_name(reader: &mut impl Read) -> io::Result<String> {
    let count = read_u32(reader)?;
    if !(1..=256).contains(&count) {
        return Err(invalid("invalid NetCDF name length"));
    }
    String::from_utf8(read_value(reader, count as usize)?)
        .map_err(|_| invalid("NetCDF name is not UTF-8"))
}

fn read_value(reader: &mut impl Read, bytes: usize) -> io::Result<Vec<u8>> {
    let mut value = vec![0; bytes];
    reader.read_exact(&mut value)?;
    let mut padding = [0; 3];
    reader.read_exact(&mut padding[..(4 - bytes % 4) % 4])?;
    Ok(value)
}

fn padded_size(size: u64) -> io::Result<u64> {
    Ok(checked_end(size, 3)? & !3)
}

fn checked_end(begin: u64, size: u64) -> io::Result<u64> {
    begin
        .checked_add(size)
        .ok_or_else(|| invalid("NetCDF range overflow"))
}

fn read_list_len(reader: &mut impl Read, expected: u32) -> io::Result<usize> {
    let tag = read_u32(reader)?;
    let count = read_count(reader)?;
    if tag == expected || (tag == 0 && count == 0) {
        return Ok(count);
    }
    Err(invalid(format!(
        "invalid NetCDF list tag {tag}, expected {expected}"
    )))
}

fn read_count(reader: &mut impl Read) -> io::Result<usize> {
    let count = read_u32(reader)?;
    if count > LIST_LIMIT {
        return Err(invalid(format!(
            "NetCDF header list exceeds {LIST_LIMIT} entries"
        )));
    }
    Ok(count as usize)
}

fn read_u32(reader: &mut impl Read) -> io::Result<u32> {
    Ok(u32::from_be_bytes(read_bytes(reader)?))
}

pub(super) fn read_bytes<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
