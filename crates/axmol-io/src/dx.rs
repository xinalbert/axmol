//! Regular, axis-aligned ASCII `OpenDX` scalar grids as written by APBS.

use std::{fs::File, path::Path};

/// Maximum number of scalar grid points accepted by the adapter.
pub const DX_POINT_LIMIT: usize = 4_000_000;

/// One sampled scalar field with Cartesian grid coordinates in angstroms.
#[derive(Debug)]
pub struct DxGrid {
    field_name: Option<String>,
    counts: [u32; 3],
    origin: [f32; 3],
    spacing: [f32; 3],
    values: Vec<f32>,
    range: [f32; 2],
}

impl DxGrid {
    /// Optional field object name supplied in the file footer.
    #[must_use]
    pub fn field_name(&self) -> Option<&str> {
        self.field_name.as_deref()
    }

    /// Grid point counts, in XYZ order.
    #[must_use]
    pub const fn counts(&self) -> [u32; 3] {
        self.counts
    }

    /// Position of the first sample, in angstroms.
    #[must_use]
    pub const fn origin(&self) -> [f32; 3] {
        self.origin
    }

    /// Positive step along each Cartesian axis, in angstroms.
    #[must_use]
    pub const fn spacing(&self) -> [f32; 3] {
        self.spacing
    }

    /// Scalar samples in source order, with Z changing fastest.
    #[must_use]
    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// Minimum and maximum sample in the source scalar units.
    #[must_use]
    pub const fn range(&self) -> [f32; 2] {
        self.range
    }
}

/// Reads a local ASCII `OpenDX` field, with a bounded text and point budget.
///
/// # Errors
/// Returns an error for I/O failures, invalid headers or samples, and grids
/// outside the supported regular single-field subset.
pub fn import_dx_file(path: impl AsRef<Path>) -> Result<DxGrid, String> {
    import_dx_file_cancellable(path, &|| false)
}

/// Reads an ASCII `OpenDX` field with cancellation during reading and parsing.
///
/// # Errors
/// Returns an error for cancellation or any failure of [`import_dx_file`].
pub fn import_dx_file_cancellable(
    path: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<DxGrid, String> {
    let file = File::open(path).map_err(|error| format!("failed to read OpenDX text: {error}"))?;
    let bytes = crate::file::read_bounded(file, crate::TEXT_BYTE_LIMIT, cancelled)
        .map_err(|error| format!("failed to read OpenDX text: {error}"))?;
    let text =
        std::str::from_utf8(&bytes).map_err(|error| format!("invalid OpenDX text: {error}"))?;
    import_text_cancellable(text, cancelled)
}

/// Parses an APBS-style scalar grid with inline float or double samples.
///
/// # Errors
/// Returns an error when the input is not a supported regular single-field
/// grid, or when a coordinate or sample cannot be represented as finite f32.
pub fn import_dx_text(text: &str) -> Result<DxGrid, String> {
    import_text_cancellable(text, &|| false)
}

fn import_text_cancellable(text: &str, cancelled: &impl Fn() -> bool) -> Result<DxGrid, String> {
    let stopped = std::cell::Cell::new(false);
    let result = parse_text(text, &|| {
        let stop = stopped.get() || cancelled();
        stopped.set(stop);
        stop
    });
    if stopped.get() || cancelled() {
        return Err("OpenDX import cancelled".into());
    }
    result
}

#[expect(
    clippy::too_many_lines,
    reason = "the sequential records make up a single grid contract"
)]
fn parse_text(text: &str, cancelled: &impl Fn() -> bool) -> Result<DxGrid, String> {
    if text.len() > crate::TEXT_BYTE_LIMIT {
        return Err("OpenDX exceeds the text size limit".into());
    }
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .take_while(|(index, _)| index % 1024 != 0 || !cancelled())
        .filter_map(|(index, line)| {
            let body = line.split_once('#').map_or(line, |(body, _)| body).trim();
            (!body.is_empty()).then_some((index + 1, body))
        });
    let (positions, dims) = read_counts(lines.next(), "gridpositions")?;
    let counts = dims.map(|dim| dim.parse::<u32>().ok().filter(|&count| count >= 2));
    let [Some(nx), Some(ny), Some(nz)] = counts else {
        return Err("OpenDX grid requires at least two points per axis".into());
    };
    let counts = [nx, ny, nz];
    let point_count = counts
        .into_iter()
        .try_fold(1_usize, |product, count| {
            product.checked_mul(count as usize)
        })
        .filter(|&count| count <= DX_POINT_LIMIT)
        .ok_or("OpenDX grid exceeds the four-million-point budget")?;

    let origin = read_vector(lines.next(), "origin")?;
    let mut spacing = [0.0; 3];
    for (axis, step) in spacing.iter_mut().enumerate() {
        let delta = read_vector(lines.next(), "delta")?;
        if delta[axis] <= 0.0
            || delta
                .iter()
                .enumerate()
                .any(|(i, &d)| i != axis && d != 0.0)
        {
            return Err("OpenDX delta must follow the positive X, Y and Z axes".into());
        }
        *step = delta[axis];
    }
    validate_extent(counts, origin, spacing)?;

    let mut lines = lines.peekable();
    let connections = if lines
        .peek()
        .is_some_and(|(_, body)| body.split_whitespace().nth(3) == Some("gridconnections"))
    {
        let (id, dims) = read_counts(lines.next(), "gridconnections")?;
        if positions == id || dims.map(|value| value.parse::<u32>().ok()) != counts.map(Some) {
            return Err(
                "OpenDX connections must have matching grid counts and a distinct object ID".into(),
            );
        }
        Some(id)
    } else {
        None
    };
    let (line, header) = lines.next().ok_or("missing OpenDX scalar array")?;
    let mut header = header.split_whitespace();
    let prefix: [Option<&str>; 12] = std::array::from_fn(|_| header.next());
    let [
        Some("object"),
        Some(data),
        Some("class"),
        Some("array"),
        Some("type"),
        Some("float" | "double"),
        Some("rank"),
        Some("0"),
        Some("items"),
        Some(items),
        Some("data"),
        Some("follows"),
    ] = prefix
    else {
        return Err(format!(
            "OpenDX line {line}: expected an inline rank-0 float or double array"
        ));
    };
    if data == positions
        || Some(data) == connections
        || items.parse::<usize>().ok() != Some(point_count)
    {
        return Err(format!(
            "OpenDX line {line}: expected a distinct data object with {point_count} samples"
        ));
    }

    let mut values = Vec::new();
    let mut range = [f32::INFINITY, f32::NEG_INFINITY];
    let mut tail = lines.peekable();
    for (line, tokens) in std::iter::once((line, header)).chain(std::iter::from_fn(|| {
        let &(line, body) = tail.peek()?;
        if is_footer(body) {
            return None;
        }
        tail.next();
        Some((line, body.split_whitespace()))
    })) {
        for token in tokens {
            if values.len() % 1024 == 0 && cancelled() {
                return Err("OpenDX import cancelled".into());
            }
            if values.len() == point_count {
                return Err(format!(
                    "OpenDX line {line}: expected a footer after {point_count} samples"
                ));
            }
            let value = finite(token)
                .ok_or_else(|| format!("OpenDX line {line}: invalid scalar sample `{token}`"))?;
            range = [range[0].min(value), range[1].max(value)];
            values.push(value);
        }
    }
    if values.len() != point_count {
        return Err(format!(
            "OpenDX expected {point_count} samples, found {}",
            values.len()
        ));
    }
    let field_name = read_footer(tail, [Some(positions), connections, Some(data)])?;
    Ok(DxGrid {
        field_name,
        counts,
        origin,
        spacing,
        values,
        range,
    })
}

fn is_footer(body: &str) -> bool {
    matches!(
        body.split_whitespace().next(),
        Some("attribute" | "object" | "component" | "end")
    )
}

fn read_footer<'a>(
    lines: impl Iterator<Item = (usize, &'a str)>,
    ids: [Option<&str>; 3],
) -> Result<Option<String>, String> {
    let mut field = None;
    let mut ended = false;
    for (line, body) in lines {
        let mut tokens = body.split_whitespace();
        let valid = !ended
            && match tokens.next() {
                Some("attribute") => {
                    tokens.next() != Some("\"dep\"")
                        || body.split_whitespace().eq([
                            "attribute",
                            "\"dep\"",
                            "string",
                            "\"positions\"",
                        ])
                }
                Some("object") if field.is_none() => {
                    field = body
                        .strip_prefix("object")
                        .and_then(|record| record.trim().strip_suffix(" class field"))
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(|name| name.trim_matches('"').to_owned());
                    field.is_some()
                }
                Some("component") if field.is_some() => {
                    let id = match tokens.next() {
                        Some("\"positions\"") => ids[0],
                        Some("\"connections\"") => ids[1],
                        Some("\"data\"") => ids[2],
                        _ => None,
                    };
                    id.is_some()
                        && tokens.next() == Some("value")
                        && tokens.next() == id
                        && tokens.next().is_none()
                }
                Some("end") if tokens.next().is_none() => {
                    ended = true;
                    true
                }
                _ => false,
            };
        if !valid {
            return Err(format!(
                "OpenDX line {line}: unsupported or mismatched grid footer"
            ));
        }
    }
    Ok(field)
}

fn read_counts<'a>(
    line: Option<(usize, &'a str)>,
    class: &str,
) -> Result<(&'a str, [&'a str; 3]), String> {
    let (line, body) = line.ok_or_else(|| format!("missing OpenDX {class} record"))?;
    let mut tokens = body.split_whitespace();
    match std::array::from_fn(|_| tokens.next()) {
        [
            Some("object"),
            Some(id),
            Some("class"),
            Some(kind),
            Some("counts"),
            Some(x),
            Some(y),
            Some(z),
            None,
        ] if kind == class => Ok((id, [x, y, z])),
        _ => Err(format!("OpenDX line {line}: expected {class} counts")),
    }
}

fn read_vector(line: Option<(usize, &str)>, label: &str) -> Result<[f32; 3], String> {
    let (line, body) = line.ok_or_else(|| format!("missing OpenDX {label} record"))?;
    let mut tokens = body.split_whitespace();
    let name = tokens.next();
    let values = std::array::from_fn(|_| tokens.next().and_then(finite));
    match values {
        [Some(x), Some(y), Some(z)] if name == Some(label) && tokens.next().is_none() => {
            Ok([x, y, z])
        }
        _ => Err(format!(
            "OpenDX line {line}: expected {label} with three finite numbers"
        )),
    }
}

fn finite(token: &str) -> Option<f32> {
    token.parse::<f32>().ok().filter(|value| value.is_finite())
}

#[expect(
    clippy::cast_precision_loss,
    reason = "each axis count is below four million"
)]
fn validate_extent(counts: [u32; 3], origin: [f32; 3], spacing: [f32; 3]) -> Result<(), String> {
    for i in 0..3 {
        let length = (counts[i] - 1) as f32 * spacing[i];
        let end = origin[i] + length;
        if !end.is_finite()
            || !length.is_finite()
            || origin[i] + spacing[i] <= origin[i]
            || end - spacing[i] >= end
        {
            return Err(
                "OpenDX grid coordinates exceed the representable extent or resolution".into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_observes_cancellation_while_reading_samples() {
        let checks = std::cell::Cell::new(0);
        let error = import_text_cancellable(GRID, &|| {
            checks.set(checks.get() + 1);
            checks.get() == 2
        })
        .unwrap_err();
        assert_eq!(error, "OpenDX import cancelled");
        assert_eq!(checks.get(), 2);
    }

    const GRID: &str = "\
# asymmetric to expose swapped dimensions
object 1 class gridpositions counts 2 3 2
origin 10 -20 30
delta 0.25 0 0
delta 0 0.5 0
delta 0 0 0.75
object 2 class gridconnections counts 2 3 2
object 3 class array type double rank 0 items 12 data follows
0 1 10 11 20 21
100 101 110 111 120 121
attribute \"dep\" string \"positions\"
object \"grid\" class field
";

    #[test]
    fn retains_anisotropic_grid_and_z_fastest_samples() {
        let grid = import_dx_text(GRID).unwrap();
        assert_eq!(grid.field_name(), Some("grid"));
        assert_eq!(grid.counts(), [2, 3, 2]);
        assert_eq!(
            grid.origin().map(f32::to_bits),
            [10.0_f32, -20.0, 30.0].map(f32::to_bits)
        );
        assert_eq!(
            grid.spacing().map(f32::to_bits),
            [0.25_f32, 0.5, 0.75].map(f32::to_bits)
        );
        assert_eq!(grid.values()[8].to_bits(), 110.0_f32.to_bits());
        assert_eq!(
            grid.range().map(f32::to_bits),
            [0.0_f32, 121.0].map(f32::to_bits)
        );
        let short = GRID.replace("object 2 class gridconnections counts 2 3 2\n", "");
        assert!(import_dx_text(&short).is_ok());
    }

    #[test]
    fn diagnoses_invalid_dx_grids() {
        for (from, to, diagnostic) in [
            (
                "gridpositions counts 2 3 2",
                "gridpositions counts 2000000 3 2",
                "budget",
            ),
            (
                "gridconnections counts 2 3 2",
                "gridconnections counts 2 2 3",
                "matching",
            ),
            ("delta 0 0.5 0", "delta 0.1 0.5 0", "positive X, Y and Z"),
            ("items 12", "items 13", "12 samples"),
            ("120 121", "120 NaN", "invalid scalar sample"),
            ("120 121", "120", "found 11"),
            ("120 121", "120 121 122", "expected a footer"),
            ("origin 10 -20 30", "origin 1e30 -20 30", "resolution"),
            (
                "string \"positions\"",
                "string \"connections\"",
                "mismatched grid footer",
            ),
            (
                "class field",
                "class field\ncomponent \"data\" value 5",
                "mismatched grid footer",
            ),
        ] {
            let error = import_dx_text(&GRID.replace(from, to)).unwrap_err();
            assert!(error.contains(diagnostic), "{error}");
        }
    }
}
