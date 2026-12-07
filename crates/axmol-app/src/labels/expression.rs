use std::{borrow::Cow, fmt::Write};

use axmol_core::{AtomIndex, CoordinateFrame};
use axmol_io::ImportedStructure;

use crate::{
    AxmolApp,
    command::SceneTarget,
    measurement::SceneEndpoint,
    saved_selection::{AtomLabel, AtomLabelContent, MAX_LABEL_TEXT_CHARS},
    scalar_color::ScalarField,
    scene::AtomView,
};

use super::LabelContent;

#[derive(Clone, Copy)]
pub(crate) struct LabelExpression<'a> {
    pub selection: &'a str,
    pub expression: &'a str,
}

impl LabelExpression<'_> {
    pub fn console_text(self) -> String {
        format!("label {}, {}", self.selection, self.expression)
    }

    pub fn execute(self, app: &mut AxmolApp) -> Result<(), String> {
        let parts = parse(self.expression)?;
        let scopes = selection_scopes(app, self.selection)?;
        let mut edits = Vec::new();
        let mut missing = 0;
        for (file, view) in app.displayed_objects() {
            let Some(scope) = scopes.get(&file.node) else {
                continue;
            };
            let (record, _) = file.active.ok_or("label target has no active record")?;
            let structure = &file.result.structures()[record];
            let (object, _) = file.identity().ok_or("label target has no object")?;
            let frame = app
                .document
                .object(object)
                .map_err(|error| error.to_string())?
                .frame();
            for (slot, &selected) in scope.iter().enumerate() {
                if !selected {
                    continue;
                }
                let atom = &structure.topology().atoms()[slot];
                let index = structure
                    .topology()
                    .atom_index(atom.key())
                    .ok_or("invalid label atom")?;
                let Some(text) = render(
                    &parts,
                    structure,
                    frame,
                    &view.molecule.atoms[slot],
                    index,
                    &file.name,
                )?
                else {
                    missing += 1;
                    continue;
                };
                let label = (!text.is_empty()).then(|| AtomLabel {
                    content: AtomLabelContent::Text {
                        text: text.into_boxed_str(),
                    },
                    hidden: false,
                });
                edits.push((
                    SceneEndpoint {
                        source: file.node,
                        record,
                        atom: atom.key(),
                    },
                    label,
                ));
            }
        }
        let count = edits.len();
        if count + missing == 0 {
            return Err(format!(
                "label selection matches no atoms: {}",
                self.selection
            ));
        }
        app.edit_atom_labels(edits);
        app.say(format!(
            "label: applied to {count} atoms ({missing} missing field values)"
        ));
        Ok(())
    }
}

fn selection_scopes(
    app: &AxmolApp,
    expression: &str,
) -> Result<std::collections::HashMap<crate::object_tree::NodeId, Vec<bool>>, String> {
    if expression.is_empty() {
        return Err("label requires a selection before the comma".into());
    }
    if let Some(scopes) = app.named_selection_masks(expression.trim_matches('"')) {
        return Ok(scopes.into_iter().collect());
    }
    if SceneTarget::is_explicit_object(expression)
        || (!matches!(
            expression.to_ascii_lowercase().as_str(),
            "all" | "none" | "sele"
        ) && app
            .object_tree
            .nodes()
            .iter()
            .any(|node| node.name == expression))
    {
        let target = SceneTarget::parse(expression)?;
        let node = app
            .scene_target_node(target)?
            .ok_or("label requires an object or group")?;
        let targets = app.object_tree.targets(node)?;
        return Ok(app
            .displayed_objects()
            .filter(|(file, _)| targets.contains(&file.node))
            .map(|(file, view)| (file.node, vec![true; view.molecule.atoms.len()]))
            .collect());
    }
    app.selection_scopes(expression, true)
}

#[derive(Clone, Copy)]
enum Field {
    Name,
    ResidueName,
    ResidueId,
    ResidueNumber,
    Chain,
    Element,
    Object,
    Alt,
    Index,
    Id,
    Vdw,
    FormalCharge,
    Scalar(ScalarField),
}

impl Field {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "name" => Ok(Self::Name),
            "resn" => Ok(Self::ResidueName),
            "resi" => Ok(Self::ResidueId),
            "resv" => Ok(Self::ResidueNumber),
            "chain" => Ok(Self::Chain),
            "elem" => Ok(Self::Element),
            "model" => Ok(Self::Object),
            "alt" => Ok(Self::Alt),
            "index" => Ok(Self::Index),
            "ID" => Ok(Self::Id),
            "vdw" => Ok(Self::Vdw),
            "formal_charge" => Ok(Self::FormalCharge),
            "b" => Ok(Self::Scalar(ScalarField::BFactor)),
            "q" => Ok(Self::Scalar(ScalarField::Occupancy)),
            "partial_charge" => Ok(Self::Scalar(ScalarField::PartialCharge)),
            _ => Err(format!(
                "unknown label field {name:?}; see help label expressions"
            )),
        }
    }

    fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::ResidueNumber | Self::Index | Self::Vdw | Self::FormalCharge | Self::Scalar(_)
        )
    }

    fn value<'a>(
        self,
        structure: &'a ImportedStructure,
        frame: &'a CoordinateFrame,
        view: &'a AtomView,
        index: AtomIndex,
        object: &'a str,
    ) -> Option<Value<'a>> {
        let topology = structure.topology();
        let atom = &topology.atoms()[index.get()];
        let value = match self {
            Self::Name => Value::Text(Cow::Borrowed(&view.name)),
            Self::ResidueName => Value::Text(Cow::Borrowed(&view.residue_name)),
            Self::ResidueId => {
                Value::Text(LabelContent::ResidueId.text(view, index.get(), topology, frame)?)
            }
            Self::ResidueNumber => {
                let residue = topology.residue(view.residue_key)?;
                let number = residue.auth_sequence().or(residue.label_sequence())?;
                Value::Number(f64::from(number.numeric()?))
            }
            Self::Chain => Value::Text(Cow::Borrowed(&view.chain_id)),
            Self::Element => Value::Text(Cow::Borrowed(&view.symbol)),
            Self::Object => Value::Text(Cow::Borrowed(object)),
            Self::Alt => Value::Text(Cow::Borrowed(atom.alternate_location().unwrap_or(""))),
            Self::Index => Value::Number(f64::from(u32::try_from(index.get() + 1).ok()?)),
            Self::Id => {
                Value::Text(LabelContent::AtomId.text(view, index.get(), topology, frame)?)
            }
            Self::Vdw => Value::Number(f64::from(view.vdw)),
            Self::FormalCharge => Value::Number(f64::from(atom.formal_charge()?)),
            Self::Scalar(field) => Value::Number(field.value(structure, frame, index)?),
        };
        Some(value)
    }
}

enum Value<'a> {
    Text(Cow<'a, str>),
    Number(f64),
}

enum Part {
    Text(String),
    Field(Field, Format),
}

enum Format {
    Display,
    Decimal { width: usize, precision: usize },
}

fn render(
    parts: &[Part],
    structure: &ImportedStructure,
    frame: &CoordinateFrame,
    view: &AtomView,
    index: AtomIndex,
    object: &str,
) -> Result<Option<String>, String> {
    let mut text = String::new();
    for part in parts {
        match part {
            Part::Text(literal) => text.push_str(literal),
            Part::Field(field, format) => {
                match (field.value(structure, frame, view, index, object), format) {
                    (None, _) => return Ok(None),
                    (Some(Value::Text(value)), _) => text.push_str(&value),
                    (Some(Value::Number(value)), Format::Display) => {
                        let _ = write!(text, "{value}");
                    }
                    (Some(Value::Number(value)), Format::Decimal { width, precision }) => {
                        let _ = write!(
                            text,
                            "{value:width$.precision$}",
                            width = *width,
                            precision = *precision
                        );
                    }
                }
            }
        }
    }
    if text.chars().count() > MAX_LABEL_TEXT_CHARS {
        return Err(format!(
            "label text exceeds {MAX_LABEL_TEXT_CHARS} characters"
        ));
    }
    Ok(Some(text))
}

fn parse(input: &str) -> Result<Vec<Part>, String> {
    if input.len() > 8192 {
        return Err("label expression exceeds 8192 bytes".into());
    }
    let (first, rest) = term(input)?;
    if let Some(operands) = rest.strip_prefix('%') {
        let Part::Text(format) = first else {
            return Err("label format requires a quoted string before '%'".into());
        };
        return parse_format(&format, operands.trim());
    }
    let mut parts = vec![first];
    let mut rest = rest;
    while let Some(next) = rest.strip_prefix('+') {
        let (part, tail) = term(next)?;
        parts.push(part);
        rest = tail;
    }
    if !rest.is_empty() {
        return Err(format!(
            "unexpected label expression input {rest:?}; see help label expressions"
        ));
    }
    Ok(parts)
}

fn term(input: &str) -> Result<(Part, &str), String> {
    let input = input.trim_start();
    if let Some(quote @ ('\'' | '"')) = input.chars().next() {
        let mut text = String::new();
        let mut chars = input[1..].char_indices();
        while let Some((index, ch)) = chars.next() {
            match ch {
                ch if ch == quote => {
                    return Ok((Part::Text(text), input[index + 2..].trim_start()));
                }
                '\\' => match chars.next() {
                    Some((_, escaped @ ('\\' | '\'' | '"'))) => text.push(escaped),
                    _ => return Err("label strings accept escaped quotes and backslashes".into()),
                },
                _ => text.push(ch),
            }
        }
        return Err("unterminated quoted label string".into());
    }
    let end = input
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .unwrap_or(input.len());
    if end == 0 {
        return Err("expected a label field or quoted text; see help label expressions".into());
    }
    let (name, tail) = input.split_at(end);
    Ok((
        Part::Field(Field::parse(name)?, Format::Display),
        tail.trim_start(),
    ))
}

fn parse_format(mut pattern: &str, operands: &str) -> Result<Vec<Part>, String> {
    let names = operands
        .strip_prefix('(')
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or(operands);
    let mut fields = names.split(',').map(|name| Field::parse(name.trim()));
    let mut parts = Vec::new();
    while let Some((literal, spec)) = pattern.split_once('%') {
        parts.push(Part::Text(literal.into()));
        if let Some(tail) = spec.strip_prefix('%') {
            parts.push(Part::Text("%".into()));
            pattern = tail;
            continue;
        }
        let field = fields.next().ok_or("too few fields for label format")??;
        let (format, tail) = if let Some(tail) = spec.strip_prefix('s') {
            (Format::Display, tail)
        } else {
            decimal_format(spec, field)?
        };
        parts.push(Part::Field(field, format));
        pattern = tail;
    }
    if fields.next().is_some() {
        return Err("too many fields for label format".into());
    }
    parts.push(Part::Text(pattern.into()));
    Ok(parts)
}

fn decimal_format(input: &str, field: Field) -> Result<(Format, &str), String> {
    let (width, rest) = format_number(input, 0, 32)?;
    let (precision, rest) = if let Some(rest) = rest.strip_prefix('.') {
        if !rest.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            return Err("expected label precision after '.'".into());
        }
        format_number(rest, 0, 12)?
    } else {
        (6, rest)
    };
    let rest = rest
        .strip_prefix('f')
        .ok_or("label format supports %s, %f and %%")?;
    if !field.is_numeric() {
        return Err("label %f format requires a numeric field".into());
    }
    Ok((Format::Decimal { width, precision }, rest))
}

fn format_number(input: &str, default: usize, max: usize) -> Result<(usize, &str), String> {
    let digit_count = input.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, rest) = input.split_at(digit_count);
    if digits.is_empty() {
        return Ok((default, rest));
    }
    let value = digits
        .parse::<usize>()
        .ok()
        .filter(|&value| value <= max)
        .ok_or_else(|| format!("label format number must be in 0..={max}"))?;
    Ok((value, rest))
}

#[cfg(test)]
mod tests {
    use axmol_io::{ImportFormat, import_text};

    use super::*;

    const STRUCTURE: &str = concat!(
        "ATOM 1 CA GLY A 200B 0 0 0 0.1246 1.7\n",
        "ATOM 2 O  GLY A 200B 1 0 0 -0.3516 1.45\n",
        "ATOM 3 N  HIS B 12   3 0 0 -0.014 1.55\n",
    );

    fn texts(app: &AxmolApp) -> Vec<&str> {
        app.saved_selection
            .labels
            .values()
            .flat_map(|labels| labels.values())
            .filter_map(|label| match &label.content {
                AtomLabelContent::Text { text } => Some(text.as_ref()),
                AtomLabelContent::Field(_) => None,
            })
            .collect()
    }

    #[test]
    fn label_expressions_set_and_clear_exact_atoms_without_changing_selection() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(STRUCTURE, ImportFormat::Pqr, "charged.pqr");
        app.run_command("select chain B");
        let picked = app.selected_atoms();
        assert_eq!(picked.len(), 1);

        app.run_command("label chain A, chain");
        assert_eq!(texts(&app), ["A", "A"]);
        app.run_command(r#"label name CA, "%s-%s" % (resn,resi)"#);
        assert_eq!(texts(&app), ["GLY-200B", "A"]);
        app.run_command(r#"label resi 200, "%1.3f" % partial_charge"#);
        assert_eq!(texts(&app), ["0.125", "-0.352"]);
        app.run_command("label chain B, 'site, ' + resn");
        assert_eq!(texts(&app), ["0.125", "-0.352", "site, HIS"]);
        app.run_command(r#"label resi 200, """#);
        assert_eq!(texts(&app), ["site, HIS"]);
        assert_eq!(app.selected_atoms(), picked);

        app.run_command("unselect");
        assert_eq!(texts(&app), ["site, HIS"]);
        app.run_command("scene undo");
        assert_eq!(texts(&app), ["0.125", "-0.352", "site, HIS"]);
        app.run_command("scene redo");
        assert_eq!(texts(&app), ["site, HIS"]);
    }

    #[test]
    fn label_expressions_use_named_sets_and_reject_invalid_formats_before_editing() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(STRUCTURE, ImportFormat::Pqr, "first.pqr");
        app.append_result(
            import_text(ImportFormat::Pqr, STRUCTURE).unwrap(),
            "second.pqr".into(),
        )
        .unwrap();
        app.run_command("select sele, name CA");
        app.run_command("sele save pocket");
        app.run_command("unselect");
        app.run_command(r#"label pocket, "%s, %s (100%%)" % (resn,model)"#);
        assert_eq!(
            texts(&app),
            ["GLY, first.pqr (100%)", "GLY, second.pqr (100%)"]
        );

        for (expression, error) in [
            (r#""%1.3f" % name"#, "numeric field"),
            (r#""%s %s" % (name)"#, "too few fields"),
            (r#""%s" % (name,chain)"#, "too many fields"),
            (r#""%.99f" % partial_charge"#, "0..=12"),
            ("unknown", "unknown label field"),
        ] {
            app.run_command(&format!("label all, {expression}"));
            assert!(
                app.log.last().unwrap().contains(error),
                "{:?}",
                app.log.last()
            );
            assert_eq!(
                texts(&app),
                ["GLY, first.pqr (100%)", "GLY, second.pqr (100%)"]
            );
        }
        app.run_command("label pocket, b");
        assert!(app.log.last().unwrap().contains("2 missing field values"));
        assert_eq!(
            texts(&app),
            ["GLY, first.pqr (100%)", "GLY, second.pqr (100%)"]
        );
        assert_eq!(app.selection_count(), 0);
    }
}
