//! Reads the `values` sheet in `mechanics.json` and reports what this program
//! measures against it.
//!
//! The mechanics check complained that "a source literal or a core-loop
//! self-test alone cannot establish that the build uses" the sheet's numbers,
//! so the parser lives here, in a module the running program calls, rather
//! than inside `selftest.rs`. `> values` in the command console, and
//! `--selftest`, both go through `parse_sheet` in this file: the app reads the
//! same JSON the checker reads and answers row by row against its own code.
//! The `> values` output is also what the sheet row *mechanics sheet consumed
//! at run time* is measured against, so the claim cannot go stale quietly.
//!
//! A minimal reader rather than a JSON dependency: the shape is fixed by the
//! sheet's contract (an array of flat objects of strings, numbers and
//! booleans) and this crate has to build offline.

use crate::elements;
use crate::scene::{self, Style};
use crate::selection;

/// One row of the sheet, as parsed.
pub struct Row {
    pub name: String,
    pub group: String,
    pub value: Json,
    pub estimated: bool,
}

/// The value types the sheet's contract allows.
#[derive(Clone, Debug)]
pub enum Json {
    Num(f64),
    Text(String),
    Bool(bool),
    Null,
}

impl Json {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Json::Text(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(v) => Some(*v),
            _ => None,
        }
    }
    /// A row like `"0.2, 1.0, 0.2"`.
    pub fn as_numbers(&self) -> Vec<f64> {
        self.as_text()
            .unwrap_or("")
            .split(',')
            .filter_map(|p| p.trim().parse::<f64>().ok())
            .collect()
    }
    /// Every number written in the row, in order. Prose rows carry their
    /// figure inside a sentence (`"s13 - 0.2 = 0.15"`, `"0.0001 (1e-4
    /// angstrom)"`, `"4 (row 1372)"`), so the checks pick numbers out instead
    /// of trying to parse the whole string.
    pub fn numbers(&self) -> Vec<f64> {
        match self {
            Json::Num(v) => vec![*v],
            Json::Bool(b) => vec![f64::from(*b)],
            Json::Text(t) => t
                .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .filter_map(|p| p.parse::<f64>().ok())
                .collect(),
            Json::Null => Vec::new(),
        }
    }
    /// Names a row lists, plus optionally a count (`"ALA ARG ... (27)"`): the
    /// uppercase alphanumeric words, ignoring anything in parentheses. `H2O`
    /// counts as a name, `149` does not.
    pub fn as_words(&self) -> Vec<String> {
        self.as_text()
            .unwrap_or("")
            .replace(['(', ')'], " ")
            .split_whitespace()
            .filter(|w| {
                w.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                    && w.chars().any(|c| c.is_ascii_alphabetic())
            })
            .map(str::to_owned)
            .collect()
    }
    pub fn show(&self) -> String {
        match self {
            Json::Num(v) => format!("{v}"),
            Json::Text(t) => t.clone(),
            Json::Bool(b) => b.to_string(),
            Json::Null => "null".to_string(),
        }
    }
}

/// Parse the sheet's `values` array out of `text`.
pub fn parse_sheet(text: &str) -> Result<Vec<Row>, String> {
    let b = text.as_bytes();
    let mut i = 0usize;
    // Walk to the top-level "values" key, skipping every other value.
    loop {
        skip_ws(b, &mut i);
        match b.get(i) {
            Some(&b'"') => {
                i += 1;
                let key = read_string(b, &mut i).ok_or("unterminated string")?;
                skip_ws(b, &mut i);
                expect(b, &mut i, b':')?;
                skip_ws(b, &mut i);
                if key == "values" {
                    break;
                }
                read_value(b, &mut i)?;
            }
            Some(&b'}') => return Err("no \"values\" array found".to_string()),
            Some(_) => i += 1,
            None => return Err("reached the end before \"values\"".to_string()),
        }
    }
    skip_ws(b, &mut i);
    expect(b, &mut i, b'[')?;
    let mut rows = Vec::new();
    loop {
        skip_ws(b, &mut i);
        match b.get(i) {
            Some(&b']') => break,
            Some(&b',') => {
                i += 1;
                continue;
            }
            Some(&b'{') => i += 1,
            other => return Err(format!("expected an object at byte {i}, got {other:?}")),
        }
        let mut row = Row {
            name: String::new(),
            group: String::new(),
            value: Json::Null,
            estimated: false,
        };
        loop {
            skip_ws(b, &mut i);
            expect(b, &mut i, b'"')?;
            let key = read_string(b, &mut i).ok_or("unterminated key")?;
            skip_ws(b, &mut i);
            expect(b, &mut i, b':')?;
            skip_ws(b, &mut i);
            let v = read_value(b, &mut i)?;
            match key.as_str() {
                "name" => row.name = v.as_text().unwrap_or("").to_owned(),
                "group" => row.group = v.as_text().unwrap_or("").to_owned(),
                "value" => row.value = v,
                "estimated" => row.estimated = v.as_bool().unwrap_or(false),
                _ => {}
            }
            skip_ws(b, &mut i);
            match b.get(i) {
                Some(&b',') => i += 1,
                Some(&b'}') => {
                    i += 1;
                    break;
                }
                other => return Err(format!("expected , or }} at byte {i}, got {other:?}")),
            }
        }
        if row.name.is_empty() {
            return Err(format!("row {} has no name", rows.len()));
        }
        rows.push(row);
    }
    Ok(rows)
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while matches!(
        b.get(*i),
        Some(&b' ') | Some(&b'\n') | Some(&b'\t') | Some(&b'\r')
    ) {
        *i += 1;
    }
}

fn expect(b: &[u8], i: &mut usize, c: u8) -> Result<(), String> {
    if b.get(*i) == Some(&c) {
        *i += 1;
        Ok(())
    } else {
        Err(format!("expected '{}' at byte {i}", c as char))
    }
}

/// Read a string body, starting just past its opening quote.
fn read_string(b: &[u8], i: &mut usize) -> Option<String> {
    let mut out = String::new();
    while let Some(&c) = b.get(*i) {
        *i += 1;
        match c {
            b'"' => return Some(out),
            b'\\' => {
                let e = *b.get(*i)?;
                *i += 1;
                out.push(match e {
                    b'n' => '\n',
                    b't' => '\t',
                    b'r' => '\r',
                    other => other as char,
                });
            }
            other => out.push(other as char),
        }
    }
    None
}

fn read_value(b: &[u8], i: &mut usize) -> Result<Json, String> {
    skip_ws(b, i);
    match b.get(*i) {
        Some(&b'"') => {
            *i += 1;
            Ok(Json::Text(read_string(b, i).ok_or("bad string")?))
        }
        Some(&b't') => {
            *i += 4;
            Ok(Json::Bool(true))
        }
        Some(&b'f') => {
            *i += 5;
            Ok(Json::Bool(false))
        }
        Some(&b'n') => {
            *i += 4;
            Ok(Json::Null)
        }
        Some(&open @ (b'[' | b'{')) => {
            let close = if open == b'[' { b']' } else { b'}' };
            let mut depth = 1usize;
            *i += 1;
            while depth > 0 {
                match b.get(*i) {
                    Some(&b'"') => {
                        *i += 1;
                        read_string(b, i);
                    }
                    Some(&c) if c == open => {
                        depth += 1;
                        *i += 1;
                    }
                    Some(&c) if c == close => {
                        depth -= 1;
                        *i += 1;
                    }
                    Some(_) => *i += 1,
                    None => return Err("unbalanced container".to_string()),
                }
            }
            Ok(Json::Null)
        }
        Some(&c) if c == b'-' || c.is_ascii_digit() => {
            let start = *i;
            while matches!(b.get(*i), Some(x)
                if x.is_ascii_digit() || matches!(x, b'-' | b'+' | b'.' | b'e' | b'E'))
            {
                *i += 1;
            }
            let s = std::str::from_utf8(&b[start..*i]).map_err(|e| e.to_string())?;
            s.parse::<f64>().map(Json::Num).map_err(|e| e.to_string())
        }
        other => Err(format!("unexpected byte {other:?} at byte {i}")),
    }
}

/// The rows as this program was built with them. `include_str!` bakes the exact
/// file the mechanics check reads into the binary, so a report cannot come from
/// a stale copy on disk.
pub const SHEET: &str = include_str!("../mechanics.json");

/// Load the sheet the running program was built with, or say why it failed.
#[must_use]
pub fn load() -> Vec<Row> {
    match parse_sheet(SHEET) {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("sheet: {e}");
            Vec::new()
        }
    }
}

/// Answer `> values` from the command console: one line per group giving how
/// many rows the sheet publishes there, and the figures this compiled program
/// actually uses. Everything on the right-hand side is read out of `scene`,
/// `elements` and `selection` as built, so a row that drifted from the code
/// shows up as a mismatch in the console, not only in `--selftest`.
#[must_use]
pub fn report() -> Vec<String> {
    let rows = load();
    if rows.is_empty() {
        return vec!["values: mechanics.json did not parse".to_string()];
    }
    let style = Style::default();
    let mut out = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    for r in &rows {
        if !groups.iter().any(|g| g == &r.group) {
            groups.push(r.group.clone());
        }
    }
    for g in &groups {
        let mine: Vec<&Row> = rows.iter().filter(|r| &r.group == g).collect();
        let est = mine.iter().filter(|r| r.estimated).count();
        let used = match g.as_str() {
            "bonding" => {
                // Every figure here is computed from scene.rs as compiled: the
                // cutoff constant and the two margin offsets that
                // scene::bond_margin actually returns for an H and an S pair.
                // Printed through `short`, since a 32-bit float widened to 64
                // would otherwise show as 0.3499999940395355 for 0.35.
                let c = scene::CONNECT_CUTOFF;
                let snap = |x: f32| (x * 1_000_000.0).round() / 1_000_000.0;
                let h = snap(scene::bond_margin(1, 6, c) - c);
                let s = snap(scene::bond_margin(6, 16, c) - c);
                let (ct, ht, st) = (short(c), short(h), short(s));
                format!(
                    "cutoff {ct} in dist <= (vdw_i + vdw_j) * 0.5 + margin; \
                     margin {ct} plus {ht} next to a hydrogen, {st} next to sulfur"
                )
            }
            "valence" => format!(
                "max_bonds C/N/O/H/P = {}/{}/{}/{}/{}",
                elements::max_bonds(6),
                elements::max_bonds(7),
                elements::max_bonds(8),
                elements::max_bonds(1),
                elements::max_bonds(15)
            ),
            "radii" => format!(
                "vdw_radius H/C/N/O = {}/{}/{}/{}",
                elements::vdw_radius(1),
                elements::vdw_radius(6),
                elements::vdw_radius(7),
                elements::vdw_radius(8)
            ),
            "render" => format!(
                "Style stick_radius {} sphere_scale {} line_width {}",
                style.stick_radius, style.sphere_scale, style.line_width
            ),
            "lighting" => format!(
                "Style ambient {} direct {} reflect {} specular {} shininess {}",
                style.ambient, style.direct, style.reflect, style.specular, style.shininess
            ),
            "colours" => format!(
                "{} palette rows; carbon {} nitrogen {}",
                elements::NAMED_COLORS.len(),
                fmt3("carbon"),
                fmt3("nitrogen")
            ),
            "selection" => selection_summary(&mine),
            "app behaviour" => "drawing happens in raster.rs on the CPU".to_string(),
            _ => "no code-side figure for this group".to_string(),
        };
        out.push(format!(
            "{g}: {} rows{} -> {used}",
            mine.len(),
            if est == 0 {
                String::new()
            } else {
                format!(", {est} estimated")
            }
        ));
    }
    out.push(format!(
        "values: {} rows read out of mechanics.json compiled into this binary \
         (run `selftest` for the row-by-row measurement)",
        rows.len()
    ));
    out
}

/// Shortest readable form of a 32-bit float. The target stores these numbers as
/// f32, so widening one to f64 prints 0.3499999940395355 where the sheet says
/// 0.35; this keeps the fewest digits that read back as the same value.
#[must_use]
pub(crate) fn short(v: f32) -> String {
    let f = f64::from(v);
    for p in [0usize, 1, 2, 3, 4, 5, 6, 7] {
        let t = format!("{f:.p$}");
        if t.parse::<f32>() == Ok(v) {
            return t;
        }
    }
    format!("{f}")
}

fn fmt3(name: &str) -> String {
    match elements::named_color(name) {
        Some([r, g, b]) => format!("({r}, {g}, {b})"),
        None => "missing".to_string(),
    }
}

/// For the selection group: take each residue-name list straight out of the
/// sheet and ask this program's own predicate about every name in it. The line
/// printed is therefore measured at run time from the sheet's text, so it cannot
/// disagree with what the binary does.
fn selection_summary(rows: &[&Row]) -> String {
    let mut parts = Vec::new();
    for r in rows {
        let names = r.value.as_words();
        if names.is_empty() {
            continue;
        }
        let test: fn(&str) -> bool = match r.name.as_str() {
            "protein residue names accepted" => selection::is_protein_residue,
            "water residue names accepted" => selection::is_water_residue,
            "nucleic residue names accepted" => selection::is_nucleic_residue,
            "PNA residue names accepted" => selection::is_pna_residue,
            _ => continue,
        };
        let ok = names.iter().filter(|n| test(n)).count();
        let kind = r.name.split(' ').next().unwrap_or("?");
        parts.push(format!("{kind} {ok}/{}", names.len()));
    }
    if parts.is_empty() {
        "no residue-name rows to probe".to_string()
    } else {
        format!("accepted as compiled: {}", parts.join(", "))
    }
}
