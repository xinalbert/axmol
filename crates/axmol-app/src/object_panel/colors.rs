//! Draft color input; applying a draft uses the same scene command as the console.

use super::{AxmolApp, Command, Palette, SceneCommand, SceneTarget, color_menu};

pub(super) struct ColorEdit {
    target: String,
    kind: Option<crate::Representation>,
    input: crate::color_input::ColorInput,
}

impl ColorEdit {
    fn new(target: SceneTarget<'_>, linear: [f32; 3]) -> Self {
        Self {
            target: target.console_text(),
            kind: None,
            input: crate::color_input::ColorInput::new(linear),
        }
    }
}

impl AxmolApp {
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
            self.object_panel.color_edit = Some(ColorEdit::new(target, rgb));
        }
        ui.menu_button("Sticks", |ui| {
            if ui.button("Use inherited color").clicked() {
                self.submit(Command::Scene(SceneCommand::StickColor(target, None)));
                ui.close();
            }
            if ui.button("By element (CPK)").clicked() {
                self.submit(Command::Scene(SceneCommand::StickColor(
                    target,
                    Some(Palette::Element),
                )));
                ui.close();
            }
            if ui.button("Custom stick color / cards…").clicked() {
                let mut draft = ColorEdit::new(target, [1.0; 3]);
                draft.kind = Some(crate::Representation::Sticks);
                self.object_panel.color_edit = Some(draft);
                ui.close();
            }
        });
        self.property_color_menu(ui, target);
    }

    pub(super) fn open_surface_color(&mut self, target: SceneTarget<'_>) {
        let mut draft = ColorEdit::new(target, self.style.surface_color.unwrap_or([1.0; 3]));
        draft.kind = Some(crate::Representation::Surface);
        self.object_panel.color_edit = Some(draft);
    }

    pub(super) fn draw_atom_color(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.object_panel.color_edit.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = match edit.kind {
            Some(crate::Representation::Sticks) => "Sticks color",
            Some(crate::Representation::Surface) => "Surface color",
            _ => "Custom color",
        };
        egui::Window::new(title)
            .id(egui::Id::new("atom_color"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(370.0)
            .show(ctx, |ui| {
                ui.label(format!("Target: {}", edit.target));
                apply = edit.input.controls(ui);
                cancel = ui.button("Cancel").clicked();
            });
        if open && !cancel {
            if apply {
                match SceneTarget::parse(&edit.target) {
                    Ok(target) => {
                        let rgb = edit.input.linear;
                        let color = Palette::Solid(rgb);
                        let command = match edit.kind {
                            Some(crate::Representation::Sticks) => {
                                Command::Scene(SceneCommand::StickColor(target, Some(color)))
                            }
                            Some(crate::Representation::Surface) => Command::Setting(
                                crate::settings::SettingCommand::surface_color(target, rgb),
                            ),
                            _ => Command::Scene(SceneCommand::Color(target, color)),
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
        ATOM_CATEGORIES, click_tree, draw_tree, label_bounds, row_action_center,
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
            label_bounds(&shapes, "Sticks").unwrap().center(),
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
