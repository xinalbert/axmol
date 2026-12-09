//! Draft color input; applying a draft uses the same scene command as the console.

use super::{
    AxmolApp, Command, Palette, Representation, SceneCommand, SceneTarget, StickColor, color_menu,
    representation_label, solid_color_presets,
};
use crate::settings::SettingCommand;

const CARBON_PRESETS: &[(&str, [u8; 3])] = &[
    ("Gray carbon", [144, 144, 144]),
    ("Cyan carbon", [60, 190, 200]),
    ("Gold carbon", [232, 181, 64]),
    ("Purple carbon", [161, 121, 211]),
];

pub(super) struct ColorEdit {
    target: String,
    kind: Paint,
    input: crate::color_input::ColorInput,
}

#[derive(Clone, Copy)]
enum Paint {
    All,
    Sticks,
    StickCarbon,
    Surface,
    Representation(Representation),
}

impl ColorEdit {
    fn new(target: SceneTarget<'_>, linear: [f32; 3]) -> Self {
        Self {
            target: target.console_text(),
            kind: Paint::All,
            input: crate::color_input::ColorInput::new(linear),
        }
    }
}

impl AxmolApp {
    fn open_color_cards(&mut self, target: SceneTarget<'_>, kind: Paint, rgb: [f32; 3]) {
        let mut draft = ColorEdit::new(target, rgb);
        draft.kind = kind;
        if !self.color_history.entries().is_empty() {
            draft.input.card = crate::color_input::HISTORY_CARD;
        } else if matches!(kind, Paint::Sticks | Paint::StickCarbon) {
            draft.input.card = crate::color_input::ELEMENT_CARD;
        }
        self.object_panel.color_edit = Some(draft);
    }

    pub(super) fn atom_color_menu(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>) {
        if color_menu(ui, |palette| {
            self.submit(Command::Scene(SceneCommand::Color(target, palette)));
        }) {
            let rgb = self
                .scene_target_node(target)
                .ok()
                .flatten()
                .and_then(|id| self.object_tree.node(id).ok())
                .and_then(|node| node.palette)
                .and_then(|palette| {
                    if let Palette::Solid(rgb) = palette {
                        Some(rgb)
                    } else {
                        None
                    }
                })
                .unwrap_or([1.0; 3]);
            self.open_color_cards(target, Paint::All, rgb);
        }
        ui.menu_button("Sticks", |ui| self.stick_color_menu(ui, target));
        self.property_color_menu(ui, target);
    }

    pub(super) fn representation_color_menu(
        &mut self,
        ui: &mut egui::Ui,
        target: SceneTarget<'_>,
        kind: Representation,
        color: Option<[f32; 3]>,
    ) {
        if matches!(kind, Representation::Ribbon | Representation::Putty) {
            ui.add_enabled(false, egui::Button::new("Inherits object colors"));
            return;
        }
        if ui.button("Custom color / cards…").clicked() {
            self.open_color_cards(
                target,
                Paint::Representation(kind),
                color.unwrap_or([1.0; 3]),
            );
            ui.close();
        }
        let reset_color = if kind == Representation::Sticks {
            "Clear uniform color"
        } else {
            "Use inherited color"
        };
        if ui.button(reset_color).clicked() {
            self.submit_representation_color(target, kind, None);
            ui.close();
        }
        solid_color_presets(ui, |rgb| {
            self.submit_representation_color(target, kind, Some(rgb));
        });
        if kind == Representation::Sticks {
            ui.menu_button("Stick palettes", |ui| self.stick_color_menu(ui, target));
        }
        if kind == Representation::Surface && ui.button("Color by property…").clicked() {
            self.open_surface_property_color(target);
            ui.close();
        }
    }

    fn submit_representation_color(
        &mut self,
        target: SceneTarget<'_>,
        kind: Representation,
        color: Option<[f32; 3]>,
    ) {
        if let Some(command) = SettingCommand::representation_color(target, kind, color) {
            self.submit(Command::Setting(command));
        }
    }

    fn stick_color_menu(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>) {
        for (label, preset) in [
            ("Use inherited color", StickColor::Inherit),
            ("By element (CPK)", StickColor::Element(None)),
            ("By chain", StickColor::Chain),
        ] {
            if ui.button(label).clicked() {
                self.submit(Command::Scene(SceneCommand::StickColor(target, preset)));
                ui.close();
            }
        }
        ui.menu_button("Carbon color (CPK)", |ui| {
            for &(label, rgb) in CARBON_PRESETS {
                let color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let swatch = egui::RichText::new("●").color(color);
                if ui.button((swatch, label)).clicked() {
                    let preset = StickColor::Element(Some(crate::color_input::srgb_linear(rgb)));
                    self.submit(Command::Scene(SceneCommand::StickColor(target, preset)));
                    ui.close();
                }
            }
            if ui.button("Custom carbon color / cards…").clicked() {
                self.open_color_cards(target, Paint::StickCarbon, crate::elements::cpk_color("C"));
                ui.close();
            }
        });
        if ui.button("Custom stick color / cards…").clicked() {
            self.open_color_cards(target, Paint::Sticks, [1.0; 3]);
            ui.close();
        }
    }

    pub(super) fn open_surface_color(&mut self, target: SceneTarget<'_>) {
        let rgb = self.style.surface_color.unwrap_or([1.0; 3]);
        self.open_color_cards(target, Paint::Surface, rgb);
    }

    pub(super) fn draw_atom_color(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.object_panel.color_edit.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = match edit.kind {
            Paint::Sticks => "Sticks color".into(),
            Paint::StickCarbon => "Carbon color (Sticks)".into(),
            Paint::Surface => "Surface color".into(),
            Paint::All => "Custom color".into(),
            Paint::Representation(kind) => format!("{} color", representation_label(kind)),
        };
        egui::Window::new(title)
            .id(egui::Id::new("atom_color"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(370.0)
            .show(ctx, |ui| {
                ui.label(format!("Target: {}", edit.target));
                apply = edit.input.controls(ui, self.color_history.entries());
                cancel = ui.button("Cancel").clicked();
            });
        if open && !cancel {
            if apply {
                match SceneTarget::parse(&edit.target) {
                    Ok(target) => {
                        let rgb = edit.input.linear;
                        let command = match edit.kind {
                            Paint::Representation(kind) => {
                                self.submit_representation_color(target, kind, Some(rgb));
                                return;
                            }
                            Paint::Sticks => Command::Scene(SceneCommand::StickColor(
                                target,
                                StickColor::Solid(rgb),
                            )),
                            Paint::StickCarbon => Command::Scene(SceneCommand::StickColor(
                                target,
                                StickColor::Element(Some(rgb)),
                            )),
                            Paint::Surface => Command::Setting(
                                crate::settings::SettingCommand::surface_color(target, rgb),
                            ),
                            Paint::All => {
                                Command::Scene(SceneCommand::Color(target, Palette::Solid(rgb)))
                            }
                        };
                        self.submit(command);
                    }
                    Err(error) => self.say(error),
                }
            } else {
                self.object_panel.color_edit = Some(edit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object_panel::tests::{
        ATOM_CATEGORIES, click_tree, draw_tree, label_bounds, label_bounds_last, row_action_center,
    };
    use axmol_io::{ImportFormat, import_text};

    fn scene() -> AxmolApp {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(ATOM_CATEGORIES, ImportFormat::Pdb, "first.pdb");
        app.append_result(
            import_text(ImportFormat::Pdb, ATOM_CATEGORIES).unwrap(),
            "second.pdb".into(),
        )
        .unwrap();
        for text in [
            "scene group Both",
            "scene move 1 3",
            "scene move 2 3",
            "select pocket, resn LIG",
            "select (name O)",
        ] {
            app.run_command(text);
        }
        app
    }

    fn colors(app: &AxmolApp) -> Vec<(u32, Vec<[u32; 3]>)> {
        app.displayed_objects()
            .map(|(file, view)| {
                (
                    file.node,
                    view.molecule
                        .color
                        .iter()
                        .map(|rgb| rgb.map(f32::to_bits))
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn all_color_menus_open_a_draft_and_apply_only_the_target_with_echo_and_undo() {
        for (row, target) in [
            ("first.pdb", "#1"),
            ("second.pdb", "#2"),
            ("Both", "#3"),
            ("pocket", "\"pocket\""),
            ("(sele)", "sele"),
            ("all", "all"),
        ] {
            let mut app = scene();
            let selected = app.selected_atoms();
            let selected_masks: std::collections::HashMap<_, _> = app
                .displayed_objects()
                .map(|(file, view)| (file.node, view.molecule.selected.clone()))
                .collect();
            let before = colors(&app);
            let context = egui::Context::default();
            context.all_styles_mut(|style| style.animation_time = 0.0);
            draw_tree(&context, &mut app, Vec::new());
            let shapes = draw_tree(&context, &mut app, Vec::new());
            let row_name = if row == "(sele)" {
                format!("(sele) {}", app.selection_count())
            } else {
                row.to_owned()
            };
            let shapes = click_tree(
                &context,
                &mut app,
                row_action_center(&shapes, &row_name, "C"),
            );
            let button = label_bounds(&shapes, "Custom color / cards…")
                .unwrap()
                .center();
            click_tree(&context, &mut app, button);
            let draft = app.object_panel.color_edit.as_mut().unwrap();
            assert_eq!(draft.target, target);
            draft.input.hex = "#39C".into();
            draft.input.read_hex();
            let expected = draft.input.linear.map(f32::to_bits);
            let command = format!(
                "color {}, {target}",
                crate::command::rgb_text(draft.input.linear)
            );
            assert_eq!(before, colors(&app));
            let shapes = draw_tree(&context, &mut app, Vec::new());
            click_tree(
                &context,
                &mut app,
                label_bounds(&shapes, "Apply color").unwrap().center(),
            );
            assert!(app.object_panel.color_edit.is_none());
            assert_eq!(app.log.last().unwrap(), &format!("> {command}"));
            assert_eq!(app.selected_atoms(), selected);
            let after = colors(&app);
            for (id, rgb) in &after {
                for (slot, color) in rgb.iter().enumerate() {
                    let changed = match row {
                        "first.pdb" => *id == 1,
                        "second.pdb" => *id == 2,
                        "pocket" => slot < 2,
                        "(sele)" => selected_masks[id][slot],
                        _ => true,
                    };
                    let original = before.iter().find(|(node, _)| node == id).unwrap().1[slot];
                    assert_eq!(
                        *color,
                        if changed { expected } else { original },
                        "{row}: #{id} slot {slot}"
                    );
                }
            }
            app.run_command("undo");
            assert_eq!(colors(&app), before, "{row}");
            app.run_command("redo");
            assert_eq!(colors(&app), after, "{row}");
            let mut replay = scene();
            replay.run_command(&command);
            assert_eq!(colors(&replay), after, "{row}");
        }
    }

    #[test]
    fn stick_color_menu_targets_saved_atoms_and_preserves_their_base_colors() {
        let mut app = scene();
        let before = colors(&app);
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            row_action_center(&shapes, "pocket", "C"),
        );
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds_last(&shapes, "Sticks").unwrap().center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "By element (CPK)").unwrap().center(),
        );
        let node = app.displayed_objects().next().unwrap().1;
        assert_eq!(
            node.molecule.stick_colors[&0].map(f32::to_bits),
            crate::elements::cpk_color("C").map(f32::to_bits)
        );
        assert_eq!(node.molecule.stick_colors.len(), 2);
        assert_eq!(colors(&app), before);
        assert_eq!(
            app.log.last().unwrap(),
            "> color_sticks by element, \"pocket\""
        );
        app.run_command("undo");
        assert!(
            app.displayed_objects()
                .all(|(_, view)| view.molecule.stick_colors.is_empty())
        );
    }

    #[test]
    fn stick_carbon_preset_is_scoped_undoable_and_replays_the_menu_command() {
        let mut app = scene();
        let before = colors(&app);
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            row_action_center(&shapes, "pocket", "C"),
        );
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds_last(&shapes, "Sticks").unwrap().center(),
        );
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Carbon color (CPK)")
                .unwrap()
                .center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Cyan carbon").unwrap().center(),
        );

        let verify = |app: &AxmolApp| {
            for (_, view) in app.displayed_objects() {
                let sticks = &view.molecule.stick_colors;
                assert_eq!(sticks.len(), 2);
                assert_eq!(crate::color_input::to_srgb(sticks[&0]), CARBON_PRESETS[1].1);
                assert_eq!(
                    sticks[&1].map(f32::to_bits),
                    crate::elements::cpk_color("H").map(f32::to_bits)
                );
            }
            assert_eq!(colors(app), before);
        };
        verify(&app);
        let echo = app.log.last().unwrap().clone();
        assert!(echo.starts_with("> color_sticks by element "));
        app.run_command("undo");
        assert!(
            app.displayed_objects()
                .all(|(_, view)| view.molecule.stick_colors.is_empty())
        );
        app.run_command(&echo);
        verify(&app);
    }

    #[test]
    fn color_cards_share_applied_colors_and_drafts_do_not_count() {
        let mut app = scene();
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        for command in [
            "color #3399CC, all",
            "label style color rgb(51,153,204), #1",
            "color_sticks #E08050, pocket",
            "color #DDFEFF, #99",
            "color #GG0000, all",
            "undo",
            "redo",
        ] {
            app.run_command(command);
        }
        assert_eq!(
            app.color_history.entries(),
            [
                crate::color_history::ColorUse {
                    rgb: [51, 153, 204],
                    count: 2
                },
                crate::color_history::ColorUse {
                    rgb: [224, 128, 80],
                    count: 1
                },
            ]
        );
        let before = colors(&app);
        app.open_surface_color(SceneTarget::All);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let top = label_bounds(&shapes, "#3399CC · 2").unwrap();
        let other = label_bounds(&shapes, "#E08050 · 1").unwrap();
        assert!(top.left() < other.left());
        let shapes = click_tree(&context, &mut app, other.center());
        assert_eq!(
            app.object_panel.color_edit.as_ref().unwrap().input.rgb,
            [224, 128, 80]
        );
        assert_eq!(app.color_history.entries()[1].count, 1);
        assert_eq!(colors(&app), before);
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Cancel").unwrap().center(),
        );
        assert_eq!(app.color_history.entries()[1].count, 1);

        app.open_surface_color(SceneTarget::All);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let shapes = click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "#E08050 · 1").unwrap().center(),
        );
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Apply color").unwrap().center(),
        );
        assert_eq!(app.color_history.entries()[0].rgb, [224, 128, 80]);
        assert_eq!(app.color_history.entries()[0].count, 2);
        assert_eq!(
            crate::color_input::to_srgb(app.style.surface_color.unwrap()),
            [224, 128, 80]
        );
    }

    #[test]
    fn invalid_hex_and_cancel_preserve_colors_and_picker_channels_round_trip() {
        let mut app = scene();
        let before = colors(&app);
        let mut edit = ColorEdit::new(SceneTarget::All, [0.5; 3]);
        for channel in 0..=255 {
            edit.input.set_rgb([channel; 3]);
            assert_eq!(edit.input.rgb, [channel; 3]);
        }
        edit.input.hex = "GG12".into();
        edit.input.read_hex();
        assert!(edit.input.error.is_some());
        app.object_panel.color_edit = Some(edit);
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Apply color").unwrap().center(),
        );
        assert!(app.object_panel.color_edit.is_some());
        assert_eq!(colors(&app), before);
        let shapes = draw_tree(&context, &mut app, Vec::new());
        click_tree(
            &context,
            &mut app,
            label_bounds(&shapes, "Cancel").unwrap().center(),
        );
        assert!(app.object_panel.color_edit.is_none());
        assert_eq!(colors(&app), before);
        for text in [
            "color #GG0000, all",
            "color rgb(256,0,0), pocket",
            "color rgb(1,2), #1",
        ] {
            app.run_command(text);
            assert_eq!(colors(&app), before);
        }
    }

    #[test]
    fn hex_keyboard_input_picker_popup_and_color_cards_keep_the_draft_in_sync() {
        let mut app = scene();
        let before = colors(&app);
        app.object_panel.color_edit = Some(ColorEdit::new(SceneTarget::All, [1.0; 3]));
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let hex = label_bounds(&shapes, "HEX").unwrap();
        click_tree(
            &context,
            &mut app,
            egui::pos2(hex.right() + 60.0, hex.center().y),
        );
        draw_tree(
            &context,
            &mut app,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Paste("#3399cc".into()),
            ],
        );
        assert_eq!(
            app.object_panel.color_edit.as_ref().unwrap().input.rgb,
            [51, 153, 204]
        );
        assert_eq!(colors(&app), before);
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let picker = label_bounds(&shapes, "Pick color").unwrap();
        click_tree(
            &context,
            &mut app,
            egui::pos2(picker.right() + 20.0, picker.center().y),
        );
        assert!(egui::Popup::is_any_open(&context));
        egui::Popup::close_all(&context);
        for (card, (_, names)) in crate::color_input::CARDS.iter().enumerate() {
            for &name in *names {
                assert!(crate::named_color(name).is_some(), "{name}");
            }
            let edit = app.object_panel.color_edit.as_mut().unwrap();
            edit.input.card = card;
            edit.input.filter = if names.is_empty() {
                "for".into()
            } else {
                String::new()
            };
            draw_tree(&context, &mut app, Vec::new());
            let shapes = draw_tree(&context, &mut app, Vec::new());
            let name = if names.is_empty() { "forest" } else { names[0] };
            let button = label_bounds(&shapes, name).unwrap().center();
            click_tree(&context, &mut app, button);
            assert_eq!(
                app.object_panel
                    .color_edit
                    .as_ref()
                    .unwrap()
                    .input
                    .linear
                    .map(f32::to_bits),
                crate::named_color(name).unwrap().map(f32::to_bits)
            );
        }
        assert_eq!(colors(&app), before);
    }
}
