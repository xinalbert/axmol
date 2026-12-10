use egui::{
    Color32, FontId, TextStyle, Ui,
    text::{LayoutJob, TextFormat},
};

use super::completion::{COMMANDS, SELECTION};
use crate::{appearance::Lighting, elements, scene::Representation, settings::Setting};

pub(crate) fn log(ui: &Ui, line: &str) -> egui::WidgetText {
    if line.starts_with("> ") {
        return code(ui, line).into();
    }
    if matches!(line, "Examples" | "Examples:") {
        return egui::RichText::new(line).strong().into();
    }
    let lower = line.trim_start().to_ascii_lowercase();
    let color = if lower.starts_with("error")
        || lower.starts_with("unknown ")
        || lower.starts_with("fail ")
        || lower.contains(" failed:")
    {
        ui.visuals().error_fg_color
    } else if (lower.starts_with("usage:") && !line.trim_start().starts_with("Usage: "))
        || lower.contains(" was ignored")
    {
        ui.visuals().warn_fg_color
    } else if let Some(start) = help_syntax_start(line) {
        return help_layout(ui, line, start).into();
    } else {
        ui.visuals().text_color()
    };
    egui::RichText::new(line).color(color).into()
}

fn help_syntax_start(line: &str) -> Option<usize> {
    for marker in ["Example: ", "Examples: "] {
        if let Some(index) = line.find(marker) {
            return Some(index + marker.len());
        }
    }
    let trimmed = line.trim_start();
    if let Some(syntax) = trimmed.strip_prefix("Usage: ") {
        return Some(line.len() - syntax.len());
    }
    let word = &trimmed[..trimmed.find(separator).unwrap_or(trimmed.len())];
    (COMMANDS.contains(&word) || Setting::find(word).is_some() || word.starts_with("--"))
        .then_some(line.len() - trimmed.len())
}

fn help_layout(ui: &Ui, line: &str, start: usize) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(&line[..start], 0.0, body_format(ui));
    append_code(ui, &mut job, &line[start..], true);
    job
}

fn body_format(ui: &Ui) -> TextFormat {
    TextFormat::simple(
        TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    )
}

pub(super) fn code(ui: &Ui, line: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    append_code(ui, &mut job, line, false);
    job
}

fn append_code(ui: &Ui, job: &mut LayoutJob, line: &str, stop_at_description: bool) {
    let dark = ui.visuals().dark_mode;
    let keyword = if dark {
        Color32::from_rgb(136, 192, 250)
    } else {
        Color32::from_rgb(15, 80, 151)
    };
    let literal = if dark {
        Color32::from_rgb(165, 211, 148)
    } else {
        Color32::from_rgb(47, 106, 36)
    };
    let number = if dark {
        Color32::from_rgb(244, 192, 129)
    } else {
        Color32::from_rgb(144, 75, 21)
    };
    let regular = ui.visuals().text_color();
    let font = FontId::monospace(12.0);
    let mut rest = line;
    while !rest.is_empty() {
        if stop_at_description && rest.starts_with("  ") {
            job.append(rest, 0.0, body_format(ui));
            break;
        }
        let (token, color) = if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').map_or(rest.len(), |end| end + 2);
            (&rest[..end], literal)
        } else if let Some(ch) = rest.chars().next().filter(|&ch| separator(ch)) {
            (&rest[..ch.len_utf8()], regular)
        } else {
            let token = &rest[..rest.find(separator).unwrap_or(rest.len())];
            let lower = token.to_ascii_lowercase();
            let word = lower.as_str();
            let color = if COMMANDS.contains(&word)
                || SELECTION.contains(&word)
                || Setting::find(word).is_some()
                || matches!(
                    word,
                    "atom" | "mode" | "residue" | "highlight" | "label" | "by" | "active"
                )
                || Lighting::ALL
                    .into_iter()
                    .any(|preset| preset.name() == word)
                || Representation::ALL
                    .into_iter()
                    .any(|kind| kind.name() == word)
            {
                keyword
            } else if word.parse::<f64>().is_ok() || word.starts_with('#') {
                number
            } else if word.starts_with("--")
                || elements::NAMED_COLORS.iter().any(|&(name, _)| name == word)
            {
                literal
            } else {
                regular
            };
            (token, color)
        };
        job.append(token, 0.0, TextFormat::simple(font.clone(), color));
        rest = &rest[token.len()..];
    }
}

fn separator(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '(' | ')' | '[' | ']' | ',' | '|' | '"' | '<' | '>' | '='
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxmolApp;

    #[test]
    fn desktop_help_highlights_usage_and_examples_in_both_themes() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        let context = egui::Context::default();
        for (command, prefix, tokens, plain) in [
            (
                "help show",
                "show surface, #2",
                &["show", "surface", "#2"][..],
                None,
            ),
            (
                "help turn",
                "Angles are in degrees.",
                &["turn", "45"][..],
                Some("Angles"),
            ),
            (
                "help pan",
                "pan X Y   ",
                &["pan"][..],
                Some("set the viewport"),
            ),
            (
                "save --help",
                "Example: save",
                &["save", "\"publication figure.png\"", "--width", "2400"][..],
                Some("Example:"),
            ),
            (
                "ax help measure distance",
                "Usage: ax",
                &["ax", "measure"][..],
                Some("Usage:"),
            ),
        ] {
            app.log.clear();
            app.run_command(command);
            let line = app
                .log
                .iter()
                .find(|line| line.starts_with(prefix))
                .unwrap();
            for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
                context.set_visuals(visuals);
                context
                    .run_ui(egui::RawInput::default(), |ui| {
                        let egui::WidgetText::LayoutJob(job) = log(ui, line) else {
                            panic!("expected highlighted help for {line:?}");
                        };
                        assert_eq!(job.text, *line);
                        let format_at = |text| {
                            let offset = line.find(text).unwrap().into();
                            &job.sections
                                .iter()
                                .find(|section| section.byte_range.contains(&offset))
                                .unwrap()
                                .format
                        };
                        for &token in tokens {
                            let expected = code(ui, token).sections[0].format.color;
                            assert_eq!(format_at(token).color, expected, "{token} in {line}");
                            assert_ne!(format_at(token).color, ui.visuals().text_color());
                        }
                        if let Some(plain) = plain {
                            assert_eq!(*format_at(plain), body_format(ui));
                        }
                    })
                    .drop_without_applying_deltas();
            }
        }
    }
}
