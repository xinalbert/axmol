use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use axmol_io::ImportFormat;
use egui::ViewportCommand;

use crate::{
    AxmolApp, Command, SidebarPanel, appearance, console, object_panel, sequence_panel, session,
};

impl eframe::App for AxmolApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(mut export) = self.scene_export.take() {
            let result = frame
                .wgpu_render_state()
                .ok_or_else(|| "eframe did not provide a wgpu render state".to_owned())
                .and_then(|state| export.save(ctx, state));
            if result.is_ok() {
                for path in &export.paths {
                    eprintln!("wrote {}", path.display());
                }
                if let Some(path) = export.paths.last() {
                    self.say(format!("saved PNG → {}", path.display()));
                }
            }
            self.finish_capture(ctx, result, false);
        }
        if let Some(request) = &self.capture
            && let Some(frame) = request.image(ctx)
        {
            let result = request.save(&frame).map_err(|e| e.to_string());
            if result.is_ok() {
                eprintln!("wrote {}", request.path.display());
            }
            self.capture = None;
            self.finish_capture(ctx, result, true);
        } else if let Some(deadline) = &self.deadline
            && deadline.expired()
        {
            let error = deadline.error(
                self.occluded_frames.load(Ordering::Relaxed),
                self.capture.is_some(),
            );
            self.capture = None;
            self.viewport_exports.clear();
            self.finish_capture(ctx, Err(error.into()), false);
        }

        self.open_dropped_files(ctx);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.handle_native_menu(ctx, frame);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = frame;

        if let Err(error) = self.update_imports() {
            self.say(&error);
            if let Some(sender) = self.startup_failure.take() {
                let _ = sender.send(error);
            }
            self.commands.clear();
            self.shot = None;
            self.viewport_exports.clear();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Run scripts in order and present each saved state before the next command.
        if self.capture.is_none() && self.viewport_exports.is_empty() {
            self.tick_playback(ctx);
        }
        self.update_dssp();
        self.update_smoothing();
        self.poll_property_colors(ctx);
        self.update_video_export(ctx);
        self.run_script_commands(ctx);
        if self.dssp_job.is_some() || self.imports_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
        }
        if self.deadline.is_some()
            || (!self.dssp_pending()
                && !self.imports_pending()
                && (!self.viewport_exports.is_empty()
                    || (self.shot.is_some()
                        && self.commands.is_empty()
                        && self.video_export.is_none()
                        && !self.playback.is_playing())))
        {
            self.start_capture_deadline();
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_edit_actions(ui.ctx());
        let native = self.has_native_menu();
        if !native {
            self.fallback_menu(ui);
        }
        self.draw_sidebar(ui);
        self.draw_viewport_side_panels(ui);
        self.draw_video_controls(ui.ctx());
        self.draw_image_controls(ui.ctx());

        self.draw_appearance_window(ui.ctx());
        self.draw_sequence_panel(ui);
        egui::CentralPanel::default().show(ui, |ui| self.draw_central_view(ui));
        self.draw_settings(ui.ctx(), native);
        if !ui.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(menu) = &self.native_menu {
            menu.sync(self, ui.ctx());
        }
    }

    fn on_exit(&mut self) {
        if let Some(export) = self.video_export.take() {
            export.cancel_and_wait();
        }
        // Drop the Win32 menu and detach its subclass while eframe still owns the window.
        #[cfg(target_os = "windows")]
        {
            self.native_menu = None;
        }
    }
}

impl AxmolApp {
    fn has_native_menu(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.native_menu.is_some()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = self;
            false
        }
    }

    pub(super) fn fallback_menu(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("fallback_menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                self.fallback_edit_menu(ui);
                ui.menu_button("Panels", |ui| {
                    let mut open = self.object_panel.open;
                    if ui.checkbox(&mut open, "Objects").changed() {
                        self.submit(Command::Scene(object_panel::SceneCommand::Panel(open)));
                        ui.close();
                    }
                    let mut open = self.sequence_panel.open;
                    if ui.checkbox(&mut open, "Sequence").changed() {
                        self.submit(Command::Sequence(sequence_panel::SequenceCommand::Panel(
                            open,
                        )));
                        ui.close();
                    }
                    let mut open = self.appearance_window.is_open();
                    if ui.checkbox(&mut open, "Appearance").changed() {
                        self.submit(Command::Appearance(appearance::Appearance::Window(
                            self.appearance_window.toggle(),
                        )));
                        ui.close();
                    }
                    for panel in SidebarPanel::ALL {
                        if ui.button(panel.title()).clicked() {
                            self.submit(Command::Panel(Some(panel)));
                            ui.close();
                        }
                    }
                });
                self.view_controls(ui);
            });
        });
    }

    pub(super) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        let mut panel = egui::Panel::left("console")
            .resizable(true)
            .default_size(330.0);
        if let Some(width) = self.console_width.take() {
            panel = panel.exact_size(width.max(1.0).min(ui.available_width().max(1.0)));
            ui.ctx().request_repaint();
        }
        panel.show(ui, |ui| {
            egui::Panel::bottom("console_input").show(ui, |ui| {
                if let Some(command) = self.console.show(ui, self.object_tree.nodes()) {
                    self.run_command(&command);
                    ui.ctx().request_repaint();
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("log")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    console::show_log(ui, &self.log);
                });
        });
        if let Some(size) = Self::resized_panel(ui, "console") {
            self.record_command(&format!("console width {}", size.x));
        }
    }

    pub(super) fn draw_settings(&mut self, ctx: &egui::Context, native: bool) {
        let Some(panel) = self.sidebar_panel else {
            return;
        };
        let mut open = true;
        egui::Window::new(panel.title())
            .default_width(320.0)
            .scroll([false, true])
            .open(&mut open)
            .show(ctx, |ui| match panel {
                SidebarPanel::Scene => self.scene_controls(ui),
                SidebarPanel::Representation => self.representation_controls(ui, native),
                SidebarPanel::Measurements => self.measurement_controls(ui),
                SidebarPanel::Load => self.load_controls(ui, native),
            });
        if !open {
            self.submit(Command::Panel(None));
        }
    }

    fn scene_controls(&mut self, ui: &mut egui::Ui) {
        if let Some(mol) = self.mol.as_ref() {
            ui.label(mol.selection_report());
        }
        self.record_controls(ui);
        self.dssp_controls(ui);
        self.playback_controls(ui);
        self.volume_controls(ui);
    }

    fn load_controls(&mut self, ui: &mut egui::Ui, native: bool) {
        if !native {
            self.load_path_controls(ui);
        }
        if !native && ui.button("Save session").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            self.save_session_from_ui(&path, false);
        }
        if !native && self.can_save_linked_session() && ui.button("Save linked session").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            self.save_session_from_ui(&path, true);
        }
        self.load_pasted_text(ui);
        if !native {
            if ui.button("Load demo 1tii.pdb").clicked() {
                self.submit(Command::demo());
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.save_name);
                if ui.button("Save PNG").clicked() {
                    let name = self.save_name.clone();
                    self.save_png_from_ui(Path::new(&name));
                }
            });
        }
    }

    pub(super) fn save_session_from_ui(&mut self, path: &Path, linked: bool) {
        let (option, command) = if linked {
            (" --external-xtc", session::SessionCommand::SaveLinked(path))
        } else {
            ("", session::SessionCommand::Save(path))
        };
        self.record_command(&format!("save_session{option} \"{}\"", path.display()));
        if let Err(error) = self.session_command(command) {
            self.say(format!("session save failed: {error}"));
        }
    }

    pub(super) fn save_png_from_ui(&mut self, path: &Path) {
        self.run_command(&format!("png \"{}\"", path.display()));
    }

    fn load_path_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.input_path)
                    .hint_text("Structure, FASTA, SMILES, InChI, session, map or trajectory path")
                    .desired_width(160.0),
            );
            if ui.button("Open").clicked() {
                let path = self.input_path.trim().to_owned();
                self.submit(Command::Load(Path::new(&path)));
            }
            if ui.button("Add").clicked() {
                let path = self.input_path.trim().to_owned();
                self.submit(Command::Append(Path::new(&path)));
            }
        });
        if ui.button("Attach trajectory").clicked() {
            let path = PathBuf::from(self.input_path.trim());
            if let Err(error) = self.attach_trajectory(&path) {
                self.say(format!("trajectory attachment failed: {error}"));
            }
        }
    }

    pub(super) fn can_save_linked_session(&self) -> bool {
        self.displayed_objects().any(|(file, _)| {
            file.result.structures().iter().any(|structure| {
                structure
                    .xtc_source()
                    .is_some_and(axmol_io::XtcSource::is_indexed)
            })
        })
    }

    fn load_pasted_text(&mut self, ui: &mut egui::Ui) {
        ui.text_edit_singleline(&mut self.input_name);
        let format_label = self
            .input_format
            .map_or_else(|| "Auto".into(), |format| format.to_string());
        egui::ComboBox::from_label("Format")
            .selected_text(format_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.input_format, None, "Auto");
                for format in [
                    ImportFormat::Pdb,
                    ImportFormat::Pdbqt,
                    ImportFormat::Pqr,
                    ImportFormat::Mmcif,
                    ImportFormat::Sdf,
                    ImportFormat::Mol,
                    ImportFormat::Mol2,
                    ImportFormat::Cml,
                    ImportFormat::Maestro,
                    ImportFormat::Gro,
                    ImportFormat::Xyz,
                ] {
                    ui.selectable_value(&mut self.input_format, Some(format), format.to_string());
                }
            });
        ui.add_sized(
            [ui.available_width(), 90.0],
            egui::TextEdit::multiline(&mut self.input_text).hint_text(
                "Paste PDB, PDBQT, PQR, mmCIF, SDF, MOL, MOL2, CML, Maestro, GRO or XYZ",
            ),
        );
        if ui.button("Import text").clicked() && !self.input_text.is_empty() {
            let fmt = self
                .input_format
                .or_else(|| axmol_io::detect_text_format(&self.input_text))
                .unwrap_or(ImportFormat::Pdb);
            let name = if self.input_name.is_empty() {
                "pasted".to_string()
            } else {
                self.input_name.clone()
            };
            let txt = std::mem::take(&mut self.input_text);
            self.submit(Command::LoadText {
                text: &txt,
                format: fmt,
                name: &name,
            });
        }
    }
}
