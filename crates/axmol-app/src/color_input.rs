//! Shared color drafts, picker, HEX/RGB inputs and named color cards.

use crate::color_history::ColorUse;

/// All solid-color commands use the library parser and the same linear RGB value.
pub(super) fn parse(text: &str) -> Result<[f32; 3], String> {
    match axmol_app::commands::Color::parse(text).map_err(|error| error.to_string())? {
        axmol_app::commands::Color::Solid(rgb) => Ok(rgb),
        _ => Err("expected a solid color, HEX, rgb(R,G,B), or linear R G B".into()),
    }
}

pub(super) fn to_color32(rgb: [f32; 3]) -> egui::Color32 {
    egui::Color32::from(egui::Rgba::from_rgb(rgb[0], rgb[1], rgb[2]))
}

pub(super) fn to_srgb(rgb: [f32; 3]) -> [u8; 3] {
    let [r, g, b, _] = to_color32(rgb).to_array();
    [r, g, b]
}

pub(super) fn srgb_linear(rgb: [u8; 3]) -> [f32; 3] {
    match axmol_app::commands::Color::from_srgb(rgb) {
        axmol_app::commands::Color::Solid(linear) => linear,
        _ => unreachable!("an sRGB triple produces a solid color"),
    }
}

// Background values in existing sessions are gamma-encoded; atom/label colors are linear.
pub(super) fn background_to_linear(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(egui::ecolor::linear_from_gamma)
}

pub(super) fn linear_to_background(rgb: [f32; 3]) -> [f32; 3] {
    to_srgb(rgb).map(|channel| f32::from(channel) / 255.0)
}

/// A reusable editor with a local draft and one explicit Apply/Cancel transaction.
pub(super) fn color_button(
    ui: &mut egui::Ui,
    title: &str,
    current: [f32; 3],
    history: &[ColorUse],
) -> Option<[f32; 3]> {
    let id = ui.make_persistent_id(("color_editor", title));
    let clicked = ui
        .horizontal(|ui| {
            let swatch = egui::RichText::new("●").color(to_color32(current));
            ui.button((swatch, title)).clicked()
        })
        .inner;
    if clicked {
        let mut draft = ColorInput::new(current);
        if !history.is_empty() {
            draft.card = HISTORY_CARD;
        }
        ui.ctx().data_mut(|data| data.insert_temp(id, draft));
    }
    let mut draft = ui.ctx().data_mut(|data| data.get_temp::<ColorInput>(id))?;
    let mut open = true;
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(title)
        .id(id)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(370.0)
        .show(ui.ctx(), |ui| {
            apply = draft.controls(ui, history);
            cancel = ui.button("Cancel").clicked();
        });
    let value = (open && !cancel && apply).then_some(draft.linear);
    ui.ctx().data_mut(|data| {
        if open && !cancel && !apply {
            data.insert_temp(id, draft);
        } else {
            data.remove::<ColorInput>(id);
        }
    });
    value
}

#[derive(Clone)]
pub(super) struct ColorInput {
    pub(super) linear: [f32; 3],
    pub(super) rgb: [u8; 3],
    pub(super) hex: String,
    pub(super) error: Option<String>,
    pub(super) card: usize,
    pub(super) filter: String,
}

impl ColorInput {
    pub(super) fn new(linear: [f32; 3]) -> Self {
        let mut edit = Self {
            linear,
            rgb: [0; 3],
            hex: String::new(),
            error: None,
            card: 0,
            filter: String::new(),
        };
        edit.set_linear(linear);
        edit
    }

    pub(super) fn set_linear(&mut self, linear: [f32; 3]) {
        self.linear = linear;
        let [r, g, b] = to_srgb(linear);
        self.rgb = [r, g, b];
        self.hex = format!("#{r:02X}{g:02X}{b:02X}");
        self.error = None;
    }

    pub(super) fn set_rgb(&mut self, rgb: [u8; 3]) {
        self.set_linear(srgb_linear(rgb));
    }

    pub(super) fn read_hex(&mut self) {
        let text = self.hex.trim();
        let text = if text.starts_with('#') || text.starts_with("0x") || text.starts_with("0X") {
            text.to_owned()
        } else {
            format!("#{text}")
        };
        match axmol_app::commands::Color::parse(&text) {
            Ok(axmol_app::commands::Color::Solid(linear)) => {
                // Preserve the text/caret while typing, including short #RGB.
                self.linear = linear;
                self.rgb = to_srgb(linear);
                self.error = None;
            }
            Ok(_) => self.error = Some("Enter a hexadecimal color".into()),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, history: &[ColorUse]) -> bool {
        // This is a local draft: no document edits are made by picker drags.
        ui.horizontal(|ui| {
            ui.label("Pick color");
            let mut rgb = self.rgb;
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                self.set_rgb(rgb);
            }
            ui.weak("Click the swatch");
        });
        ui.horizontal(|ui| {
            ui.label("HEX");
            if ui
                .add(egui::TextEdit::singleline(&mut self.hex).desired_width(130.0))
                .changed()
            {
                self.read_hex();
            }
        });
        ui.horizontal(|ui| {
            ui.label("RGB (0–255)");
            let mut changed = false;
            for (channel, label) in self.rgb.iter_mut().zip(["R ", "G ", "B "]) {
                changed |= ui
                    .add(
                        egui::DragValue::new(channel)
                            .range(0..=255)
                            .speed(1.0)
                            .prefix(label),
                    )
                    .changed();
            }
            if changed {
                self.set_rgb(self.rgb);
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        self.cards(ui, history);
        ui.separator();
        ui.add_enabled(self.error.is_none(), egui::Button::new("Apply color"))
            .clicked()
    }

    fn cards(&mut self, ui: &mut egui::Ui, history: &[ColorUse]) {
        ui.separator();
        let previous_card = self.card;
        ui.horizontal(|ui| {
            ui.label("Color cards");
            egui::ComboBox::from_id_salt("color_cards")
                .selected_text(CARDS.get(self.card).map_or("History", |card| card.0))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.card, HISTORY_CARD, "History");
                    for (index, (name, _)) in CARDS.iter().enumerate() {
                        ui.selectable_value(&mut self.card, index, *name);
                    }
                });
        });
        if self.card != previous_card {
            self.filter.clear();
        }
        let is_history = self.card == HISTORY_CARD;
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text(if is_history {
                    "Filter HEX colors"
                } else {
                    "Filter color names"
                })
                .desired_width(f32::INFINITY),
        );
        let filter = self.filter.to_ascii_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("swatches")
            .max_height(140.0)
            .show(ui, |ui| {
                egui::Grid::new("color_card_grid")
                    .num_columns(3)
                    .show(ui, |ui| {
                        if is_history {
                            self.history_swatches(ui, history, &filter);
                            return;
                        }
                        let mut index = 0;
                        for &(name, rgb) in crate::elements::NAMED_COLORS {
                            let names = CARDS[self.card].1;
                            if (!names.is_empty() && !names.contains(&name))
                                || !name.contains(&filter)
                            {
                                continue;
                            }
                            if ui
                                .button((egui::RichText::new("●").color(to_color32(rgb)), name))
                                .clicked()
                            {
                                self.set_linear(rgb);
                            }
                            index += 1;
                            if index % 3 == 0 {
                                ui.end_row();
                            }
                        }
                        if index == 0 {
                            ui.weak("No matching colors");
                        }
                    });
            });
    }

    fn history_swatches(&mut self, ui: &mut egui::Ui, history: &[ColorUse], filter: &str) {
        if history.is_empty() {
            ui.weak("Applied colors appear here");
            return;
        }
        let mut matches = 0;
        for &ColorUse {
            rgb: [r, g, b],
            count,
        } in history
        {
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            if !hex.to_ascii_lowercase().contains(filter) {
                continue;
            }
            let swatch = egui::RichText::new("●").color(egui::Color32::from_rgb(r, g, b));
            if ui.button((swatch, format!("{hex} · {count}"))).clicked() {
                self.set_rgb([r, g, b]);
            }
            matches += 1;
            if matches % 3 == 0 {
                ui.end_row();
            }
        }
        if matches == 0 {
            ui.weak("No matching colors");
        }
    }
}

pub(super) const ELEMENT_CARD: usize = 3;
pub(super) const HISTORY_CARD: usize = CARDS.len();

pub(super) const CARDS: &[(&str, &[&str])] = &[
    (
        "Classic",
        &[
            "red", "orange", "yellow", "green", "cyan", "blue", "magenta", "purple", "pink",
            "white", "grey", "black",
        ],
    ),
    (
        "Pastel",
        &[
            "salmon",
            "lime",
            "slate",
            "wheat",
            "palegreen",
            "lightblue",
            "lightorange",
            "palecyan",
            "lightpink",
            "bluewhite",
            "lightteal",
            "pink",
        ],
    ),
    (
        "Dark",
        &[
            "ruby",
            "forest",
            "deepblue",
            "deepolive",
            "deeppurple",
            "firebrick",
            "chocolate",
            "brown",
            "raspberry",
            "violetpurple",
            "olive",
            "black",
        ],
    ),
    (
        "Elements (CPK)",
        &[
            "hydrogen",
            "carbon",
            "nitrogen",
            "oxygen",
            "fluorine",
            "phosphorus",
            "sulfur",
            "chlorine",
            "bromine",
            "iodine",
            "magnesium",
            "calcium",
            "iron",
            "zinc",
        ],
    ),
    ("All named colors", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxmolApp;

    fn label_bounds(shapes: &[egui::epaint::ClippedShape], name: &str) -> Option<egui::Rect> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
    }

    #[test]
    fn every_color_command_shares_srgb_conversion_and_rejects_invalid_input() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            "1\nProbe\nC 0 0 0\n",
            axmol_io::ImportFormat::Xyz,
            "Probe, one",
        );
        let expected = parse("#3399CC").unwrap();
        for value in [
            "#39C",
            "#3399CC",
            "0x3399cc",
            "rgb(51,153,204)",
            "rgb 51 153 204",
        ] {
            for command in [
                format!("color {value}, #1"),
                format!("set surface_color, {value}, \"Probe, one\""),
                format!("set label_color, {value}, #1"),
                format!("label style color {value}, #1"),
                format!("label style background {value}, #1"),
                format!("label style line-color {value}, #1"),
            ] {
                app.run_command(&command);
            }
            let style = app.object_tree.node(1).unwrap().label_style;
            for rgb in [
                app.mol.as_ref().unwrap().color[0],
                app.style.surface_color.unwrap(),
                style.color,
                style.background.unwrap(),
                style.leader_color,
            ] {
                assert_eq!(rgb.map(f32::to_bits), expected.map(f32::to_bits), "{value}");
            }
            for prefix in ["background", "set bg_rgb,"] {
                app.run_command(&format!("{prefix} {value}"));
                assert_eq!(
                    crate::raster::to_u8(app.style.background),
                    [51, 153, 204],
                    "{value}"
                );
            }
        }
        for value in [
            "#12XZ56",
            "rgb(256,0,0)",
            "rgb(51,,204)",
            "[NaN,0,0]",
            "-1 0 0",
            "0 0 0 0",
        ] {
            for prefix in [
                "color",
                "set surface_color,",
                "set label_color,",
                "label style color",
                "label style background",
                "label style line-color",
                "background",
                "set bg_rgb,",
            ] {
                let snapshot = |app: &AxmolApp| {
                    let style = app.object_tree.node(1).unwrap().label_style;
                    [
                        app.mol.as_ref().unwrap().color[0],
                        app.style.surface_color.unwrap(),
                        style.color,
                        style.background.unwrap(),
                        style.leader_color,
                        app.style.background,
                    ]
                    .into_iter()
                    .flatten()
                    .map(f32::to_bits)
                    .collect::<Vec<_>>()
                };
                let before = snapshot(&app);
                app.run_command(&format!("{prefix} {value}"));
                assert_eq!(snapshot(&app), before, "{prefix} {value}");
            }
        }
        // Legacy numeric background commands remain raw gamma-encoded values.
        app.run_command("background 0.1 0.2 0.3");
        assert_eq!(
            app.style.background.map(f32::to_bits),
            [0.1_f32, 0.2, 0.3].map(f32::to_bits)
        );
    }

    #[test]
    fn shared_editor_accepts_hex_and_applies_once_for_every_color_field() {
        for title in [
            "Background",
            "Surface color",
            "Text color",
            "Background color",
            "Line color",
        ] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
            let initial = [1.0; 3];
            let mut committed = None;
            let mut draw = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1000.0, 720.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(rgb) = color_button(ui, title, initial, &[]) {
                            committed = Some(rgb);
                        }
                    },
                );
                output.textures_delta.clear();
                output.shapes
            };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let mut click = |pos| {
                draw(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
                draw(vec![button(pos, false)])
            };
            // The first frame establishes the button's geometry.
            let shapes = click(egui::pos2(900.0, 680.0));
            let pos = label_bounds(&shapes, title).unwrap().center();
            click(pos);
            let shapes = draw(Vec::new());
            let hex = label_bounds(&shapes, "HEX").unwrap();
            let pos = egui::pos2(hex.right() + 60.0, hex.center().y);
            draw(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            draw(vec![button(pos, false)]);
            draw(vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Paste("#3399CC".into()),
            ]);
            let shapes = draw(Vec::new());
            let pos = label_bounds(&shapes, "Apply color").unwrap().center();
            draw(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            draw(vec![button(pos, false)]);
            let shapes = draw(Vec::new());
            assert!(label_bounds(&shapes, "Apply color").is_none(), "{title}");
            assert_eq!(
                committed.unwrap().map(f32::to_bits),
                parse("#3399CC").unwrap().map(f32::to_bits),
                "{title}"
            );
        }
    }
}
