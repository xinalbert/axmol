//! Desktop display state for an independent scalar grid.

use std::{path::Path, sync::Arc};

use axmol_io::{DxGrid, import_dx_file_cancellable};

use crate::jobs::Cancellation;

#[derive(Clone)]
pub struct Volume {
    pub grid: Arc<DxGrid>,
    pub name: String,
    pub unit: String,
    pub level: f32,
}

impl Volume {
    pub fn description(&self) -> String {
        let [nx, ny, nz] = self.grid.counts();
        let [min, max] = self.grid.range();
        let mut description = format!(
            "volume {}: {nx} × {ny} × {nz}, isovalue {} {}, range {min} to {max}",
            self.name, self.level, self.unit
        );
        if let Some(field) = self.grid.field_name() {
            description.push_str(" | source field: ");
            description.push_str(field);
        }
        description
    }

    pub fn load(path: &Path, cancel: &Cancellation) -> Result<Self, String> {
        let grid = import_dx_file_cancellable(path, &|| cancel.is_cancelled())?;
        let [min, max] = grid.range();
        Ok(Self {
            grid: Arc::new(grid),
            name: path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("OpenDX")
                .to_owned(),
            unit: "unspecified unit".into(),
            level: min.midpoint(max),
        })
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "grid point counts are below four million"
    )]
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let origin = self.grid.origin();
        let counts = self.grid.counts();
        let spacing = self.grid.spacing();
        let half_extent: [f32; 3] =
            std::array::from_fn(|axis| (counts[axis] - 1) as f32 * spacing[axis] * 0.5);
        let [x, y, z] = half_extent;
        let center = std::array::from_fn(|axis| origin[axis] + half_extent[axis]);
        (center, x.hypot(y).hypot(z))
    }
}

#[cfg(test)]
mod tests {
    use crate::{AxmolApp, gpu::VOLUME_PICK_SLOT, viewport::Pick};

    #[test]
    fn volume_panel_changes_level_fits_and_closes_the_map() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let map = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/linear.dx");
        app.load_path(&map).unwrap();
        let original_atoms = app.mol.as_ref().unwrap().atoms.len();
        app.dirty = false;
        app.geometry_dirty = false;

        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 230.0));
        let draw = |app: &mut AxmolApp, events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.volume_controls(ui);
                    if !ui.input(|input| input.pointer.any_down()) {
                        app.flush_control_command();
                    }
                },
            );
            output.textures_delta.clear();
            output
        };
        let label_position = |frame: &egui::FullOutput, label: &str| {
            frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(label) => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let primary_button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |app: &mut AxmolApp, pos| {
            draw(
                app,
                vec![egui::Event::PointerMoved(pos), primary_button(pos, true)],
            );
            draw(app, vec![primary_button(pos, false)]);
            draw(app, Vec::new())
        };

        let collapsed = draw(&mut app, Vec::new());
        assert!(label_position(&collapsed, "Isovalue ").is_none());
        let header = label_position(&collapsed, "Volume").unwrap();
        let expanded = click(&mut app, header);
        assert!(label_position(&expanded, "0 to 16 unspecified unit").is_some());
        let start = label_position(&expanded, "Isovalue ").unwrap();
        let finish = start + egui::vec2(25.0, 0.0);
        app.log.clear();
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(start),
                primary_button(start, true),
            ],
        );
        draw(
            &mut app,
            vec![egui::Event::PointerMoved(start + egui::vec2(12.0, 0.0))],
        );
        let preview = app.volume.as_ref().unwrap().level;
        assert!((preview - 8.0).abs() > 0.01);
        draw(&mut app, vec![egui::Event::PointerMoved(finish)]);
        assert!((app.volume.as_ref().unwrap().level - preview).abs() > 0.01);
        assert!(app.log.is_empty());
        let changed = draw(&mut app, vec![primary_button(finish, false)]);
        assert!((app.volume.as_ref().unwrap().level - 12.0).abs() < 0.01);
        assert_eq!(app.log, ["> volume level 12"]);
        assert!(app.geometry_dirty);

        app.cam.zoom = 2.0;
        app.dirty = false;
        app.geometry_dirty = false;
        let fit = label_position(&changed, "Fit").unwrap();
        let fitted = click(&mut app, fit);
        assert_eq!(app.cam.zoom.to_bits(), 1.0_f32.to_bits());
        assert!(app.dirty);
        assert!(!app.geometry_dirty);

        let close = label_position(&fitted, "Close").unwrap();
        let closed = click(&mut app, close);
        assert!(app.volume.is_none());
        assert!(app.geometry_dirty);
        assert!(label_position(&closed, "Volume").is_none());
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), original_atoms);
    }

    #[test]
    fn volume_commands_keep_molecular_record_and_reject_failed_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let map = dir.path().join("test map.dx");
        std::fs::write(
            &map,
            concat!(
                "object 1 class gridpositions counts 2 2 2\n",
                "origin 2 -3 5\ndelta 1 0 0\ndelta 0 2 0\ndelta 0 0 3\n",
                "object 2 class gridconnections counts 2 2 2\n",
                "object 3 class array type double rank 0 items 8 data follows\n",
                "-2 4 -2 4 -2 4 -2 4\n",
            ),
        )
        .unwrap();
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let original = app.mol.as_ref().unwrap().atoms.len();
        app.run_command(&format!("open \"{}\"", map.display()));
        app.wait_for_imports();
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), original);
        assert_eq!(
            app.volume.as_ref().unwrap().level.to_bits(),
            1.0_f32.to_bits()
        );
        app.run_command("volume name water potential");
        app.run_command("volume unit kBT/e");
        app.run_command("volume level -1.25");
        app.run_command("volume level NaN");
        let bad = dir.path().join("bad.dx");
        std::fs::write(&bad, "bad input").unwrap();
        assert!(app.load_path(&bad).is_err());
        app.on_pick(
            Pick {
                pixel: [0, 0],
                result: Ok(Some(VOLUME_PICK_SLOT)),
                surface: None,
            },
            64.0,
            64.0,
        );
        assert!(
            app.log
                .last()
                .unwrap()
                .contains("water potential: 2 × 2 × 2, isovalue -1.25 kBT/e")
        );
        assert!(app.measure.a.is_none());
        app.run_command("volume close");
        assert!(app.volume.is_none());
        assert_eq!(app.mol.as_ref().unwrap().atoms.len(), original);
    }
}
