//! Mouse, picking and frame controls docked under the object tree.

use egui::{Button, RichText, Ui};

use crate::{AxmolApp, Command, Selection, selection_ui::PickMode};

impl AxmolApp {
    pub(crate) fn draw_viewport_side_panels(&mut self, ui: &mut Ui) {
        if !self.draw_object_panel(ui)
            && let Some(job) = self.pending_job_caption()
        {
            egui::Panel::bottom("viewport_job_status").show(ui, |ui| {
                self.draw_job_status(ui, job);
            });
        }
    }

    pub(super) fn draw_viewport_status(&mut self, ui: &mut Ui) {
        let job = self.pending_job_caption();
        if self.graph_view.visible && job.is_none() {
            return;
        }
        egui::Panel::bottom("viewport_status")
            .default_size(if self.graph_view.visible { 30.0 } else { 146.0 })
            .show(ui, |ui| {
                if !self.graph_view.visible {
                    self.mouse_mode_control(ui);
                    self.pick_mode_control(ui);
                    self.viewport_frame_controls(ui);
                    if job.is_some() {
                        ui.separator();
                    }
                }
                if let Some(job) = job {
                    self.draw_job_status(ui, job);
                }
            });
    }

    fn pick_mode_control(&mut self, ui: &mut Ui) {
        let label = |mode| match mode {
            PickMode::Atom => "Pick atoms",
            PickMode::Residue => "Pick residues",
        };
        ui.menu_button(label(self.sele.mode), |ui| {
            for mode in [PickMode::Residue, PickMode::Atom] {
                if ui
                    .selectable_label(self.sele.mode == mode, label(mode))
                    .clicked()
                {
                    self.submit(Command::Select(Selection::Mode(mode)));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Choose what a left click selects");
    }

    fn viewport_frame_controls(&mut self, ui: &mut Ui) {
        let Some(file) = self.loaded.as_ref() else {
            return;
        };
        let Some((record, frame)) = file.active else {
            return;
        };
        let structures = file.result.structures();
        let record_count = structures.len();
        let count = structures[record].frame_count();
        let current = frame + 1;
        ui.separator();
        if record_count > 1 {
            ui.label(RichText::new(format!("Record {} / {record_count}", record + 1)).small());
        }
        ui.horizontal_wrapped(|ui| {
            if count > 1
                && ui
                    .add_enabled(current > 1, Button::new("‹").small())
                    .on_hover_text("Previous frame")
                    .clicked()
            {
                self.run_command(&format!("frame {}", current - 1));
            }
            ui.label(format!("Frame {current} / {count}"));
            if count > 1
                && ui
                    .add_enabled(current < count, Button::new("›").small())
                    .on_hover_text("Next frame")
                    .clicked()
            {
                self.run_command(&format!("frame {}", current + 1));
            }
        });
        self.playback_controls(ui);
        ui.horizontal(|ui| {
            ui.label("Export");
            if ui.button("Image…").clicked() {
                self.run_command("export_image");
            }
            if ui.button("Video…").clicked() {
                self.run_command("export_video");
                ui.ctx().request_repaint();
            }
        });
    }

    fn pending_job_caption(&self) -> Option<&'static str> {
        if self.smooth_job.is_some() {
            Some("Smoothing trajectory…")
        } else if self.imports_pending() {
            Some("Importing…")
        } else if self.viewport.molecular_surface_pending() {
            Some("Preparing surface…")
        } else {
            None
        }
    }

    fn draw_job_status(&mut self, ui: &mut Ui, status: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.label(status);
            if ui.small_button("Cancel").clicked() {
                self.submit(Command::Jobs(true));
                ui.ctx().request_repaint();
            }
        });
    }
}
