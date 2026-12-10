use axmol_app::{
    scalar_color::ScalarField,
    scene::{
        AromaticStyle, BackboneRadialSegments, BackboneSampling, BondAppearance, BondDisplay,
        BondValence, CartoonArrows, CartoonStyle, HelixMode, HelixProfile, LineValenceMode,
        ProjectionMode, PuttyStyle, Representation, RepresentationMaterial, RepresentationStyles,
        WaterDotStyle,
    },
    surface::{GAUSSIAN_ISO_RANGE, GAUSSIAN_SCALE_RANGE, SurfaceDrawMode, SurfaceKind},
};

use crate::{
    AxmolApp, PendingControl, color_input,
    command::{self, Color, Command, Selection},
    object_panel, settings,
};

impl AxmolApp {
    pub(crate) fn log_control(&mut self, response: &egui::Response, command: String) {
        self.log_control_change(&response.ctx, response.id, command, None);
    }

    pub(crate) fn begin_control_change(&mut self, id: egui::Id) {
        if self
            .pending_control
            .as_ref()
            .is_some_and(|pending| pending.id != id)
        {
            self.flush_control_command();
        }
    }

    pub(crate) fn log_control_change(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        command: String,
        patch: Option<object_panel::ScenePatch>,
    ) {
        self.begin_control_change(id);
        if let Some(pending) = &mut self.pending_control {
            pending.command = command;
        } else {
            self.pending_control = Some(PendingControl { id, command, patch });
        }
        if !ctx.input(|input| input.pointer.any_down()) {
            self.flush_control_command();
        }
    }

    pub(crate) fn flush_control_command(&mut self) {
        if let Some(pending) = self.pending_control.take() {
            self.echo_command(&pending.command);
            if let Some(patch) = pending.patch {
                self.record_scene_patch(patch);
            }
        }
    }

    pub(crate) fn resized_panel(ui: &egui::Ui, name: &str) -> Option<egui::Vec2> {
        let id = egui::Id::new(name);
        // egui gives Panel's resize handle its own widget ID. Read its release
        // so automatic layout and command-driven sizing don't echo as mouse edits.
        ui.read_response(id.with("__resize"))
            .filter(egui::Response::drag_stopped)?;
        egui::containers::panel::PanelState::load(ui.ctx(), id).map(|state| state.size())
    }

    pub(crate) fn set_surface_kind(&mut self, kind: SurfaceKind) {
        self.style.surface_kind = kind;
        if !kind.supports_dots() && self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            self.style.surface_draw_mode = SurfaceDrawMode::Solid;
            self.say(format!(
                "surface display: solid ({})",
                kind.name().to_ascii_uppercase()
            ));
        }
        self.invalidate_geometry();
    }

    fn surface_type_control(&mut self, ui: &mut egui::Ui) {
        let mut surface_kind = self.style.surface_kind;
        egui::ComboBox::from_label("Surface type")
            .selected_text(surface_kind.name())
            .show_ui(ui, |ui| {
                for kind in SurfaceKind::ALL {
                    ui.selectable_value(&mut surface_kind, kind, kind.name());
                }
            });
        if surface_kind != self.style.surface_kind {
            self.run_command(&format!("surface_mode {}", surface_kind.name()));
        }
        if surface_kind == SurfaceKind::Gaussian {
            self.setting_slider(
                ui,
                "gaussian_radius_scale",
                self.style.gaussian_radius_scale,
                GAUSSIAN_SCALE_RANGE,
                "Radius scale",
                true,
            );
            self.setting_slider(
                ui,
                "gaussian_isovalue",
                self.style.gaussian_isovalue,
                GAUSSIAN_ISO_RANGE,
                "Isovalue",
                true,
            );
        }
        self.setting_slider(
            ui,
            "surface_spacing",
            self.style.surface_spacing,
            0.25..=1.0,
            "surface_spacing (Å)",
            true,
        );
        let mut draw_mode = self.style.surface_draw_mode;
        egui::ComboBox::from_label("Surface display")
            .selected_text(draw_mode.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Solid, "solid");
                ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Wireframe, "wireframe");
                if self.style.surface_kind.supports_dots() {
                    ui.selectable_value(&mut draw_mode, SurfaceDrawMode::Dots, "dots");
                }
            });
        if draw_mode != self.style.surface_draw_mode {
            self.run_command(&format!("surface_display {}", draw_mode.name()));
        }
        if let Some(rgb) = color_input::color_button(
            ui,
            "Surface color",
            self.style.surface_color.unwrap_or([1.0; 3]),
            self.color_history.entries(),
        ) {
            self.set_color_setting("surface_color", settings::Value::Color(rgb));
        }
        if ui
            .add_enabled(
                self.style.surface_color.is_some()
                    || self.mol.as_ref().is_some_and(|mol| {
                        !mol.surface_fields.is_empty()
                            || mol
                                .property_colors
                                .values()
                                .any(|color| color.surface.is_some())
                    }),
                egui::Button::new("Use inherited colors"),
            )
            .clicked()
        {
            self.set_color_setting("surface_color", settings::Value::Auto);
        }
        let transparency_supported = self.viewport.supports_transparency();
        self.setting_slider(
            ui,
            "surface_opacity",
            self.style.surface_opacity,
            0.0..=1.0,
            "surface_opacity",
            transparency_supported.unwrap_or(true),
        );
        if transparency_supported == Some(false) {
            ui.label("Surface transparency is unavailable on this adapter");
        }
        if self.style.surface_draw_mode == SurfaceDrawMode::Dots {
            self.setting_slider(
                ui,
                "surface_dot_spacing",
                self.style.surface_dot_spacing,
                0.5..=4.0,
                "dot spacing (Å)",
                true,
            );
        }
    }

    fn setting_slider(
        &mut self,
        ui: &mut egui::Ui,
        setting: &str,
        mut value: f32,
        range: std::ops::RangeInclusive<f32>,
        label: &str,
        enabled: bool,
    ) {
        let response = ui.add_enabled(
            enabled,
            egui::Slider::new(&mut value, range)
                .update_while_editing(false)
                .text(label),
        );
        if response.changed() {
            let setting =
                settings::Setting::find(setting).expect("slider has a registered setting");
            self.preview_setting(&response, setting, settings::Value::Number(value));
        }
    }

    pub(crate) fn view_controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("View", |ui| {
            ui.menu_button("Mouse Mode", |ui| self.mouse_mode_options(ui));
            ui.menu_button("Selection", |ui| {
                if ui.button("Select all").clicked() {
                    self.submit(Command::Select(Selection::Expression("all")));
                    ui.close();
                }
                if ui.button("Clear").clicked() {
                    self.submit(Command::Select(Selection::Clear));
                    ui.close();
                }
                if ui.button("Invert").clicked() {
                    self.submit(Command::Select(Selection::Invert));
                    ui.close();
                }
            });
            ui.menu_button("Projection", |ui| {
                for mode in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
                    if ui
                        .selectable_label(self.cam.projection == mode, mode.name())
                        .clicked()
                    {
                        self.submit(Command::Projection(mode));
                    }
                }
            });
        });
    }

    pub(crate) fn representation_visible(&self, kind: Representation) -> bool {
        self.mol.as_ref().map_or_else(
            || self.style.representation(kind),
            |mol| mol.has_representation(&self.style, kind),
        )
    }

    pub(crate) fn set_representation(&mut self, kind: Representation, show: bool) {
        self.run_command(&format!("{} {}", command::show_hide(show), kind.name()));
    }

    pub(crate) fn representation_controls(&mut self, ui: &mut egui::Ui, native: bool) {
        if !native {
            for kind in Representation::ALL {
                let mut visible = self.representation_visible(kind);
                if ui.checkbox(&mut visible, kind.name()).changed() {
                    self.set_representation(kind, visible);
                }
            }
            ui.menu_button("Color by scalar", |ui| {
                for field in ScalarField::ALL {
                    if ui.button(field.label()).clicked() {
                        self.submit(Command::Color(Color::Scalar(field, None)));
                        ui.close();
                    }
                }
            });
        }
        let styles = self.style.representation_styles;
        let object = self.loaded.is_some();
        ui.add_enabled_ui(object, |ui| {
            ui.collapsing("Cartoon", |ui| self.cartoon_controls(ui, styles));
            ui.collapsing("Putty", |ui| self.putty_controls(ui, styles.cartoon.putty));
            ui.collapsing("Backbone quality", |ui| {
                self.backbone_quality_controls(ui, styles.cartoon.sampling);
            });
            ui.collapsing("Bond order", |ui| self.bond_order_controls(ui));
            ui.collapsing("Sticks", |ui| {
                self.setting_slider(
                    ui,
                    "stick_radius",
                    self.style.stick_radius,
                    0.01..=1.5,
                    "Stick radius (Å)",
                    true,
                );
                self.setting_slider(
                    ui,
                    "stick_valence_scale",
                    self.style.bond_appearance.stick_valence_scale,
                    BondAppearance::STICK_SCALE,
                    "Multiple-bond scale",
                    self.style.bond_display.valence != BondValence::Off,
                );
                self.setting_checkbox(ui, "stick_ball", "Ball and stick", styles.stick_ball);
                self.setting_slider(
                    ui,
                    "stick_ball_ratio",
                    styles.stick_ball_ratio,
                    RepresentationStyles::STICK_BALL_RATIO,
                    "Ball radius ratio",
                    styles.stick_ball,
                );
                self.representation_material_controls(
                    ui,
                    styles.stick_material,
                    "stick_color",
                    "stick_transparency",
                );
            });
            ui.collapsing("Lines", |ui| self.line_controls(ui));
            ui.collapsing("Spheres", |ui| {
                self.setting_slider(
                    ui,
                    "sphere_scale",
                    self.style.sphere_scale,
                    0.05..=3.0,
                    "Radius scale",
                    true,
                );
                self.representation_material_controls(
                    ui,
                    styles.sphere_material,
                    "sphere_color",
                    "sphere_transparency",
                );
            });
            ui.collapsing("Water Dots", |ui| self.water_dot_controls(ui));
        });
        ui.collapsing("Surface", |ui| self.surface_type_control(ui));
    }

    fn water_dot_controls(&mut self, ui: &mut egui::Ui) {
        let dots = self.style.water_dot_style;
        self.setting_slider(
            ui,
            "water_dot_radius",
            dots.radius,
            WaterDotStyle::RADIUS,
            "Water dot radius (Å)",
            true,
        );
        self.representation_material_controls(
            ui,
            dots.material,
            "water_dot_color",
            "water_dot_transparency",
        );
    }

    fn bond_order_controls(&mut self, ui: &mut egui::Ui) {
        use settings::Value;
        let display = self.style.bond_display;
        self.setting_choices(
            ui,
            "bond_valence",
            "Multiple bonds",
            Value::Valence(display.valence),
            &[
                ("Offset sticks", Value::Valence(BondValence::Offset)),
                ("Centered sticks", Value::Valence(BondValence::Symmetric)),
                ("Off", Value::Valence(BondValence::Off)),
            ],
        );
        self.setting_choices(
            ui,
            "aromatic_style",
            "Aromatic stroke",
            Value::Aromatic(display.aromatic),
            &[
                ("Dashed", Value::Aromatic(AromaticStyle::Dashed)),
                ("Solid", Value::Aromatic(AromaticStyle::Solid)),
            ],
        );
        self.setting_slider(
            ui,
            "bond_spacing",
            display.spacing,
            BondDisplay::SPACING,
            "Multiple-bond spacing",
            display.valence != BondValence::Off,
        );
    }

    fn line_controls(&mut self, ui: &mut egui::Ui) {
        use settings::Value;
        let display = self.style.bond_appearance;
        self.setting_slider(
            ui,
            "line_width",
            self.style.line_width,
            0.5..=8.0,
            "Line width (px)",
            true,
        );
        self.setting_choices(
            ui,
            "valence_mode",
            "Multiple-bond layout",
            Value::LineValenceMode(display.line_valence_mode),
            &[
                (
                    "Screen spacing",
                    Value::LineValenceMode(LineValenceMode::Screen),
                ),
                (
                    "Centered",
                    Value::LineValenceMode(LineValenceMode::Symmetric),
                ),
                (
                    "Ring inward",
                    Value::LineValenceMode(LineValenceMode::Offset),
                ),
            ],
        );
        self.setting_slider(
            ui,
            "valence_size",
            display.line_valence_size,
            BondAppearance::LINE_SIZE,
            "Multiple-bond half-spacing (Å)",
            display.line_valence_mode != LineValenceMode::Screen
                && self.style.bond_display.valence != BondValence::Off,
        );
        ui.push_id("line_color", |ui| {
            self.representation_color_control(ui, display.line_color, "line_color");
        });
    }

    fn setting_choices(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        label: &str,
        value: settings::Value,
        choices: &[(&str, settings::Value)],
    ) {
        let selected = choices.iter().find(|(_, choice)| *choice == value);
        egui::ComboBox::new(name, label)
            .selected_text(selected.map_or("", |(text, _)| text))
            .show_ui(ui, |ui| {
                for &(text, choice) in choices {
                    if ui.selectable_label(value == choice, text).clicked() && choice != value {
                        let setting = settings::Setting::find(name).expect("registered choice");
                        self.submit(Command::Setting(settings::SettingCommand::set(
                            setting, choice,
                        )));
                    }
                }
            });
    }

    fn cartoon_trace_control(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Trace style", |ui| {
            for (label, selection) in [("Active object", None), ("Current selection", Some("sele"))]
            {
                ui.menu_button(label, |ui| {
                    for (label, dashed) in [("Automatic", false), ("Dashed", true)] {
                        if ui.button(label).clicked() {
                            self.submit(Command::CartoonMode { dashed, selection });
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    fn backbone_quality_controls(&mut self, ui: &mut egui::Ui, sampling: BackboneSampling) {
        use settings::Value;
        let mut samples = sampling.longitudinal;
        let response = ui.add(
            egui::Slider::new(&mut samples, BackboneSampling::LONGITUDINAL)
                .step_by(2.0)
                .update_while_editing(false)
                .text("Samples per Cα interval"),
        );
        if response.changed() {
            let setting =
                settings::Setting::find("cartoon_sampling").expect("registered sampling setting");
            self.preview_setting(&response, setting, Value::BackboneLongitudinal(samples));
        }
        self.setting_choices(
            ui,
            "cartoon_radial_segments",
            "Radial segments",
            Value::BackboneRadial(sampling.radial),
            &[
                ("8", Value::BackboneRadial(BackboneRadialSegments::Eight)),
                ("16", Value::BackboneRadial(BackboneRadialSegments::Sixteen)),
            ],
        );
    }

    fn putty_controls(&mut self, ui: &mut egui::Ui, style: PuttyStyle) {
        use settings::Value;
        self.setting_choices(
            ui,
            "cartoon_putty_attribute",
            "Radius by",
            Value::PuttyAttribute(style.attribute),
            &ScalarField::ALL.map(|field| (field.label(), Value::PuttyAttribute(field))),
        );
        let mut range = style.radius_range;
        let setting =
            settings::Setting::find("cartoon_putty_radius_range").expect("registered Putty range");
        for (i, label) in ["Minimum radius (Å)", "Maximum radius (Å)"]
            .into_iter()
            .enumerate()
        {
            let bounds = if i == 0 {
                *PuttyStyle::RADIUS.start()..=range[1]
            } else {
                range[0]..=*PuttyStyle::RADIUS.end()
            };
            let response = ui.add(
                egui::Slider::new(&mut range[i], bounds)
                    .update_while_editing(false)
                    .text(label),
            );
            if response.changed() {
                self.preview_setting(&response, setting, Value::PuttyRadiusRange(range));
            }
        }
        self.setting_slider(
            ui,
            "cartoon_putty_power",
            style.power,
            PuttyStyle::POWER,
            "Mapping exponent",
            true,
        );
    }

    fn cartoon_controls(&mut self, ui: &mut egui::Ui, styles: RepresentationStyles) {
        use settings::Value;

        let cartoon = styles.cartoon;
        self.cartoon_trace_control(ui);
        self.setting_choices(
            ui,
            "cartoon_cylindrical_helices",
            "Helix style",
            Value::HelixMode(cartoon.helix_cylinder.mode),
            &[
                ("Ribbon", Value::HelixMode(HelixMode::Ribbon)),
                ("Curved cylinder", Value::HelixMode(HelixMode::Curved)),
                ("Straight cylinder", Value::HelixMode(HelixMode::Straight)),
            ],
        );
        let ribbon = cartoon.helix_cylinder.mode == HelixMode::Ribbon;
        ui.add_enabled_ui(ribbon, |ui| {
            self.setting_choices(
                ui,
                "cartoon_helix_profile",
                "Ribbon cross-section",
                Value::HelixProfile(cartoon.helix_profile),
                &[
                    ("Oval", Value::HelixProfile(HelixProfile::Oval)),
                    ("Rectangle", Value::HelixProfile(HelixProfile::Rectangle)),
                    ("Rounded", Value::HelixProfile(HelixProfile::Rounded)),
                    ("Dumbbell", Value::HelixProfile(HelixProfile::Dumbbell)),
                ],
            );
        });
        self.setting_slider(
            ui,
            "cartoon_helix_radius",
            cartoon.helix_cylinder.radius,
            RepresentationStyles::CARTOON_SIZE,
            "Cylinder radius (Å)",
            !ribbon,
        );
        for (name, value, label) in [
            (
                "cartoon_oval_length",
                cartoon.oval_length,
                "Helix half-width (Å)",
            ),
            (
                "cartoon_oval_width",
                cartoon.oval_width,
                "Helix half-thickness (Å)",
            ),
            (
                "cartoon_rect_length",
                cartoon.rect_length,
                "Strand half-width (Å)",
            ),
            (
                "cartoon_rect_width",
                cartoon.rect_width,
                "Strand half-thickness (Å)",
            ),
            (
                "cartoon_loop_radius",
                cartoon.loop_radius,
                "Loop radius (Å)",
            ),
        ] {
            self.setting_slider(
                ui,
                name,
                value,
                RepresentationStyles::CARTOON_SIZE,
                label,
                ribbon || !name.starts_with("cartoon_oval_"),
            );
        }
        for (name, label, value) in [
            (
                "cartoon_round_helices",
                "Round helices",
                cartoon.round_helices,
            ),
            ("cartoon_flat_sheets", "Flat sheets", cartoon.flat_sheets),
            (
                "cartoon_rectangular_sheets",
                "Rectangular sheets",
                cartoon.rectangular_sheets,
            ),
        ] {
            ui.add_enabled_ui(ribbon || name != "cartoon_round_helices", |ui| {
                self.setting_checkbox(ui, name, label, value);
            });
        }
        self.cartoon_arrow_controls(ui, cartoon, ribbon);
        self.representation_material_controls(
            ui,
            styles.cartoon_material,
            "cartoon_color",
            "cartoon_transparency",
        );
    }

    fn cartoon_arrow_controls(&mut self, ui: &mut egui::Ui, cartoon: CartoonStyle, ribbon: bool) {
        self.setting_checkbox(
            ui,
            "cartoon_fancy_sheets",
            "Strand arrowheads",
            cartoon.fancy_sheets,
        );
        ui.add_enabled_ui(ribbon, |ui| {
            self.setting_checkbox(
                ui,
                "cartoon_helix_arrows",
                "Helix arrowheads",
                cartoon.arrowheads.helices,
            );
        });
        let enabled = cartoon.fancy_sheets || (ribbon && cartoon.arrowheads.helices);
        self.setting_slider(
            ui,
            "cartoon_arrow_width",
            cartoon.arrowheads.width,
            CartoonArrows::WIDTH,
            "Arrow width multiplier",
            enabled,
        );
        self.setting_slider(
            ui,
            "cartoon_arrow_length",
            cartoon.arrowheads.length,
            CartoonArrows::LENGTH,
            "Arrow length multiplier",
            enabled,
        );
    }

    fn setting_checkbox(&mut self, ui: &mut egui::Ui, name: &str, label: &str, mut value: bool) {
        if ui.checkbox(&mut value, label).changed() {
            let setting = settings::Setting::find(name).expect("checkbox has a registered setting");
            self.submit(Command::Setting(settings::SettingCommand::set(
                setting,
                settings::Value::Bool(value),
            )));
        }
    }

    fn representation_material_controls(
        &mut self,
        ui: &mut egui::Ui,
        material: RepresentationMaterial,
        color_setting: &str,
        transparency_setting: &str,
    ) {
        ui.push_id(color_setting, |ui| {
            self.representation_color_control(ui, material.color, color_setting);
            self.setting_slider(
                ui,
                transparency_setting,
                material.transparency,
                0.0..=1.0,
                "Transparency",
                self.viewport.supports_transparency() == Some(true),
            );
        });
    }

    fn representation_color_control(
        &mut self,
        ui: &mut egui::Ui,
        color: Option<[f32; 3]>,
        setting: &str,
    ) {
        if let Some(rgb) = color_input::color_button(
            ui,
            "Color",
            color.unwrap_or([1.0; 3]),
            self.color_history.entries(),
        ) {
            self.set_color_setting(setting, settings::Value::Color(rgb));
        }
        if ui
            .add_enabled(color.is_some(), egui::Button::new("Use atom colors"))
            .clicked()
        {
            self.set_color_setting(setting, settings::Value::Auto);
        }
    }
}
