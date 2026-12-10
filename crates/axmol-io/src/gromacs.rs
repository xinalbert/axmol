pub(super) mod gro;
pub(super) mod topology;
pub(super) mod tpr;

use std::io::{self, Read};

use axmol_core::UnitCell;

pub(crate) const ANGSTROM_PER_NM: f64 = 10.0;

pub(crate) fn unit_cell_nm(vectors: [[f64; 3]; 3]) -> Result<Option<UnitCell>, String> {
    if vectors.iter().flatten().any(|value| !value.is_finite()) {
        return Err("expected finite box values".into());
    }
    if vectors.iter().flatten().all(|value| *value == 0.0) {
        return Ok(None);
    }
    let [a, b, c] = vectors;
    if a[1] != 0.0 || a[2] != 0.0 || b[2] != 0.0 || a[0] <= 0.0 || b[1] <= 0.0 || c[2] <= 0.0 {
        return Err("box must use the GROMACS vector convention with positive diagonal".into());
    }
    let lengths = vectors.map(|[x, y, z]| x.hypot(y).hypot(z));
    let angle = |left: usize, right: usize| {
        let dot = vectors[left]
            .into_iter()
            .zip(vectors[right])
            .map(|(x, y)| (x / lengths[left]) * (y / lengths[right]))
            .sum::<f64>();
        dot.clamp(-1.0, 1.0).acos().to_degrees()
    };
    UnitCell::new(
        lengths.map(|value| value * ANGSTROM_PER_NM),
        [angle(1, 2), angle(0, 2), angle(0, 1)],
    )
    .map(Some)
    .map_err(|error| error.to_string())
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn read_word(reader: &mut impl Read) -> io::Result<[u8; 4]> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn read_i32(reader: &mut impl Read) -> io::Result<i32> {
    Ok(i32::from_be_bytes(read_word(reader)?))
}

pub(crate) fn read_float(reader: &mut impl Read) -> io::Result<f64> {
    Ok(f64::from(f32::from_be_bytes(read_word(reader)?)))
}
