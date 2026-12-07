use crate::{AxmolApp, command::Command, named_color, scene::Style};

const WINDOW_USAGE: &str = "appearance show|hide";
pub(super) const WINDOW_HELP: &str = "appearance show|hide  open or close the Appearance window";
pub(super) const HELP: [&str; 6] = [
    WINDOW_HELP,
    "lighting soft     diffuse lighting with ambient fill and no specular highlight (default)",
    "lighting classic  original lighting with specular highlights",
    "lighting flat     even ambient lighting",
    "set NAME VALUE    ambient, direct, reflect, specular or shininess",
    "background [black|white|slate|COLOR|#RRGGBB|R G B]  set or report the viewport background",
];

#[derive(Clone, Copy)]
pub(super) enum Appearance {
    Window(AppearanceWindow),
    Lighting(Lighting),
    Background([f32; 3]),
    ReportLighting,
    ReportBackground,
}

#[derive(Clone, Copy, Default)]
pub(super) enum AppearanceWindow {
    Open,
    #[default]
    Closed,
}

impl AppearanceWindow {
    pub(super) fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }

    pub(super) fn toggle(self) -> Self {
        match self {
            Self::Open => Self::Closed,
            Self::Closed => Self::Open,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Lighting {
    Soft,
    Classic,
    Flat,
}

impl Lighting {
    pub(super) const ALL: [Self; 3] = [Self::Soft, Self::Classic, Self::Flat];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Classic => "classic",
            Self::Flat => "flat",
        }
    }

    fn values(self) -> [f32; 5] {
        match self {
            Self::Soft => [0.34, 0.48, 0.45, 0.0, 32.0],
            Self::Classic => [0.14, 0.45, 0.45, 1.0, 55.0],
            Self::Flat => [1.0, 0.0, 0.45, 0.0, 32.0],
        }
    }

    pub(super) fn apply(self, style: &mut Style) {
        for (field, value) in Light::ALL.into_iter().zip(self.values()) {
            field.apply(style, value);
        }
    }

    fn matches(self, style: &Style) -> bool {
        Light::ALL
            .into_iter()
            .zip(self.values())
            .all(|(field, value)| (field.value(style) - value).abs() < 1e-5)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Light {
    Ambient,
    Direct,
    Reflect,
    Specular,
    Shininess,
}

impl Light {
    pub(super) const ALL: [Self; 5] = [
        Self::Ambient,
        Self::Direct,
        Self::Reflect,
        Self::Specular,
        Self::Shininess,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Ambient => "ambient",
            Self::Direct => "direct",
            Self::Reflect => "reflect",
            Self::Specular => "specular",
            Self::Shininess => "shininess",
        }
    }

    pub(super) fn value(self, style: &Style) -> f32 {
        match self {
            Self::Ambient => style.ambient,
            Self::Direct => style.direct,
            Self::Reflect => style.reflect,
            Self::Specular => style.specular,
            Self::Shininess => style.shininess,
        }
    }

    pub(super) fn apply(self, style: &mut Style, value: f32) {
        match self {
            Self::Ambient => style.ambient = value,
            Self::Direct => style.direct = value,
            Self::Reflect => style.reflect = value,
            Self::Specular => style.specular = value,
            Self::Shininess => style.shininess = value.max(0.0),
        }
    }

    fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            Self::Ambient | Self::Specular => 0.0..=1.0,
            Self::Direct | Self::Reflect => 0.0..=1.5,
            Self::Shininess => 0.0..=200.0,
        }
    }
}

impl Appearance {
    pub(super) const BACKGROUNDS: &[&str] = &["black", "white", "slate"];

    pub(super) fn console_text(self) -> String {
        match self {
            Self::Window(window) => {
                format!("appearance {}", crate::command::show_hide(window.is_open()))
            }
            Self::Lighting(preset) => format!("lighting {}", preset.name()),
            Self::Background(rgb) => format!("background {}", crate::command::rgb_text(rgb)),
            Self::ReportLighting => "lighting".into(),
            Self::ReportBackground => "background".into(),
        }
    }

    pub(super) fn window(argument: &str) -> Result<Self, String> {
        let mut words = argument.split_whitespace();
        let action = match words.next() {
            Some("window") => words.next(),
            action => action,
        };
        match (action, words.next()) {
            (Some("show"), None) => Ok(Self::Window(AppearanceWindow::Open)),
            (Some("hide"), None) => Ok(Self::Window(AppearanceWindow::Closed)),
            _ => Err(format!("usage: {WINDOW_USAGE}")),
        }
    }

    pub(super) fn lighting(argument: &str) -> Result<Self, String> {
        if argument.is_empty() {
            return Ok(Self::ReportLighting);
        }
        Lighting::ALL
            .into_iter()
            .find(|preset| preset.name().eq_ignore_ascii_case(argument))
            .map(Self::Lighting)
            .ok_or_else(|| "usage: lighting [soft|classic|flat]".into())
    }

    pub(super) fn background(argument: &str) -> Result<Self, String> {
        let color = match argument.split_whitespace().collect::<Vec<_>>().as_slice() {
            [] => return Ok(Self::ReportBackground),
            [name] if name.eq_ignore_ascii_case("slate") => Some([0.10, 0.12, 0.16]),
            [name] => parse_hex(name).or_else(|| named_color(name)),
            [r, g, b] => {
                let mut rgb = [0.0; 3];
                for (channel, value) in rgb.iter_mut().zip([r, g, b]) {
                    *channel = value
                        .parse::<f32>()
                        .ok()
                        .filter(|value| (0.0..=1.0).contains(value))
                        .ok_or("background RGB values must be between 0 and 1")?;
                }
                Some(rgb)
            }
            _ => None,
        };
        color
            .map(Self::Background)
            .ok_or_else(|| "usage: background [black|white|slate|COLOR|#RRGGBB|R G B]".into())
    }

    fn apply(self, style: &mut Style) {
        match self {
            Self::Lighting(preset) => preset.apply(style),
            Self::Background(rgb) => style.background = rgb,
            Self::Window(_) | Self::ReportLighting | Self::ReportBackground => {}
        }
    }
}

fn parse_hex(text: &str) -> Option<[f32; 3]> {
    let hex = text.strip_prefix('#').or_else(|| text.strip_prefix("0x"))?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut rgb = [0.0; 3];
    for (index, channel) in rgb.iter_mut().enumerate() {
        *channel = f32::from(u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).ok()?) / 255.0;
    }
    Some(rgb)
}

const APPEARANCE_WINDOW_ID: &str = "appearance_window";

impl AxmolApp {
    pub(super) fn execute_appearance(&mut self, appearance: Appearance) {
        match appearance {
            Appearance::Window(window) => self.appearance_window = window,
            Appearance::ReportBackground => {
                let [r, g, b] = crate::raster::to_u8(self.style.background);
                self.say(format!("background #{r:02X}{g:02X}{b:02X}"));
            }
            Appearance::ReportLighting => {
                let values = Light::ALL
                    .map(|field| format!("{}={:.2}", field.name(), field.value(&self.style)));
                self.say(format!("lighting {}", values.join("  ")));
            }
            Appearance::Lighting(_) | Appearance::Background(_) => {
                appearance.apply(&mut self.style);
                for object in &mut self.other_objects {
                    appearance.apply(&mut object.style);
                }
                self.dirty = true;
            }
        }
    }

    pub(super) fn draw_appearance_window(&mut self, ctx: &egui::Context) {
        if !self.appearance_window.is_open() {
            return;
        }
        let mut open = true;
        egui::Window::new("Appearance")
            .id(egui::Id::new(APPEARANCE_WINDOW_ID))
            .auto_sized()
            .default_width(260.0)
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| self.appearance_controls(ui));
        if !open {
            self.submit(Command::Appearance(Appearance::Window(
                AppearanceWindow::Closed,
            )));
        }
    }

    fn appearance_controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Lighting");
        ui.horizontal(|ui| {
            for preset in Lighting::ALL {
                if ui
                    .selectable_label(preset.matches(&self.style), preset.name())
                    .clicked()
                {
                    self.submit(Command::Appearance(Appearance::Lighting(preset)));
                }
            }
        });
        for field in Light::ALL {
            let mut value = field.value(&self.style);
            let response = ui.add(
                egui::Slider::new(&mut value, field.range())
                    .clamping(egui::SliderClamping::Edits)
                    .update_while_editing(false)
                    .text(field.name()),
            );
            if response.changed() {
                self.preview_setting(
                    &response,
                    crate::settings::Setting::light(field),
                    crate::settings::Value::Number(value),
                );
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Background");
            let rgb = crate::raster::to_u8(self.style.background);
            let mut color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let response = egui::color_picker::color_edit_button_srgba(
                ui,
                &mut color,
                egui::color_picker::Alpha::Opaque,
            );
            if response.changed() {
                let rgb =
                    [color.r(), color.g(), color.b()].map(|channel| f32::from(channel) / 255.0);
                let action = Appearance::Background(rgb);
                self.submit_quiet(Command::Appearance(action));
                self.log_control(&response, action.console_text());
            }
        });
        ui.horizontal(|ui| {
            for &name in Appearance::BACKGROUNDS {
                if ui.button(name).clicked()
                    && let Ok(appearance) = Appearance::background(name)
                {
                    self.submit(Command::Appearance(appearance));
                }
            }
        });
    }
}

pub(super) fn copy_appearance(from: &Style, to: &mut Style) {
    for field in Light::ALL {
        field.apply(to, field.value(from));
    }
    to.background = from.background;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "compares menu and command changes in one live UI"
    )]
    fn appearance_window_reflects_commands_and_edits_the_live_view() {
        let mut app = AxmolApp::new(None, Vec::new(), None, std::sync::Arc::default());
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
        let draw = |app: &mut AxmolApp, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.draw_sidebar(ui);
                    app.draw_object_panel(ui);
                    app.draw_appearance_window(ui.ctx());
                    egui::CentralPanel::default().show(ui, |ui| app.draw_viewport(ui));
                    app.draw_settings(ui.ctx(), true);
                    if !ui.input(|input| input.pointer.any_down()) {
                        app.flush_control_command();
                    }
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let locate = |shapes: &[egui::epaint::ClippedShape], name| {
            shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    let rect = text.visual_bounding_rect();
                    shape.clip_rect.contains_rect(rect).then_some(rect.center())
                }
                _ => None,
            })
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |app: &mut AxmolApp, pos| {
            draw(app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
            draw(app, vec![button(pos, false)]);
        };

        assert!(locate(&draw(&mut app, Vec::new()), "Appearance").is_none());
        app.run_command("appearance show");
        app.run_command("lighting classic");
        app.run_command("set ambient 2");
        app.run_command("background #203040");
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        assert!(locate(&shapes, "Appearance").is_some());
        assert!((Light::Ambient.value(&app.style) - 2.0).abs() < f32::EPSILON);
        assert_eq!(crate::raster::to_u8(app.style.background), [32, 48, 64]);
        for field in Light::ALL {
            assert!(locate(&shapes, field.name()).is_some());
        }

        let axes = app.cam.axes;
        click(&mut app, locate(&shapes, "soft").unwrap());
        assert!(Lighting::Soft.matches(&app.style));
        let window = ctx
            .memory(|memory| memory.area_rect(APPEARANCE_WINDOW_ID))
            .unwrap();
        let start = egui::pos2(window.left() + 45.0, locate(&shapes, "ambient").unwrap().y);
        let end = start + egui::vec2(65.0, 0.0);
        let log_start = app.log.len();
        draw(
            &mut app,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        let ambient = app.style.ambient;
        draw(&mut app, vec![egui::Event::PointerMoved(end)]);
        assert!(app.style.ambient > ambient + 0.2);
        draw(&mut app, vec![button(end, false)]);
        let adjusted = app.style.ambient.to_bits();
        assert_eq!(
            app.log[log_start..]
                .iter()
                .filter(|line| line.starts_with("> set ambient "))
                .count(),
            1
        );
        app.run_command("undo");
        assert!(Lighting::Soft.matches(&app.style));
        app.run_command("redo");
        assert_eq!(app.style.ambient.to_bits(), adjusted);
        click(&mut app, locate(&shapes, "white").unwrap());
        assert_eq!(crate::raster::to_u8(app.style.background), [255; 3]);
        assert_eq!(
            app.cam.axes.map(|axis| axis.map(f32::to_bits)),
            axes.map(|axis| axis.map(f32::to_bits))
        );
        assert_eq!(app.selection_count(), 0);

        app.sidebar_panel = Some(crate::SidebarPanel::Scene);
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        assert!(locate(&shapes, "Appearance").is_some());
        assert!(locate(&shapes, "Scene").is_some());
        app.run_command("appearance hide");
        let shapes = draw(&mut app, Vec::new());
        assert!(locate(&shapes, "Appearance").is_none());
        assert!(locate(&shapes, "Scene").is_some());

        app.sidebar_panel = None;
        app.run_command("appearance window show");
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        let window = ctx
            .memory(|memory| memory.area_rect(APPEARANCE_WINDOW_ID))
            .unwrap();
        click(
            &mut app,
            egui::pos2(
                window.right() - 17.0,
                locate(&shapes, "Appearance").unwrap().y,
            ),
        );
        assert_eq!(app.log.last().unwrap(), "> appearance hide");
    }
}
