use crate::{AxmolApp, Camera};
use axmol_app::gpu::offscreen::figure::Mark;
use egui::{Color32, Pos2, Shape};
use std::fmt::Write as _;

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn collect(shape: &Shape, scale: f32, marks: &mut Vec<Mark>) -> Result<(), String> {
    let point = |p: Pos2| [p.x * scale, p.y * scale];
    match shape {
        Shape::Vec(items) => {
            for item in items {
                collect(item, scale, marks)?;
            }
        }
        Shape::LineSegment { points, stroke } => marks.push(Mark::Line(
            point(points[0]),
            point(points[1]),
            stroke.width * scale,
            rgb(stroke.color),
        )),
        Shape::Circle(c) => {
            marks.push(Mark::Circle(point(c.center), c.radius * scale, rgb(c.fill)));
        }
        Shape::Rect(r) if r.fill != Color32::TRANSPARENT => marks.push(Mark::Rect(
            point(r.rect.min),
            [r.rect.width() * scale, r.rect.height() * scale],
            rgb(r.fill),
        )),
        Shape::Noop | Shape::Rect(_) => (),
        Shape::Text(t) => {
            let Some(section) = t.galley.job.sections.first() else {
                return Ok(());
            };
            let font = &section.format.font_id;
            let center = t.pos + t.galley.size() * 0.5 + egui::vec2(0., font.size * 0.34);
            marks.push(Mark::Text(
                point(center),
                font.size * scale,
                rgb(t.override_text_color.unwrap_or(t.fallback_color)),
                font.family == egui::FontFamily::Monospace,
                t.galley.text().to_owned(),
            ));
        }
        _ => return Err("unsupported annotation geometry in image export".into()),
    }
    Ok(())
}

impl AxmolApp {
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn export_marks(
        &self,
        size: [u32; 2],
        camera: &Camera,
    ) -> Result<Vec<Mark>, String> {
        let pixels = size.map(|n| n as f32);
        let scale = (pixels[1] / 800.).min(pixels[0] / 600.);
        let rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(pixels[0], pixels[1]) / scale);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let painter = ui.painter().with_clip_rect(rect);
                if self.graph_view.visible {
                    self.paint_export_graph(&painter, rect);
                    return;
                }
                let active = self
                    .loaded
                    .as_ref()
                    .is_some_and(|f| self.object_tree.visible(f.node));
                self.paint_export_labels(&painter, rect, pixels, scale, camera);
                self.paint_named_measurements(camera, &painter, rect, pixels, scale, active);
                if active && let (Some(overlay), Some(mol)) = (self.overlay(), self.mol.as_ref()) {
                    let project = |p| {
                        camera
                            .project(p, mol.center, pixels[0], pixels[1])
                            .map(|p| egui::pos2(p.x / scale, p.y / scale))
                    };
                    if let (Some(a), Some(b)) = (project(overlay.a), project(overlay.b)) {
                        let c = crate::color_input::to_color32(overlay.color);
                        painter.line_segment([a, b], egui::Stroke::new(overlay.width, c));
                        painter.text(
                            a.lerp(b, 0.5),
                            egui::Align2::CENTER_BOTTOM,
                            overlay.label,
                            egui::FontId::proportional(13.),
                            c,
                        );
                    }
                }
            },
        );
        // Only shape geometry is consumed. There is no GPU font atlas for this context.
        output.textures_delta.clear();
        let mut marks = Vec::new();
        for item in output.shapes {
            collect(&item.shape, scale, &mut marks)?;
        }
        Ok(marks)
    }

    pub(crate) fn draw_image_controls(&mut self, ctx: &egui::Context) {
        let draft = &mut self.image_controls;
        let mut open = draft.open;
        if !open {
            return;
        }
        let mut submit = false;
        egui::Window::new("Export image")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for ext in ["png", "jpg", "tiff", "svg", "pdf"] {
                        if ui
                            .selectable_value(&mut draft.ext, ext, ext.to_uppercase())
                            .changed()
                        {
                            draft.path = std::path::Path::new(&draft.path)
                                .with_extension(ext)
                                .display()
                                .to_string();
                            if ext == "jpg" && draft.bg == "transparent" {
                                draft.bg = "white";
                            }
                        }
                    }
                });
                ui.text_edit_singleline(&mut draft.path);
                ui.horizontal(|ui| {
                    for (name, dimensions) in [
                        ("Pixels", [2400, 1600]),
                        ("85 mm", [85, 60]),
                        ("180 mm", [180, 120]),
                    ] {
                        if ui.button(name).clicked() {
                            draft.unit = if name == "Pixels" {
                                Unit::Pixels
                            } else {
                                Unit::Millimeters
                            };
                            draft.size = dimensions;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(match draft.unit {
                        Unit::Millimeters => "mm",
                        Unit::Pixels => "px",
                    });
                    ui.add(egui::DragValue::new(&mut draft.size[0]).range(1..=65536));
                    ui.label("×");
                    ui.add(egui::DragValue::new(&mut draft.size[1]).range(1..=65536));
                    ui.label("DPI");
                    ui.add(egui::DragValue::new(&mut draft.dpi).range(1..=65535));
                });
                ui.horizontal(|ui| {
                    ui.label("Background");
                    for bg in ["transparent", "white", "black"] {
                        if draft.ext != "jpg" || bg != "transparent" {
                            ui.selectable_value(&mut draft.bg, bg, bg);
                        }
                    }
                });
                if draft.ext == "jpg" {
                    ui.add(egui::Slider::new(&mut draft.quality, 1..=100).text("JPEG quality"));
                }
                if !self.graph_view.visible {
                    ui.horizontal(|ui| {
                        ui.label("SSAA");
                        for n in [1, 4, 16] {
                            ui.selectable_value(&mut draft.aa, n, format!("{n}×"));
                        }
                        ui.checkbox(&mut draft.ao, "Ambient occlusion");
                    });
                    ui.checkbox(&mut draft.shadows, "Contact shadows");
                }
                submit = ui
                    .add_enabled(!draft.path.trim().is_empty(), egui::Button::new("Export"))
                    .clicked();
            });
        draft.open = open && !submit;
        if submit {
            let unit = match draft.unit {
                Unit::Millimeters => "-mm",
                Unit::Pixels => "",
            };
            let [w, h] = draft.size;
            let mut cmd = format!(
                "{} {:?} --width{unit} {w} --height{unit} {h} --dpi {} --bg {}",
                draft.ext, draft.path, draft.dpi, draft.bg
            );
            if draft.ext == "jpg" {
                let _ = write!(cmd, " --quality {}", draft.quality);
            }
            if !self.graph_view.visible {
                let _ = write!(
                    cmd,
                    " --aa {} --ao {} --shadows {}",
                    draft.aa,
                    if draft.ao { "on" } else { "off" },
                    if draft.shadows { "on" } else { "off" }
                );
            }
            self.run_command(&cmd);
        }
    }
}

enum Unit {
    Pixels,
    Millimeters,
}

pub(crate) struct Controls {
    pub(crate) open: bool,
    ext: &'static str,
    path: String,
    unit: Unit,
    size: [u32; 2],
    dpi: u16,
    bg: &'static str,
    quality: u8,
    aa: u32,
    ao: bool,
    shadows: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            open: false,
            ext: "png",
            path: "figure.png".into(),
            unit: Unit::Pixels,
            size: [2400, 1600],
            dpi: 300,
            bg: "transparent",
            quality: 95,
            aa: 4,
            ao: false,
            shadows: false,
        }
    }
}
