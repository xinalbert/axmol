use std::collections::HashSet;

use super::{
    CifDocument, CifToken, ImportDiagnostic, ImportDiagnosticCode, Result, column, has_column,
    invalid, item, value,
};

const TAGS: [(&str, &str); 2] = [
    ("_space_group_symop_operation_xyz", "_space_group_symop_id"),
    ("_symmetry_equiv_pos_as_xyz", "_symmetry_equiv_pos_site_id"),
];
const MAX_OPERATIONS: usize = 192;
pub(super) const TOLERANCE: f64 = 1.0e-7;

pub(super) struct Symmetry {
    pub(super) operations: Vec<(u16, Op)>,
    pub(super) expands_cell: bool,
}

impl Symmetry {
    pub(super) fn read(
        document: &CifDocument,
        line: usize,
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) -> Result<Self> {
        for (op_tag, id_tag) in TAGS {
            if let Some(table) = document
                .loops
                .iter()
                .find(|table| has_column(table, op_tag))
            {
                return Self::explicit(
                    table
                        .rows
                        .iter()
                        .map(|row| (column(table, row, op_tag), column(table, row, id_tag))),
                    line,
                );
            }
            if let Some(token) = item(document, op_tag) {
                return Self::explicit(
                    std::iter::once((Some(token), item(document, id_tag))),
                    line,
                );
            }
        }
        let space_group = [
            "_space_group_name_h-m_alt",
            "_symmetry_space_group_name_h-m",
            "_space_group_it_number",
            "_symmetry_int_tables_number",
        ]
        .into_iter()
        .find_map(|tag| value(item(document, tag)));
        if let Some(group) =
            space_group.filter(|group| !matches!(group.replace(' ', "").as_str(), "P1" | "1"))
        {
            diagnostics.push(ImportDiagnostic::warning(ImportDiagnosticCode::UnsupportedFeature, line,
                format!("space group {group:?} has no explicit symmetry operators; showing the deposited asymmetric unit")));
        }
        Ok(Self {
            operations: vec![(1, Op::IDENTITY)],
            expands_cell: false,
        })
    }

    fn explicit<'a>(
        rows: impl Iterator<Item = (Option<&'a CifToken>, Option<&'a CifToken>)>,
        line: usize,
    ) -> Result<Self> {
        let mut ids = HashSet::new();
        let mut operations = Vec::new();
        for (index, (operation, id)) in rows.enumerate() {
            let line = operation.map_or(line, |token| token.line);
            if index >= MAX_OPERATIONS {
                return Err(invalid(line, "more than 192 explicit symmetry operations"));
            }
            let id = match id {
                Some(token) => token
                    .value
                    .parse::<u16>()
                    .ok()
                    .filter(|&id| id > 0)
                    .ok_or_else(|| invalid(token.line, "invalid symmetry operation id"))?,
                None => u16::try_from(index + 1).map_err(|error| invalid(line, error))?,
            };
            if !ids.insert(id) {
                return Err(invalid(
                    line,
                    format!("duplicate symmetry operation id {id}"),
                ));
            }
            let op = value(operation)
                .and_then(Op::parse)
                .ok_or_else(|| invalid(line, "invalid crystallographic symmetry operation"))?;
            operations.push((id, op));
        }
        if !operations.iter().any(|(_, op)| op.is_identity()) {
            return Err(invalid(
                line,
                "explicit symmetry operations must include identity",
            ));
        }
        operations.sort_by_key(|(_, op)| !op.is_identity());
        Ok(Self {
            operations,
            expands_cell: true,
        })
    }

    pub(super) fn resolve(&self, token: Option<&CifToken>) -> Option<Op> {
        let Some(token) = token else {
            return Some(Op::IDENTITY);
        };
        if !token.quoted && token.value == "." {
            return Some(Op::IDENTITY);
        }
        let text = token.value.as_str();
        let (id, shift) = text
            .split_once('_')
            .or_else(|| text.split_once(' '))
            .unwrap_or((text, "555"));
        let id = id.parse::<u16>().ok()?;
        let mut op = self.operations.iter().find(|(source, _)| *source == id)?.1;
        let [a, b, c]: [u8; 3] = shift.as_bytes().try_into().ok()?;
        for (offset, digit) in op.offset.iter_mut().zip([a, b, c]) {
            if !digit.is_ascii_digit() {
                return None;
            }
            *offset += f64::from(digit) - f64::from(b'5');
        }
        Some(op)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Op {
    axes: [[i8; 3]; 3],
    offset: [f64; 3],
}

impl Op {
    const IDENTITY: Self = Self {
        axes: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
        offset: [0.0; 3],
    };

    fn is_identity(self) -> bool {
        self.axes == Self::IDENTITY.axes
            && self
                .offset
                .iter()
                .all(|&value| wrap(value).abs() < TOLERANCE)
    }

    pub(super) fn apply(self, point: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|row| {
            let [x, y, z] = self.axes[row].map(f64::from);
            x * point[0] + y * point[1] + z * point[2] + self.offset[row]
        })
    }

    fn parse(text: &str) -> Option<Self> {
        if text.len() > 128 {
            return None;
        }
        let mut fields = text.split(',');
        let mut op = Self {
            axes: [[0; 3]; 3],
            offset: [0.0; 3],
        };
        for (axes, offset) in op.axes.iter_mut().zip(&mut op.offset) {
            (*axes, *offset) = parse_axis(fields.next()?)?;
        }
        let [a, b, c] = op.axes.map(|row| row.map(i32::from));
        let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        (fields.next().is_none() && det.abs() == 1).then_some(op)
    }
}

fn parse_axis(text: &str) -> Option<([i8; 3], f64)> {
    let text: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let mut axes = [0; 3];
    let mut offset = 0.0;
    let mut remaining = text.as_str();
    while !remaining.is_empty() {
        let sign = if let Some(term) = remaining.strip_prefix('-') {
            remaining = term;
            -1
        } else {
            remaining = remaining.strip_prefix('+').unwrap_or(remaining);
            1
        };
        let end = remaining.find(['+', '-']).unwrap_or(remaining.len());
        let (term, tail) = remaining.split_at(end);
        match term {
            "x" | "y" | "z" => {
                let coordinate = usize::from(term.as_bytes()[0] - b'x');
                if axes[coordinate] != 0 {
                    return None;
                }
                axes[coordinate] = sign;
            }
            _ => {
                let (numerator, denominator) = term.split_once('/').unwrap_or((term, "1"));
                let numerator = numerator.parse::<f64>().ok()?;
                let denominator = denominator.parse::<f64>().ok()?;
                let shift = numerator / denominator;
                if !shift.is_finite() || denominator <= 0.0 || !(0.0..=10.0).contains(&shift) {
                    return None;
                }
                offset += f64::from(sign) * shift;
            }
        }
        remaining = tail;
    }
    Some((axes, offset))
}

pub(super) fn wrap(value: f64) -> f64 {
    let wrapped = value.rem_euclid(1.0);
    if (TOLERANCE..1.0 - TOLERANCE).contains(&wrapped) {
        wrapped
    } else {
        0.0
    }
}

pub(super) fn same_position(left: [f64; 3], right: [f64; 3]) -> bool {
    left.into_iter()
        .zip(right)
        .all(|(a, b)| (a - b).abs() < TOLERANCE)
}
