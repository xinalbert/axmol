use egui::{
    Color32, FontId, Ui,
    text::{LayoutJob, TextFormat},
};

use super::completion::{COMMANDS, SELECTION, SETTINGS};
use crate::{
    appearance::{Light, Lighting},
    elements,
    scene::Representation,
};

pub(crate) fn log(ui: &Ui, line: &str) -> egui::WidgetText {
    if line.starts_with("> ") {
        return code(ui, line).into();
    }
    if let Some((command, _)) = line.split_once("  ")
        && is_help_command(command)
    {
        let mut job = code(ui, command);
        job.append(
            &line[command.len()..],
            0.0,
            TextFormat::simple(FontId::monospace(12.0), ui.visuals().text_color()),
        );
        return job.into();
    }
    let lower = line.trim_start().to_ascii_lowercase();
    let color = if lower.starts_with("error")
        || lower.starts_with("unknown ")
        || lower.starts_with("fail ")
        || lower.contains(" failed:")
    {
        ui.visuals().error_fg_color
    } else if lower.starts_with("usage:") || lower.contains(" was ignored") {
        ui.visuals().warn_fg_color
    } else {
        ui.visuals().text_color()
    };
    egui::RichText::new(line).color(color).into()
}

fn is_help_command(line: &str) -> bool {
    let word = line
        .split(|ch: char| ch.is_whitespace() || ch == '|')
        .next()
        .unwrap_or("");
    COMMANDS.contains(&word)
}

pub(super) fn code(ui: &Ui, line: &str) -> LayoutJob {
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
    let mut job = LayoutJob::default();
    let font = FontId::monospace(12.0);
    let mut rest = line;
    while !rest.is_empty() {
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
                || SETTINGS.contains(&word)
                || matches!(
                    word,
                    "atom" | "mode" | "residue" | "highlight" | "label" | "by" | "active"
                )
                || Lighting::ALL
                    .into_iter()
                    .any(|preset| preset.name() == word)
                || Light::ALL.into_iter().any(|field| field.name() == word)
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
    job
}

fn separator(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '(' | ')' | '[' | ']' | ',' | '|' | '"' | '<' | '>' | '='
        )
}
