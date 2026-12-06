use serde::Deserialize;

use super::{BinaryCifImportError, reserve};

const VALUE_LIMIT: usize = 8 * 1024 * 1024;
type DecodeResult<T> = Result<T, &'static str>;

#[derive(Deserialize)]
pub(super) struct EncodedData<'a> {
    #[serde(borrow)]
    encoding: Vec<Encoding<'a>>,
    data: &'a [u8],
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
enum Encoding<'a> {
    ByteArray {
        #[serde(rename = "type")]
        data_type: u8,
    },
    FixedPoint {
        factor: f64,
        src_type: u8,
    },
    IntervalQuantization {
        min: f64,
        max: f64,
        num_steps: u32,
        src_type: u8,
    },
    RunLength {
        src_size: usize,
        src_type: u8,
    },
    Delta {
        origin: i64,
        src_type: u8,
    },
    IntegerPacking {
        byte_count: u8,
        src_size: usize,
        is_unsigned: bool,
    },
    StringArray {
        #[serde(borrow)]
        data_encoding: Vec<Encoding<'a>>,
        string_data: &'a str,
        #[serde(borrow)]
        offset_encoding: Vec<Encoding<'a>>,
        offsets: &'a [u8],
    },
    #[serde(other)]
    Unknown,
}

pub(super) enum Values<'a> {
    Integers(Vec<i64>),
    Numbers(Vec<f64>),
    Strings(Vec<&'a str>),
}

impl Values<'_> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Integers(values) => values.len(),
            Self::Numbers(values) => values.len(),
            Self::Strings(values) => values.len(),
        }
    }

    pub(super) fn token(
        &self,
        index: usize,
        remaining: &mut usize,
    ) -> Result<(String, bool), BinaryCifImportError> {
        let value = match self {
            Self::Integers(values) => values[index].to_string(),
            Self::Numbers(values) => values[index].to_string(),
            Self::Strings(values) => {
                reserve(remaining, Some(values[index].len()))?;
                return Ok((values[index].to_owned(), true));
            }
        };
        reserve(remaining, Some(value.len()))?;
        Ok((value, false))
    }

    fn into_integers(self) -> DecodeResult<Vec<i64>> {
        match self {
            Self::Integers(values) => Ok(values),
            _ => Err("expected integer data for this encoding"),
        }
    }
}

impl<'a> EncodedData<'a> {
    pub(super) fn decode(&self) -> DecodeResult<Values<'a>> {
        if let [
            Encoding::StringArray {
                data_encoding,
                string_data,
                offset_encoding,
                offsets,
            },
        ] = self.encoding.as_slice()
        {
            let indices = decode_numbers(self.data, data_encoding)?.into_integers()?;
            let offsets = decode_numbers(offsets, offset_encoding)?.into_integers()?;
            return decode_strings(string_data, &offsets, indices).map(Values::Strings);
        }
        decode_numbers(self.data, &self.encoding)
    }
}

fn decode_numbers<'a>(bytes: &[u8], encoding: &[Encoding<'_>]) -> DecodeResult<Values<'a>> {
    let Some((Encoding::ByteArray { data_type }, transforms)) = encoding.split_last() else {
        return Err("numeric encoding must end in ByteArray");
    };
    let mut values = decode_byte_array(bytes, *data_type)?;
    for transform in transforms.iter().rev() {
        let integers = values.into_integers()?;
        values = match *transform {
            Encoding::FixedPoint { factor, src_type } => {
                if !factor.is_finite() || factor <= 0.0 {
                    return Err("FixedPoint factor must be positive and finite");
                }
                map_floats(integers, src_type, |value| {
                    let value =
                        i32::try_from(value).map_err(|_| "FixedPoint value exceeds Int32")?;
                    Ok(f64::from(value) / factor)
                })?
            }
            Encoding::IntervalQuantization {
                min,
                max,
                num_steps,
                src_type,
            } => {
                let range = max - min;
                if !range.is_finite() || range < 0.0 || num_steps < 2 {
                    return Err("invalid IntervalQuantization interval or step count");
                }
                let last_step = num_steps - 1;
                map_floats(integers, src_type, |value| {
                    let value = u32::try_from(value)
                        .map_err(|_| "IntervalQuantization index outside declared steps")?;
                    if value > last_step {
                        return Err("IntervalQuantization index outside declared steps");
                    }
                    Ok(min + range * (f64::from(value) / f64::from(last_step)))
                })?
            }
            Encoding::RunLength { src_size, src_type } => {
                Values::Integers(run_length(&integers, src_size, src_type)?)
            }
            Encoding::Delta { origin, src_type } => {
                Values::Integers(delta(integers, origin, src_type)?)
            }
            Encoding::IntegerPacking {
                byte_count,
                src_size,
                is_unsigned,
            } => Values::Integers(integer_packing(
                integers,
                byte_count,
                src_size,
                is_unsigned,
            )?),
            _ => return Err("unsupported or misplaced BinaryCIF encoding"),
        };
    }
    Ok(values)
}

fn decode_byte_array<'a>(bytes: &[u8], data_type: u8) -> DecodeResult<Values<'a>> {
    match data_type {
        1 => read_array(bytes, |value| i64::from(i8::from_le_bytes(value))).map(Values::Integers),
        2 => read_array(bytes, |value| i64::from(i16::from_le_bytes(value))).map(Values::Integers),
        3 => read_array(bytes, |value| i64::from(i32::from_le_bytes(value))).map(Values::Integers),
        4 => read_array(bytes, |value| i64::from(u8::from_le_bytes(value))).map(Values::Integers),
        5 => read_array(bytes, |value| i64::from(u16::from_le_bytes(value))).map(Values::Integers),
        6 => read_array(bytes, |value| i64::from(u32::from_le_bytes(value))).map(Values::Integers),
        32 => read_array(bytes, |value| f64::from(f32::from_le_bytes(value))).map(Values::Numbers),
        33 => read_array(bytes, f64::from_le_bytes).map(Values::Numbers),
        _ => Err("unsupported ByteArray numeric type"),
    }
}

fn read_array<T, const N: usize>(
    bytes: &[u8],
    convert: impl Fn([u8; N]) -> T,
) -> DecodeResult<Vec<T>> {
    let (chunks, tail) = bytes.as_chunks::<N>();
    if !tail.is_empty() {
        return Err("truncated ByteArray element");
    }
    check_size(chunks.len())?;
    Ok(chunks.iter().copied().map(convert).collect())
}

fn check_size(size: usize) -> DecodeResult<()> {
    if size > VALUE_LIMIT {
        return Err("encoding exceeds the limit of 8388608 values per array");
    }
    Ok(())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Float32 is the declared source precision"
)]
fn map_floats<'a>(
    values: Vec<i64>,
    ty: u8,
    convert: impl Fn(i64) -> DecodeResult<f64>,
) -> DecodeResult<Values<'a>> {
    let converted = values.into_iter().map(convert);
    match ty {
        32 => converted
            .map(|value| value.map(|value| f64::from(value as f32)))
            .collect::<DecodeResult<_>>()
            .map(Values::Numbers),
        33 => converted.collect::<DecodeResult<_>>().map(Values::Numbers),
        _ => Err("expected Float32 or Float64 source type"),
    }
}

fn integer_bounds(ty: u8) -> DecodeResult<(i64, i64)> {
    match ty {
        1 => Ok((i64::from(i8::MIN), i64::from(i8::MAX))),
        2 => Ok((i64::from(i16::MIN), i64::from(i16::MAX))),
        3 => Ok((i64::from(i32::MIN), i64::from(i32::MAX))),
        4 => Ok((0, i64::from(u8::MAX))),
        5 => Ok((0, i64::from(u16::MAX))),
        6 => Ok((0, i64::from(u32::MAX))),
        _ => Err("expected integer source type"),
    }
}

fn delta(mut values: Vec<i64>, mut previous: i64, ty: u8) -> DecodeResult<Vec<i64>> {
    let (min, max) = integer_bounds(ty)?;
    if !(min..=max).contains(&previous) {
        return Err("Delta origin outside source integer type");
    }
    let modulus = max - min + 1;
    for value in &mut values {
        // Delta differences are stored in fixed-width integer arrays.
        previous = min + (previous + *value - min).rem_euclid(modulus);
        *value = previous;
    }
    Ok(values)
}

fn run_length(input: &[i64], size: usize, ty: u8) -> DecodeResult<Vec<i64>> {
    check_size(size)?;
    let (min, max) = integer_bounds(ty)?;
    let (pairs, tail) = input.as_chunks::<2>();
    if !tail.is_empty() {
        return Err("truncated RunLength pair");
    }
    let mut result = Vec::new();
    for &[value, count] in pairs {
        if !(min..=max).contains(&value) {
            return Err("RunLength value outside source integer type");
        }
        let count = usize::try_from(count).map_err(|_| "negative RunLength count")?;
        if count == 0 || count > size - result.len() {
            return Err("invalid RunLength count for declared decoded size");
        }
        result.resize(result.len() + count, value);
    }
    if result.len() != size {
        return Err("RunLength does not produce declared decoded size");
    }
    Ok(result)
}

fn integer_packing(
    input: Vec<i64>,
    byte_count: u8,
    size: usize,
    unsigned: bool,
) -> DecodeResult<Vec<i64>> {
    check_size(size)?;
    let ty = match (byte_count, unsigned) {
        (1, false) => 1,
        (2, false) => 2,
        (1, true) => 4,
        (2, true) => 5,
        _ => return Err("IntegerPacking byte count must be 1 or 2"),
    };
    if size == input.len() {
        return Ok(input);
    }
    let (min, max) = integer_bounds(ty)?;
    let mut result = Vec::with_capacity(size.min(input.len()));
    let mut sum = 0;
    let mut continued = false;
    for value in input {
        if !(min..=max).contains(&value) || result.len() == size {
            return Err("invalid IntegerPacking value or decoded size");
        }
        sum += value;
        continued = value == max || (!unsigned && value == min);
        if !continued {
            let value = i32::try_from(sum).map_err(|_| "IntegerPacking sum exceeds Int32")?;
            result.push(i64::from(value));
            sum = 0;
        }
    }
    if continued || result.len() != size {
        return Err("IntegerPacking does not produce declared decoded size");
    }
    Ok(result)
}

fn decode_strings<'a>(
    data: &'a str,
    offsets: &[i64],
    indices: Vec<i64>,
) -> DecodeResult<Vec<&'a str>> {
    let [0, ends @ ..] = offsets else {
        return Err("StringArray offsets must start at zero");
    };
    // Encoders count offsets in UTF-16 code units, Unicode scalars, or UTF-8 bytes.
    // The final offset identifies the unit whenever the resulting slices differ.
    let last = usize::try_from(*offsets.last().unwrap_or(&0))
        .map_err(|_| "negative StringArray offset")?;
    let width = if last == data.len() {
        char::len_utf8
    } else if last == data.encode_utf16().count() {
        char::len_utf16
    } else if last == data.chars().count() {
        |_| 1
    } else {
        return Err("StringArray final offset does not match string data length");
    };
    let mut dictionary = Vec::with_capacity(ends.len());
    let mut chars = data.chars();
    let mut cursor = 0;
    let mut byte = 0;
    for &end in ends {
        let end = usize::try_from(end).map_err(|_| "negative StringArray offset")?;
        let start = byte;
        while cursor < end {
            let character = chars
                .next()
                .ok_or("StringArray offset outside string data")?;
            cursor += width(character);
            byte += character.len_utf8();
        }
        if end != cursor {
            return Err("StringArray offset splits a character or is out of order");
        }
        dictionary.push(&data[start..byte]);
    }
    indices
        .into_iter()
        .map(|index| match index {
            -1 => Ok(""),
            0 if dictionary.is_empty() => Ok(""),
            _ => usize::try_from(index)
                .ok()
                .and_then(|index| dictionary.get(index).copied())
                .ok_or("StringArray index outside dictionary"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverses_packing_run_length_delta_and_fixed_point() {
        let encoding = [
            Encoding::FixedPoint {
                factor: 1000.0,
                src_type: 33,
            },
            Encoding::Delta {
                origin: -1200,
                src_type: 3,
            },
            Encoding::RunLength {
                src_size: 3,
                src_type: 3,
            },
            Encoding::IntegerPacking {
                src_size: 4,
                byte_count: 1,
                is_unsigned: false,
            },
            Encoding::ByteArray { data_type: 1 },
        ];
        let Values::Numbers(values) = decode_numbers(&[0, 1, 127, 1, 2], &encoding).unwrap() else {
            panic!("expected decoded coordinate values");
        };
        assert_eq!(values, [-1.2, -1.072, -0.944]);
        assert_eq!(
            integer_packing(vec![-128, -1, 127, 0], 1, 2, false).unwrap(),
            [-129, 127]
        );
        assert_eq!(
            integer_packing(vec![65535, 0, 123], 2, 2, true).unwrap(),
            [65535, 123]
        );
        assert!(integer_packing(vec![1, 127], 1, 1, false).is_err());
        assert!(run_length(&[5, 2], 1, 3).is_err());
        assert!(run_length(&[5, 1], VALUE_LIMIT + 1, 3).is_err());
        assert!(decode_byte_array(&[1], 2).is_err());
    }

    #[test]
    fn interval_quantization_honors_steps_and_precision() {
        let encoding = [
            Encoding::IntervalQuantization {
                min: -1.0,
                max: 2.0,
                num_steps: 4,
                src_type: 32,
            },
            Encoding::ByteArray { data_type: 4 },
        ];
        let Values::Numbers(values) = decode_numbers(&[0, 3, 1, 2], &encoding).unwrap() else {
            panic!("expected decoded coordinates");
        };
        assert_eq!(values, [-1.0, 2.0, 0.0, 1.0]);
        assert!(decode_numbers(&[4], &encoding).is_err());
    }

    #[test]
    fn string_dictionaries_keep_unicode_boundaries_and_empty_values() {
        for offsets in [[0, 1, 3, 4], [0, 1, 2, 3], [0, 1, 5, 6]] {
            assert_eq!(
                decode_strings("A𝛼?", &offsets, vec![1, -1, 0, 2]).unwrap(),
                ["𝛼", "", "A", "?"]
            );
        }
        assert_eq!(decode_strings("", &[0], vec![0, -1]).unwrap(), ["", ""]);
        assert!(decode_strings("A𝛼?", &[0, 2, 4], vec![0]).is_err());
        assert!(decode_strings("A𝛼?", &[0, 1, 4], vec![2]).is_err());
    }
}
