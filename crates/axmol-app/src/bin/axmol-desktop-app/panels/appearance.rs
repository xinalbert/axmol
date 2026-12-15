use crate::{
    AxmolApp,
    command::{Command, SceneTarget},
    object_tree::NodeId,
    scene::Style,
};

const WINDOW_USAGE: &str = "appearance show|selection|hide";
pub(crate) const WINDOW_HELP: &str =
    "appearance show|selection|hide  edit viewport or selection lighting";
pub(crate) const HELP: [&str; 9] = [
    "set light_x|light_y VALUE (-2..2), set light_key|light_fill|light_rim VALUE (0..2)",
    WINDOW_HELP,
    "appearance aa|ao|shadows on|off  GPU viewport effects",
    "lighting matte|gloss  broad or tight highlights",
    "lighting soft     diffuse lighting with ambient fill and no specular highlight (default)",
    "lighting classic  original lighting with specular highlights",
    "lighting flat     even ambient lighting",
    "set NAME VALUE [, TARGET]    ambient, direct, reflect, specular or shininess",
    "background [COLOR|#RGB|#RRGGBB|0xRRGGBB|rgb(R,G,B)|R G B]  set or report the viewport background",
];

#[derive(Clone, Copy)]
pub(crate) enum Appearance {
    Effect(Effect, bool),
    Window(AppearanceWindow),
    Lighting(Lighting),
    Background([f32; 3]),
    ReportLighting,
    ReportBackground,
}

#[derive(Clone, Copy)]
pub(crate) enum Effect {
    Aa,
    Ao,
    Shadows,
}
impl Effect {
    const ALL: [Self; 3] = [Self::Aa, Self::Ao, Self::Shadows];
    fn name(self) -> &'static str {
        ["aa", "ao", "shadows"][self as usize]
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) enum AppearanceWindow {
    Open,
    Selection,
    #[default]
    Closed,
}

impl AppearanceWindow {
    pub(crate) fn is_open(self) -> bool {
        !matches!(self, Self::Closed)
    }

    pub(crate) fn toggle(self) -> Self {
        match self {
            Self::Open | Self::Selection => Self::Closed,
            Self::Closed => Self::Open,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Lighting {
    Matte,
    Gloss,
    Soft,
    Classic,
    Flat,
}

impl Lighting {
    pub(crate) const ALL: [Self; 5] = [
        Self::Soft,
        Self::Classic,
        Self::Flat,
        Self::Matte,
        Self::Gloss,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Matte => "matte",
            Self::Gloss => "gloss",
            Self::Classic => "classic",
            Self::Flat => "flat",
        }
    }

    fn values(self) -> [f32; 5] {
        match self {
            Self::Soft => [0.34, 0.48, 0.45, 0.0, 32.0],
            Self::Matte => [0.32, 0.59, 0.36, 0.22, 12.0],
            Self::Gloss => [0.24, 0.60, 0.60, 0.85, 100.0],
            Self::Classic => [0.14, 0.45, 0.45, 1.0, 55.0],
            Self::Flat => [1.0, 0.0, 0.45, 0.0, 32.0],
        }
    }

    pub(crate) fn apply(self, style: &mut Style) {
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
pub(crate) enum Light {
    Ambient,
    Direct,
    Reflect,
    Specular,
    Shininess,
}

impl Light {
    pub(crate) const ALL: [Self; 5] = [
        Self::Ambient,
        Self::Direct,
        Self::Reflect,
        Self::Specular,
        Self::Shininess,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Ambient => "ambient",
            Self::Direct => "direct",
            Self::Reflect => "reflect",
            Self::Specular => "specular",
            Self::Shininess => "shininess",
        }
    }

    pub(crate) fn value(self, style: &Style) -> f32 {
        match self {
            Self::Ambient => style.ambient,
            Self::Direct => style.direct,
            Self::Reflect => style.reflect,
            Self::Specular => style.specular,
            Self::Shininess => style.shininess,
        }
    }

    pub(crate) fn apply(self, style: &mut Style, value: f32) {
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
    pub(crate) const BACKGROUNDS: &[&str] = &["black", "white", "dark"];

    pub(crate) fn console_text(self) -> String {
        match self {
            Self::Window(window) => format!(
                "appearance {}",
                match window {
                    AppearanceWindow::Open => "show",
                    AppearanceWindow::Selection => "selection",
                    AppearanceWindow::Closed => "hide",
                }
            ),
            Self::Lighting(preset) => format!("lighting {}", preset.name()),
            Self::Effect(effect, on) => format!(
                "appearance {} {}",
                effect.name(),
                if on { "on" } else { "off" }
            ),
            Self::Background(rgb) => format!("background {}", crate::command::rgb_text(rgb)),
            Self::ReportLighting => "lighting".into(),
            Self::ReportBackground => "background".into(),
        }
    }

    pub(crate) fn window(argument: &str) -> Result<Self, String> {
        let mut words = argument.split_whitespace();
        if let Some(effect) = Effect::ALL
            .into_iter()
            .find(|e| words.clone().next() == Some(e.name()))
        {
            return match (words.nth(1), words.next()) {
                (Some("on"), None) => Ok(Self::Effect(effect, true)),
                (Some("off"), None) => Ok(Self::Effect(effect, false)),
                _ => Err(format!("usage: appearance {} on|off", effect.name())),
            };
        }
        let action = match words.next() {
            Some("window") => words.next(),
            action => action,
        };
        match (action, words.next()) {
            (Some("show"), None) => Ok(Self::Window(AppearanceWindow::Open)),
            (Some("selection"), None) => Ok(Self::Window(AppearanceWindow::Selection)),
            (Some("hide"), None) => Ok(Self::Window(AppearanceWindow::Closed)),
            _ => Err(format!("usage: {WINDOW_USAGE}")),
        }
    }

    pub(crate) fn lighting(argument: &str) -> Result<Self, String> {
        if argument.is_empty() {
            return Ok(Self::ReportLighting);
        }
        Lighting::ALL
            .into_iter()
            .find(|preset| preset.name().eq_ignore_ascii_case(argument))
            .map(Self::Lighting)
            .ok_or_else(|| "usage: lighting [soft|classic|flat|matte|gloss]".into())
    }

    pub(crate) fn background(argument: &str) -> Result<Self, String> {
        if argument.trim().is_empty() {
            return Ok(Self::ReportBackground);
        }
        let linear = crate::color_input::parse(argument)?;
        // Preserve legacy numeric background commands and session values. Explicit
        // sRGB syntax and named colors use the same displayed color as atom/label inputs.
        let numeric = argument
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']');
        let numeric = numeric.replace(',', " ");
        let numeric = numeric.split_whitespace().collect::<Vec<_>>();
        let legacy = numeric.len() == 3 && numeric.iter().all(|value| value.parse::<f32>().is_ok());
        Ok(Self::Background(if legacy {
            linear
        } else {
            crate::color_input::linear_to_background(linear)
        }))
    }

    fn apply(self, style: &mut Style) {
        match self {
            Self::Lighting(preset) => preset.apply(style),
            Self::Background(rgb) => style.background = rgb,
            Self::Effect(..) | Self::Window(_) | Self::ReportLighting | Self::ReportBackground => {}
        }
    }
}

const APPEARANCE_WINDOW_ID: &str = "appearance_window";

pub(crate) struct ScopedLight {
    pub value: f32,
    pub mixed: bool,
    pub overridden: bool,
}

impl AxmolApp {
    pub(crate) fn scoped_light(
        &self,
        field: Light,
        scopes: &[(NodeId, Vec<bool>)],
    ) -> Option<ScopedLight> {
        let fallback = field.value(&self.style);
        let mut values = self.displayed_objects().flat_map(|(file, view)| {
            scopes
                .iter()
                .find(|(id, _)| *id == file.node)
                .into_iter()
                .flat_map(move |(_, mask)| {
                    mask.iter()
                        .enumerate()
                        .filter(|(_, included)| **included)
                        .map(move |(slot, _)| {
                            view.molecule
                                .lighting
                                .get(&slot)
                                .and_then(|row| row[field as usize])
                        })
                })
        });
        let first = values.next()?;
        let value = first.unwrap_or(fallback);
        let mut light = ScopedLight {
            value,
            mixed: false,
            overridden: first.is_some(),
        };
        for item in values {
            light.mixed |= item != first;
            light.overridden |= item.is_some();
        }
        Some(light)
    }

    pub(crate) fn execute_appearance(&mut self, appearance: Appearance) {
        match appearance {
            Appearance::Window(window) => self.appearance_window = window,
            Appearance::Effect(effect, on) => {
                if on && !self.viewport.gpu_enabled() {
                    self.say("Viewport effects require the GPU viewport");
                    return;
                }
                self.viewport.effects[effect as usize] = on;
                self.dirty = true;
            }
            Appearance::ReportBackground => {
                let [r, g, b] = crate::raster::to_u8(self.style.background);
                self.say(format!("background #{r:02X}{g:02X}{b:02X}"));
            }
            Appearance::ReportLighting => {
                let values = Light::ALL
                    .map(|field| format!("{}={:.2}", field.name(), field.value(&self.style)));
                self.say(format!("lighting {}", values.join("  ")));
                let l = self.style.lights;
                self.say(format!(
                    "light_x={} light_y={} light_key={} light_fill={} light_rim={}",
                    l.x, l.y, l.key, l.fill, l.rim
                ));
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

    pub(crate) fn draw_appearance_window(&mut self, ctx: &egui::Context) {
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
        let selection = matches!(self.appearance_window, AppearanceWindow::Selection);
        ui.horizontal(|ui| {
            for (name, selected, window) in [
                ("Viewport", !selection, AppearanceWindow::Open),
                ("Selection", selection, AppearanceWindow::Selection),
            ] {
                if ui.selectable_label(selected, name).clicked() && !selected {
                    self.submit(Command::Appearance(Appearance::Window(window)));
                }
            }
        });
        if selection {
            self.selection_lighting_controls(ui);
            return;
        }
        ui.label("Lighting");
        ui.horizontal_wrapped(|ui| {
            for preset in Lighting::ALL {
                if ui
                    .selectable_label(preset.matches(&self.style), preset.name())
                    .clicked()
                {
                    self.submit(Command::Appearance(Appearance::Lighting(preset)));
                }
            }
        });
        ui.add_enabled_ui(self.viewport.gpu_enabled(), |ui| {
            for (effect, label) in Effect::ALL.into_iter().zip([
                "Edge antialiasing",
                "Ambient occlusion",
                "Contact shadows",
            ]) {
                let mut enabled = self.viewport.effects[effect as usize];
                if ui.checkbox(&mut enabled, label).changed() {
                    self.submit(Command::Appearance(Appearance::Effect(effect, enabled)));
                }
            }
        });
        ui.collapsing("Studio lights", |ui| self.studio_controls(ui));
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
        if let Some(linear) = crate::color_input::color_button(
            ui,
            "Background",
            crate::color_input::background_to_linear(self.style.background),
            self.color_history.entries(),
        ) {
            self.set_color_setting(
                "bg_rgb",
                crate::settings::Value::Color(crate::color_input::linear_to_background(linear)),
            );
        }
        ui.horizontal(|ui| {
            for &name in Appearance::BACKGROUNDS {
                if ui.button(name).clicked()
                    && let Ok(appearance) = Appearance::background(if name == "dark" {
                        "0.10 0.12 0.16"
                    } else {
                        name
                    })
                {
                    self.submit(Command::Appearance(appearance));
                }
            }
        });
    }

    fn studio_controls(&mut self, ui: &mut egui::Ui) {
        let lights = self.style.lights;
        for (name, label, mut value, min) in [
            ("light_x", "Key X", lights.x, -2.0),
            ("light_y", "Key Y", lights.y, -2.0),
            ("light_key", "Key", lights.key, 0.0),
            ("light_fill", "Fill", lights.fill, 0.0),
            ("light_rim", "Rim", lights.rim, 0.0),
        ] {
            let response = ui.add(
                egui::Slider::new(&mut value, min..=2.0)
                    .text(label)
                    .update_while_editing(false),
            );
            if response.changed() {
                self.preview_setting(
                    &response,
                    crate::settings::Setting::find(name).expect("studio light setting"),
                    crate::settings::Value::Number(value),
                );
            }
        }
    }

    fn selection_lighting_controls(&mut self, ui: &mut egui::Ui) {
        use crate::settings::{Setting, SettingCommand, Value};
        let target = SceneTarget::Selected;
        let Ok(scopes) = self.atom_style_targets(target) else {
            return;
        };
        if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
            ui.label("Select atoms to adjust their lighting.");
            return;
        }
        for field in Light::ALL {
            let Some(light) = self.scoped_light(field, &scopes) else {
                continue;
            };
            ui.horizontal(|ui| {
                let mut value = light.value;
                let response = ui.add(
                    egui::Slider::new(&mut value, field.range())
                        .clamping(egui::SliderClamping::Edits)
                        .update_while_editing(false)
                        .text(field.name()),
                );
                if response.changed() {
                    self.preview_targeted_setting(
                        &response,
                        Setting::light(field),
                        Value::Number(value),
                        Some(target),
                    );
                }
                if light.mixed {
                    ui.label("Mixed");
                }
                if ui
                    .add_enabled(light.overridden, egui::Button::new("Inherit"))
                    .clicked()
                {
                    self.submit(Command::Setting(SettingCommand::inherit_light(
                        field, target,
                    )));
                }
            });
        }
    }
}

pub(crate) fn copy_appearance(from: &Style, to: &mut Style) {
    to.lights = from.lights;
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

        app.load_text(
            "2\npair\nC 0 0 0\nO 2 0 0\n",
            axmol_io::ImportFormat::Xyz,
            "pair",
        );
        app.run_command("select elem O");
        app.run_command("appearance selection");
        draw(&mut app, Vec::new());
        let shapes = draw(&mut app, Vec::new());
        let window = ctx
            .memory(|memory| memory.area_rect(APPEARANCE_WINDOW_ID))
            .unwrap();
        let start = egui::pos2(window.left() + 45.0, locate(&shapes, "specular").unwrap().y);
        let end = start + egui::vec2(65.0, 0.0);
        let log_start = app.log.len();
        draw(
            &mut app,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        draw(&mut app, vec![egui::Event::PointerMoved(end)]);
        draw(&mut app, vec![button(end, false)]);
        let overrides = &app.mol.as_ref().unwrap().lighting;
        assert_eq!(overrides.len(), 1);
        assert!(overrides[&1][Light::Specular as usize].is_some_and(|value| value > 0.5));
        assert!(app.style.specular.abs() < f32::EPSILON);
        assert_eq!(
            app.log[log_start..]
                .iter()
                .filter(|line| line.starts_with("> set specular ") && line.ends_with(", sele"))
                .count(),
            1
        );
        app.run_command("undo");
        assert!(app.mol.as_ref().unwrap().lighting.is_empty());
    }
}
