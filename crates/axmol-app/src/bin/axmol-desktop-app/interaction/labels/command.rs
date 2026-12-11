use crate::{
    AxmolApp,
    command::{Command, SceneTarget, Selection, split_at_top_level_comma},
    object_panel::{SceneCommand, parse_label_style_property},
    object_tree::LabelStyleProperty,
};

use super::placement::LabelMove;
use super::{LabelContent, expression::LabelExpression};

const USAGE: &str = "usage: label FIELD|name|clear|style PROPERTY [VALUE] [, TARGET]";

pub(crate) const LABEL_HELP_TOPICS: &[&str] = &["expressions", "fields", "style", "targets"];

const EXPRESSION_HELP: &[&str] = &[
    "label SELECTION, EXPRESSION   evaluate once for each matching atom",
    "Use all, sele, a named selection, a scene object or group, or an atom selection expression.",
    "Atom fields: name, resn, resi, resv, chain, elem, model, alt, index, ID, vdw, formal_charge, partial_charge, q, b.",
    "resi includes the insertion code. resv is the numeric residue number. index starts at 1.",
    "q and b read occupancy and B-factor from the current frame. partial_charge uses imported charge in e.",
    "Use a field, quoted text, '+' concatenation, or a quoted format with '%' and one field or a tuple.",
    "Formats: %s for text, %f for decimals, %.3f for three decimals, %1.3f for width 1, %% for a percent sign.",
    "Use empty quotes to clear matching atom labels. Atoms missing a referenced property keep their existing label.",
    "Labels stay attached to the atoms after unselect and are saved with the scene. Use scene undo to revert a command.",
    "Examples",
    "label chain A, chain",
    "label name CA, \"%s-%s\" % (resn,resi)",
    "label name CA, resn + \"-\" + resi",
    "label resi 200, \"%1.3f\" % partial_charge",
    "label resi 200, \"\"",
];

const TARGET_HELP: &[&str] = &[
    "Label targets",
    "  active    active object (default when the target is omitted)",
    "  sele      current selection, for FIELD and clear",
    "  NAME      a named selection, for FIELD and clear; preserves the current selection",
    "Labels attached with sele stay on those atoms after unselect. Select them again to clear or hide their labels.",
    "  #ID       an object or group ID from scene list",
    "  \"NAME\"    an object or group name. Quote names with spaces.",
    "Group changes apply to the current descendants. Selection labels use each object's style.",
    "Examples",
    "label atom-name, sele",
    "label chains, \"My complex\"",
];

const STYLE_HELP: &[&str] = &[
    "label style PROPERTY [VALUE] [, TARGET]   applies to an object or group",
    "  font sans|mono        proportional or monospace font (default sans)",
    "  size POINTS           6–32 pt (default 11 for molecular labels, 12 for object names)",
    "  color COLOR           text color (default white)",
    "  background none|COLOR   label fill (default none, transparent)",
    "  line show|hide        connector line visibility (default hide)",
    "  line-color COLOR      connector line color",
    "  line-width POINTS     0.5–4 pt (default 1)",
    "  offset X Y            −80 to 80 pt per axis. Positive values move right and down.",
    "  reset                 restore the default style",
    "COLOR accepts a named color, #RGB, #RRGGBB, 0xRRGGBB, rgb(R,G,B) in 0..255, or linear RGB in 0..1.",
    "Examples",
    "label style font mono",
    "label style size 18, #2",
    "label style color yellow, #2",
    "label style background black, #2",
    "label style background none, #2",
    "label style line show, #2",
    "label style line-color 0.2 0.7 0.9, #2",
    "label style line-width 2, #2",
    "label style offset 20 -12, #2",
    "label style reset, #2",
];

impl AxmolApp {
    pub(crate) fn label_help(&mut self, topic: Option<&str>) {
        let topic = topic.map(str::to_ascii_lowercase);
        let topic = topic.as_deref();
        if let Some(topic) = topic
            && !LABEL_HELP_TOPICS.contains(&topic)
        {
            self.say(format!(
                "Unknown label help topic {topic:?}. Use help label [expressions|fields|style|targets]."
            ));
            return;
        }
        if topic.is_none() {
            for line in [
                "label FIELD [, TARGET]       set the molecular label field",
                "label SELECTION, EXPRESSION  set atom labels using fields and formatting",
                "label name [on|off] [, TARGET]   show or hide the object name (default on)",
                "label clear [, TARGET]       remove configured labels",
                "label move #SOURCE name X Y   move an object name label",
                "label move #SOURCE:RECORD:INDEX KIND X Y   move a single molecular label",
                "Records start at 1. Atom, residue and chain indices start at 0. Use selection-atom, selection-residue or selection-chain for selection labels. Use X Y = 0 0 to reset.",
                "Use hide labels, TARGET and show labels, TARGET to toggle visibility and keep the field and style.",
                "Use help label expressions, help label fields, help label style, or help label targets.",
                "Examples",
                "label name off",
                "label clear, sele",
            ] {
                self.say(line);
            }
        }
        if matches!(topic, None | Some("fields")) {
            self.say("Label fields");
            for (content, name, title) in LabelContent::OPTIONS {
                let detail = match content {
                    LabelContent::Residues => "One label per residue, e.g. GLY-10A",
                    LabelContent::Chains => "One label per chain",
                    LabelContent::AtomIndex => "1-based atom index in the current record",
                    LabelContent::BFactor => "B-factor from the current frame",
                    LabelContent::Occupancy => "Occupancy from the current frame",
                    LabelContent::VdwRadius => "van der Waals radius in Å",
                    _ => title,
                };
                self.say(format!("  {name:<14} {detail}"));
            }
            self.say("Labels follow visible atoms with coordinates in the current frame.");
            self.say("Examples");
            self.say("label residues");
            self.say("label b-factor, #2");
        }
        if matches!(topic, None | Some("targets")) {
            for &line in TARGET_HELP {
                self.say(line);
            }
        }
        if matches!(topic, None | Some("style")) {
            for &line in STYLE_HELP {
                self.say(line);
            }
        }
        if matches!(topic, None | Some("expressions")) {
            for &line in EXPRESSION_HELP {
                self.say(line);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LabelAction {
    Content(LabelContent),
    Name(bool),
    Clear,
    Style(LabelStyleProperty),
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axmol_io::{ImportFormat, import_text};

    use super::*;

    #[test]
    fn label_help_lists_accepted_fields_and_focused_examples() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        let mut help = |command| {
            app.log.clear();
            app.run_command(command);
            app.log[1..].to_vec()
        };
        let overview = help("help label");
        assert_eq!(help("label --help"), overview);
        assert_eq!(help("HELP LABEL"), overview);
        for (_, field, _) in LabelContent::OPTIONS {
            assert!(
                overview
                    .iter()
                    .any(|line| line.split_whitespace().next() == Some(field)),
                "Missing {field} in label help"
            );
        }
        assert!(overview.iter().any(|line| line == "label atom-name, sele"));
        assert!(overview.iter().any(|line| line == "label clear, sele"));

        let style = help("help label style");
        assert_eq!(help("label style --help"), style);
        assert!(style.iter().any(|line| line.contains("6–32 pt")));
        assert!(style.iter().any(|line| line.contains("0.5–4 pt")));
        assert!(style.iter().any(|line| line.contains("0..1")));
        let examples = style
            .iter()
            .skip(1)
            .filter_map(|line| line.strip_prefix("label "));
        for arguments in examples {
            assert!(LabelCommand::parse(arguments).is_ok(), "{arguments}");
        }
        assert!(
            help("help label fields")
                .iter()
                .any(|line| line == "label b-factor, #2")
        );
        assert!(
            help("help label targets")
                .iter()
                .any(|line| line == "label chains, \"My complex\"")
        );
        let expressions = help("help label expressions");
        assert_eq!(help("label expressions --help"), expressions);
        assert!(
            expressions
                .iter()
                .any(|line| line == r#"label resi 200, "%1.3f" % partial_charge"#)
        );
        assert!(
            expressions
                .iter()
                .any(|line| line == r#"label resi 200, """#)
        );
    }

    #[test]
    fn label_resolves_the_active_object_explicit_groups_and_selection() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        let structure = "1\nProbe\nC 0 0 0\n";
        app.load_text(structure, ImportFormat::Xyz, "one.xyz");
        app.append_result(
            import_text(ImportFormat::Xyz, structure).unwrap(),
            "two.xyz".into(),
        )
        .unwrap();
        app.run_command("label residues");
        assert_eq!(app.object_tree.node(1).unwrap().label_content, None);
        assert_eq!(
            app.object_tree.node(2).unwrap().label_content,
            Some(LabelContent::Residues)
        );

        app.run_command("scene group \"My complex\"");
        app.run_command("scene move 1 3");
        app.run_command("scene move 2 3");
        app.run_command("label chains, \"My complex\"");
        for id in [1, 2] {
            assert_eq!(
                app.object_tree.node(id).unwrap().label_content,
                Some(LabelContent::Chains)
            );
        }
        app.run_command("scene undo");
        assert_eq!(app.object_tree.node(1).unwrap().label_content, None);
        app.run_command("scene redo");
        app.run_command("label style size 18, #1");
        app.run_command("label name, #1");
        app.run_command("label name off, #1");
        let node = app.object_tree.node(1).unwrap();
        assert_eq!(node.label_style.size, Some(18.0));
        assert_eq!(node.label_content, Some(LabelContent::Chains));
        assert!(!node.label);

        app.run_command("select sele, all");
        app.run_command("label atom-name, sele");
        assert!(
            app.selected_atoms().into_iter().all(|atom| app
                .saved_selection
                .label(atom)
                .unwrap()
                .content
                == crate::saved_selection::AtomLabelContent::Field(LabelContent::AtomName))
        );
        app.run_command("label clear, sele");
        assert!(app.saved_selection.labels.is_empty());
        assert_eq!(
            app.object_tree.node(2).unwrap().label_content,
            Some(LabelContent::Chains)
        );

        for arguments in [
            "residues,",
            "chains, #wrong",
            "name, sele",
            "style size 20, sele",
        ] {
            assert!(LabelCommand::parse(arguments).is_err(), "{arguments}");
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LabelCommand<'a> {
    Preset {
        action: LabelAction,
        target: SceneTarget<'a>,
    },
    Expression(LabelExpression<'a>),
    Move(LabelMove),
}

impl<'a> LabelCommand<'a> {
    pub(crate) fn parse(arguments: &'a str) -> Result<Self, String> {
        if let Some((word, rest)) = arguments.split_once(char::is_whitespace)
            && word == "move"
            && split_at_top_level_comma(arguments).is_none()
        {
            return LabelMove::parse(rest).map(Self::Move);
        }
        if let Some((selection, expression)) = split_at_top_level_comma(arguments) {
            let selection = selection.trim();
            let (word, value) = selection
                .split_once(char::is_whitespace)
                .map_or((selection, ""), |(word, value)| (word, value.trim()));
            let legacy = matches!(
                (word, value),
                ("name", "" | "on" | "off") | ("clear", "") | ("style", _)
            ) || LabelContent::parse(selection).is_some();
            if !legacy {
                return Ok(Self::Expression(LabelExpression {
                    selection,
                    expression: expression.trim(),
                }));
            }
        }
        Self::parse_preset(arguments)
    }

    fn parse_preset(arguments: &'a str) -> Result<Self, String> {
        let (action, target) = if let Some((action, target)) = split_at_top_level_comma(arguments) {
            let target = target.trim();
            if target.is_empty() {
                return Err(USAGE.into());
            }
            (action.trim(), SceneTarget::parse(target)?)
        } else {
            (arguments.trim(), SceneTarget::Active)
        };
        if matches!(target, SceneTarget::All) {
            return Err("label TARGET requires active, sele, an object or a group".into());
        }
        let (word, value) = action
            .split_once(char::is_whitespace)
            .map_or((action, ""), |(word, value)| (word, value.trim()));
        let action = match (word, value) {
            ("name", "" | "on") => LabelAction::Name(true),
            ("name", "off") => LabelAction::Name(false),
            ("clear", "") => LabelAction::Clear,
            ("style", _) => LabelAction::Style(parse_label_style_property(value)?),
            _ => LabelContent::parse(action)
                .map(LabelAction::Content)
                .ok_or_else(|| format!("{USAGE}. Use help label for supported fields."))?,
        };
        if matches!(target, SceneTarget::Selected)
            && matches!(action, LabelAction::Name(_) | LabelAction::Style(_))
        {
            return Err("label name and label style require an object or group target".into());
        }
        Ok(Self::Preset { action, target })
    }

    pub(crate) fn console_text(self) -> String {
        let (action, target) = match self {
            Self::Preset { action, target } => (action, target),
            Self::Expression(expression) => return expression.console_text(),
            Self::Move(edit) => return edit.console_text(),
        };
        let action = match action {
            LabelAction::Content(content) => content.name().to_owned(),
            LabelAction::Name(true) => "name".to_owned(),
            LabelAction::Name(false) => "name off".to_owned(),
            LabelAction::Clear => "clear".to_owned(),
            LabelAction::Style(property) => format!("style {}", property.console_text()),
        };
        let suffix = match target {
            SceneTarget::Active => String::new(),
            target => format!(", {}", target.console_text()),
        };
        format!("label {action}{suffix}")
    }

    pub(crate) fn execute(self, app: &mut AxmolApp) -> Result<(), String> {
        let (action, target) = match self {
            Self::Preset { action, target } => (action, target),
            Self::Expression(expression) => return expression.execute(app),
            Self::Move(edit) => return edit.execute(app),
        };
        if matches!(target, SceneTarget::Selected) {
            let selection = match action {
                LabelAction::Content(content) => Selection::LabelBy(content),
                LabelAction::Clear => Selection::Labels(false),
                _ => {
                    return Err(
                        "label name and label style require an object or group target".into(),
                    );
                }
            };
            return app.execute(Command::Select(selection));
        }
        if let SceneTarget::Name(name) = target
            && let Some(scopes) = app.named_selection_masks(name)
        {
            let content = match action {
                LabelAction::Content(content) => Some(content),
                LabelAction::Clear => None,
                _ => {
                    return Err(
                        "label name and label style require an object or group target".into(),
                    );
                }
            };
            let atoms = app.atoms_in_masks(|file, _| {
                scopes
                    .iter()
                    .find(|(id, _)| *id == file.node)
                    .map(|(_, mask)| mask.as_slice())
            });
            if atoms.is_empty() {
                return Err(format!("selection matches no atoms: {name}"));
            }
            app.set_atom_labels(atoms, content);
            return Ok(());
        }
        let node = app
            .scene_target_node(target)?
            .ok_or("label requires an object or group target")?;
        let edit = match action {
            LabelAction::Content(content) => SceneCommand::LabelBy(node, content),
            LabelAction::Name(show) => SceneCommand::Label(node, show),
            LabelAction::Clear => SceneCommand::LabelClear(node),
            LabelAction::Style(property) => SceneCommand::LabelStyle(node, property),
        };
        app.execute_scene(edit)
    }
}
