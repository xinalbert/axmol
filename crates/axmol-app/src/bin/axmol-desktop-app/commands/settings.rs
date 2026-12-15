//! Desktop setting definitions, command arguments and reversible changes.

use std::{
    fmt::{self, Write as _},
    ops::RangeInclusive,
};

use crate::{
    AxmolApp,
    appearance::{Appearance, Light, Lighting},
    command::{Command, SceneTarget, rgb_text},
    object_panel::ScenePatch,
    object_tree::{LabelStyle, NodeId},
    playback::{PlaybackRate, RateSetting},
    scalar_color::ScalarField,
    scene::RepresentationStyles,
    scene::{
        AromaticStyle, BackboneRadialSegments, BackboneSampling, BondAppearance, BondDisplay,
        BondValence, Camera, CartoonArrows, HelixMode, HelixProfile, LineValenceMode,
        ProjectionMode, PuttyStyle, Style, WaterDotStyle,
    },
    surface::{GAUSSIAN_ISO_RANGE, GAUSSIAN_SCALE_RANGE},
};

enum Property {
    Number {
        read: fn(&Style) -> f32,
        write: fn(&mut Style, f32),
        range: RangeInclusive<f32>,
    },
    Toggle {
        read: fn(&Style) -> bool,
        write: fn(&mut Style, bool),
    },
    MaterialColor {
        read: fn(&Style) -> Option<[f32; 3]>,
        write: fn(&mut Style, Option<[f32; 3]>),
    },
    Light(Light),
    Fov,
    Orthoscopic,
    Background,
    Playback(RateSetting),
    SurfaceColor,
    Transparency,
    LabelColor,
    LabelSize,
    BondValence,
    LineValenceMode,
    HelixMode,
    HelixProfile,
    PuttyAttribute,
    PuttyRadiusRange,
    BackboneLongitudinal,
    BackboneRadial,
    Aromatic,
}

pub(crate) struct Setting {
    pub(crate) name: &'static str,
    property: Property,
    description: &'static str,
    example: &'static str,
}

macro_rules! number {
    ($($field:ident).+, $range:expr, $description:literal, $example:literal) => {
        number!(stringify!($($field).+), $($field).+, $range, $description, $example)
    };
    ($name:expr, $($field:ident).+, $range:expr, $description:literal, $example:literal) => {
        Setting {
            name: $name,
            property: Property::Number {
                read: |style| style.$($field).+,
                write: |style, value| style.$($field).+ = value,
                range: $range,
            },
            description: $description,
            example: $example,
        }
    };
}

macro_rules! toggle {
    ($name:literal, $($field:ident).+, $description:literal, $example:literal) => {
        Setting {
            name: $name,
            property: Property::Toggle {
                read: |style| style.representation_styles.$($field).+,
                write: |style, value| style.representation_styles.$($field).+ = value,
            },
            description: $description,
            example: $example,
        }
    };
}

macro_rules! material_color {
    ($name:literal, $($material:ident).+, $description:literal, $example:literal) => {
        Setting {
            name: $name,
            property: Property::MaterialColor {
                read: |style| style.$($material).+.color,
                write: |style, value| style.$($material).+.color = value,
            },
            description: $description,
            example: $example,
        }
    };
}

macro_rules! light {
    ($field:ident, $description:literal, $example:literal) => {
        Setting {
            name: Light::$field.name(),
            property: Property::Light(Light::$field),
            description: $description,
            example: $example,
        }
    };
}

pub(crate) static SETTINGS: &[Setting] = &[
    Setting {
        name: "movie_fps",
        property: Property::Playback(RateSetting::Fps),
        description: "Target coordinate frames per wall-clock second. Positive values accept fractions; negative means full speed; 0 uses movie_delay. Applies during playback. This is not measured rendering Hz or simulation time.",
        example: "set movie_fps, 29.97",
    },
    Setting {
        name: "movie_delay",
        property: Property::Playback(RateSetting::Delay),
        description: "Target milliseconds per frame when movie_fps is 0. Nonpositive values mean full speed. Positive movie_fps overrides this setting.",
        example: "set movie_delay, 100",
    },
    Setting {
        name: "orthoscopic",
        property: Property::Orthoscopic,
        description: "Use orthographic projection. 0 selects perspective, 1 selects orthographic.",
        example: "set orthoscopic",
    },
    Setting {
        name: "fov",
        property: Property::Fov,
        description: "Vertical camera field of view in degrees. Values are clamped to 1..=120.",
        example: "set fov, 35",
    },
    Setting {
        name: "bg_rgb",
        property: Property::Background,
        description: "Preview background. Accepts a named color, HEX, rgb(R,G,B) in 0..255, or legacy RGB in 0..=1. Molecular PNGs keep a transparent background.",
        example: "set bg_rgb, slate",
    },
    number!(
        "light_x",
        lights.x,
        -2.0..=2.0,
        "Key direction, positive towards screen right.",
        "set light_x, -0.7"
    ),
    number!(
        "light_y",
        lights.y,
        -2.0..=2.0,
        "Key direction, positive towards screen top.",
        "set light_y, 0.8"
    ),
    number!(
        "light_key",
        lights.key,
        0.0..=2.0,
        "Main light multiplier.",
        "set light_key, 1"
    ),
    number!(
        "light_fill",
        lights.fill,
        0.0..=2.0,
        "Additional diffuse fill from lower left.",
        "set light_fill, 0.35"
    ),
    number!(
        "light_rim",
        lights.rim,
        0.0..=2.0,
        "Backlight from upper left.",
        "set light_rim, 0.7"
    ),
    light!(Ambient, "Ambient light intensity.", "set ambient, 0.65"),
    light!(Direct, "Direct light intensity.", "set direct, 0.35"),
    light!(Reflect, "Fill light intensity.", "set reflect, 0.45"),
    light!(
        Specular,
        "Specular highlight strength.",
        "set specular, 0.15"
    ),
    light!(
        Shininess,
        "Specular exponent, clamped to a minimum of 0.",
        "set shininess, 32"
    ),
    number!(
        line_width,
        f32::MIN_POSITIVE..=f32::MAX,
        "Line width in viewport pixels.",
        "set line_width, 3"
    ),
    Setting {
        name: "line_color",
        property: Property::MaterialColor {
            read: |style| style.bond_appearance.line_color,
            write: |style, value| style.bond_appearance.line_color = value,
        },
        description: "Uniform line color. auto restores atom colors.",
        example: "set line_color, cyan, ligand",
    },
    Setting {
        name: "valence_mode",
        property: Property::LineValenceMode,
        description: "Lines multiple-bond layout. auto uses screen spacing, 0 centers double bonds, 1 offsets the secondary stroke inside rings.",
        example: "set valence_mode, 1, ligand",
    },
    number!(
        "valence_size",
        bond_appearance.line_valence_size,
        BondAppearance::LINE_SIZE,
        "Line valence half-spacing in Å when valence_mode is 0 or 1.",
        "set valence_size, 0.1, ligand"
    ),
    number!(
        stick_radius,
        f32::MIN_POSITIVE..=f32::MAX,
        "Stick radius in Å.",
        "set stick_radius, 0.22, ligand"
    ),
    number!(
        "stick_valence_scale",
        bond_appearance.stick_valence_scale,
        BondAppearance::STICK_SCALE,
        "Scale the thickness and displacement of multiple-bond sticks.",
        "set stick_valence_scale, 1.2, ligand"
    ),
    number!(
        sphere_scale,
        f32::MIN_POSITIVE..=f32::MAX,
        "Multiplier for atom sphere radii.",
        "set sphere_scale, 0.5, #2"
    ),
    number!(
        "stick_ball_ratio",
        representation_styles.stick_ball_ratio,
        RepresentationStyles::STICK_BALL_RATIO,
        "Ball radius as a multiple of stick radius.",
        "set stick_ball_ratio, 1.6"
    ),
    number!(
        "cartoon_oval_length",
        representation_styles.cartoon.oval_length,
        RepresentationStyles::CARTOON_SIZE,
        "Helix cross-section half-width in Å.",
        "set cartoon_oval_length, 1.1"
    ),
    number!(
        "cartoon_oval_width",
        representation_styles.cartoon.oval_width,
        RepresentationStyles::CARTOON_SIZE,
        "Helix cross-section half-thickness in Å.",
        "set cartoon_oval_width, 0.25"
    ),
    number!(
        "cartoon_rect_length",
        representation_styles.cartoon.rect_length,
        RepresentationStyles::CARTOON_SIZE,
        "Strand cross-section half-width in Å.",
        "set cartoon_rect_length, 0.95"
    ),
    number!(
        "cartoon_rect_width",
        representation_styles.cartoon.rect_width,
        RepresentationStyles::CARTOON_SIZE,
        "Strand cross-section half-thickness in Å.",
        "set cartoon_rect_width, 0.18"
    ),
    number!(
        "cartoon_loop_radius",
        representation_styles.cartoon.loop_radius,
        RepresentationStyles::CARTOON_SIZE,
        "Protein loop radius in Å.",
        "set cartoon_loop_radius, 0.18"
    ),
    toggle!(
        "stick_ball",
        stick_ball,
        "Show sticks with adjustable balls at atom centers.",
        "set stick_ball, on"
    ),
    Setting {
        name: "cartoon_cylindrical_helices",
        property: Property::HelixMode,
        description: "Helix geometry. 0 uses a ribbon, 1 a curved cylinder, and 2 a straight cylinder.",
        example: "set cartoon_cylindrical_helices, 1",
    },
    Setting {
        name: "cartoon_helix_profile",
        property: Property::HelixProfile,
        description: "Ribbon helix cross-section: oval, rectangle, rounded, or dumbbell.",
        example: "set cartoon_helix_profile, dumbbell",
    },
    number!(
        "cartoon_helix_radius",
        representation_styles.cartoon.helix_cylinder.radius,
        RepresentationStyles::CARTOON_SIZE,
        "Radius of cylindrical cartoon helices in Å.",
        "set cartoon_helix_radius, 2.25"
    ),
    toggle!(
        "cartoon_round_helices",
        cartoon.round_helices,
        "Orient helical ribbons around the local helix axis.",
        "set cartoon_round_helices, on"
    ),
    toggle!(
        "cartoon_flat_sheets",
        cartoon.flat_sheets,
        "Smooth the centerline inside each strand.",
        "set cartoon_flat_sheets, on"
    ),
    toggle!(
        "cartoon_rectangular_sheets",
        cartoon.rectangular_sheets,
        "Use a rectangular cross-section for strands.",
        "set cartoon_rectangular_sheets, on"
    ),
    toggle!(
        "cartoon_fancy_sheets",
        cartoon.fancy_sheets,
        "Draw arrowheads at strand ends.",
        "set cartoon_fancy_sheets, on"
    ),
    toggle!(
        "cartoon_helix_arrows",
        cartoon.arrowheads.helices,
        "Draw arrowheads at ribbon helix ends.",
        "set cartoon_helix_arrows, on"
    ),
    number!(
        "cartoon_arrow_width",
        representation_styles.cartoon.arrowheads.width,
        CartoonArrows::WIDTH,
        "Width multiplier of the arrowhead shoulder for strands and ribbon helices.",
        "set cartoon_arrow_width, 1.4"
    ),
    number!(
        "cartoon_arrow_length",
        representation_styles.cartoon.arrowheads.length,
        CartoonArrows::LENGTH,
        "Length multiplier of the arrowhead taper for strands and ribbon helices.",
        "set cartoon_arrow_length, 1.5"
    ),
    Setting {
        name: "cartoon_putty_attribute",
        property: Property::PuttyAttribute,
        description: "Cα property used for Putty radius: b_factor, occupancy, or partial_charge.",
        example: "set cartoon_putty_attribute, occupancy",
    },
    Setting {
        name: "cartoon_putty_radius_range",
        property: Property::PuttyRadiusRange,
        description: "Minimum and maximum Putty radii in Å, as MIN:MAX. Each is 0.01 to 5 Å.",
        example: "set cartoon_putty_radius_range, 0.25:0.9",
    },
    number!(
        "cartoon_putty_power",
        representation_styles.cartoon.putty.power,
        PuttyStyle::POWER,
        "Exponent applied to the normalized Putty property. 1 is linear.",
        "set cartoon_putty_power, 2"
    ),
    Setting {
        name: "cartoon_sampling",
        property: Property::BackboneLongitudinal,
        description: "Protein backbone spans per Cα interval. Even values from 4 to 24.",
        example: "set cartoon_sampling, 12",
    },
    Setting {
        name: "cartoon_radial_segments",
        property: Property::BackboneRadial,
        description: "Number of edges for round and oval protein backbone cross-sections: 8 or 16.",
        example: "set cartoon_radial_segments, 16",
    },
    material_color!(
        "stick_color",
        representation_styles.stick_material,
        "Object-wide stick color. Use auto for inherited atom colors. Use color_sticks for per-atom overrides.",
        "set stick_color, cyan"
    ),
    number!(
        "stick_transparency",
        representation_styles.stick_material.transparency,
        0.0..=1.0,
        "Stick transparency, from opaque (0) to invisible (1).",
        "set stick_transparency, 0.4"
    ),
    material_color!(
        "sphere_color",
        representation_styles.sphere_material,
        "Uniform sphere color. Use auto for the existing atom or residue color.",
        "set sphere_color, cyan"
    ),
    number!(
        "sphere_transparency",
        representation_styles.sphere_material.transparency,
        0.0..=1.0,
        "Sphere transparency, from opaque (0) to invisible (1).",
        "set sphere_transparency, 0.4"
    ),
    material_color!(
        "cartoon_color",
        representation_styles.cartoon_material,
        "Uniform cartoon color. Use auto for the existing atom or residue color.",
        "set cartoon_color, cyan"
    ),
    number!(
        "water_dot_radius",
        water_dot_style.radius,
        WaterDotStyle::RADIUS,
        "Water dot radius in Å. The default is 0.20 Å.",
        "set water_dot_radius, 0.35"
    ),
    material_color!(
        "water_dot_color",
        water_dot_style.material,
        "Uniform water dot color. Use auto to inherit atom colors.",
        "set water_dot_color, cyan"
    ),
    number!(
        "water_dot_transparency",
        water_dot_style.material.transparency,
        0.0..=1.0,
        "Water dot transparency, from opaque (0) to invisible (1).",
        "set water_dot_transparency, 0.4"
    ),
    number!(
        "cartoon_transparency",
        representation_styles.cartoon_material.transparency,
        0.0..=1.0,
        "Cartoon transparency, from opaque (0) to invisible (1).",
        "set cartoon_transparency, 0.4"
    ),
    number!(
        surface_spacing,
        0.25..=1.0,
        "Surface sampling spacing in Å.",
        "set surface_spacing, 0.5"
    ),
    number!(
        surface_dot_spacing,
        0.5..=4.0,
        "Surface dot spacing in Å.",
        "set surface_dot_spacing, 2"
    ),
    number!(
        gaussian_radius_scale,
        GAUSSIAN_SCALE_RANGE,
        "Gaussian surface radius scale.",
        "set gaussian_radius_scale, 0.7"
    ),
    number!(
        gaussian_isovalue,
        GAUSSIAN_ISO_RANGE,
        "Gaussian surface isovalue.",
        "set gaussian_isovalue, 0.3"
    ),
    number!(
        surface_opacity,
        0.0..=1.0,
        "Opacity of a molecular surface, from transparent (0) to opaque (1).",
        "set surface_opacity, 0.8, ligand"
    ),
    Setting {
        name: "transparency",
        property: Property::Transparency,
        description: "Molecular surface transparency, 0..=1. Equivalent to 1 minus surface_opacity.",
        example: "set transparency, 0.25, ligand",
    },
    Setting {
        name: "surface_color",
        property: Property::SurfaceColor,
        description: "Uniform surface color replaces property coloring on the surface. Accepts a named color, HEX, rgb(R,G,B) in 0..255, or linear RGB in 0..1. auto restores inherited surface colors.",
        example: "set surface_color, white, ligand",
    },
    Setting {
        name: "label_color",
        property: Property::LabelColor,
        description: "Object and atom label text color. Accepts a named color, HEX, rgb(R,G,B) in 0..255, or linear RGB in 0..1.",
        example: "set label_color, cyan, ligand",
    },
    Setting {
        name: "label_size",
        property: Property::LabelSize,
        description: "Label text size in viewport points, 6..=32, or auto for the default size.",
        example: "set label_size, 18, ligand",
    },
    Setting {
        name: "bond_valence",
        property: Property::BondValence,
        description: "Multiple-bond display. offset, symmetric, or off.",
        example: "set bond_valence, symmetric, ligand",
    },
    Setting {
        name: "valence",
        property: Property::BondValence,
        description: "Alias for bond_valence. 1 enables offset valence and 0 draws one stroke per covalent bond.",
        example: "set valence, 1, ligand",
    },
    Setting {
        name: "aromatic_style",
        property: Property::Aromatic,
        description: "Secondary aromatic stroke. dashed or solid.",
        example: "set aromatic_style, solid",
    },
    Setting {
        name: "bond_spacing",
        property: Property::Number {
            read: |style| style.bond_display.spacing,
            write: |style, value| style.bond_display.spacing = value,
            range: BondDisplay::SPACING,
        },
        description: "Multiplier for the spacing of multiple-bond strokes.",
        example: "set bond_spacing, 1.5",
    },
    number!(
        power,
        -f32::MAX..=f32::MAX,
        "Legacy session parameter. The current renderer does not use it.",
        "get power"
    ),
];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Value {
    Number(f32),
    Bool(bool),
    Color([f32; 3]),
    Auto,
    Valence(BondValence),
    LineValenceMode(LineValenceMode),
    HelixMode(HelixMode),
    HelixProfile(HelixProfile),
    PuttyAttribute(ScalarField),
    PuttyRadiusRange([f32; 2]),
    BackboneLongitudinal(u16),
    BackboneRadial(BackboneRadialSegments),
    Aromatic(AromaticStyle),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Number(value) => write!(f, "{value}"),
            Self::Bool(on) => write!(f, "{}", u8::from(on)),
            Self::Color(rgb) => f.write_str(&rgb_text(rgb)),
            Self::Auto => f.write_str("auto"),
            Self::Valence(mode) => f.write_str(match mode {
                BondValence::Offset => "offset",
                BondValence::Symmetric => "symmetric",
                BondValence::Off => "off",
            }),
            Self::LineValenceMode(mode) => f.write_str(match mode {
                LineValenceMode::Screen => "auto",
                LineValenceMode::Symmetric => "0",
                LineValenceMode::Offset => "1",
            }),
            Self::HelixMode(mode) => f.write_str(match mode {
                HelixMode::Ribbon => "0",
                HelixMode::Curved => "1",
                HelixMode::Straight => "2",
            }),
            Self::HelixProfile(profile) => f.write_str(match profile {
                HelixProfile::Oval => "oval",
                HelixProfile::Rectangle => "rectangle",
                HelixProfile::Rounded => "rounded",
                HelixProfile::Dumbbell => "dumbbell",
            }),
            Self::PuttyAttribute(attribute) => f.write_str(attribute.name()),
            Self::PuttyRadiusRange([min, max]) => write!(f, "{min}:{max}"),
            Self::BackboneLongitudinal(samples) => write!(f, "{samples}"),
            Self::BackboneRadial(segments) => f.write_str(match segments {
                BackboneRadialSegments::Eight => "8",
                BackboneRadialSegments::Sixteen => "16",
            }),
            Self::Aromatic(mode) => f.write_str(match mode {
                AromaticStyle::Dashed => "dashed",
                AromaticStyle::Solid => "solid",
            }),
        }
    }
}

fn putty_attribute(input: &str) -> Result<ScalarField, String> {
    let input = if input.eq_ignore_ascii_case("bfactor") {
        "b_factor"
    } else {
        input
    };
    ScalarField::ALL
        .into_iter()
        .find(|field| field.name().eq_ignore_ascii_case(input))
        .ok_or_else(|| "expected b_factor, occupancy, or partial_charge".into())
}

fn putty_radius_range(input: &str) -> Result<[f32; 2], String> {
    let parse = || {
        let (min, max) = input.split_once(':')?;
        let min = min.trim().parse::<f32>().ok()?;
        let max = max.trim().parse::<f32>().ok()?;
        (PuttyStyle::RADIUS.contains(&min) && PuttyStyle::RADIUS.contains(&max) && min <= max)
            .then_some([min, max])
    };
    parse().ok_or_else(|| "expected MIN:MAX with 0.01 Å <= MIN <= MAX <= 5 Å".into())
}

fn backbone_longitudinal(input: &str) -> Result<Value, String> {
    input
        .parse::<u16>()
        .ok()
        .filter(|&value| BackboneSampling::valid_longitudinal(value))
        .map(Value::BackboneLongitudinal)
        .ok_or_else(|| "expected an even number of samples from 4 to 24".into())
}

fn backbone_radial(input: &str) -> Result<Value, String> {
    Ok(Value::BackboneRadial(match input {
        "8" => BackboneRadialSegments::Eight,
        "16" => BackboneRadialSegments::Sixteen,
        _ => return Err("expected 8 or 16 radial segments".into()),
    }))
}

impl Setting {
    pub(crate) fn find(name: &str) -> Option<&'static Self> {
        SETTINGS
            .iter()
            .find(|setting| setting.name.eq_ignore_ascii_case(name))
    }

    pub(crate) fn light(field: Light) -> &'static Self {
        Self::find(field.name()).expect("all light fields have a setting")
    }

    pub(crate) fn values(&self) -> &'static [&'static str] {
        match self.property {
            Property::Orthoscopic | Property::Toggle { .. } => {
                &["0", "1", "off", "on", "false", "true"]
            }
            Property::BondValence => &["offset", "symmetric", "off", "0", "1"],
            Property::LineValenceMode => &["auto", "0", "1"],
            Property::HelixMode => &["0", "1", "2"],
            Property::HelixProfile => &["oval", "rectangle", "rounded", "dumbbell"],
            Property::PuttyAttribute => &["b_factor", "occupancy", "partial_charge"],
            Property::BackboneLongitudinal => &[
                "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24",
            ],
            Property::BackboneRadial => &["8", "16"],
            Property::Aromatic => &["dashed", "solid"],
            Property::SurfaceColor | Property::MaterialColor { .. } | Property::LabelSize => {
                &["auto"]
            }
            _ => &[],
        }
    }

    pub(crate) fn takes_color(&self) -> bool {
        matches!(
            self.property,
            Property::Background
                | Property::SurfaceColor
                | Property::MaterialColor { .. }
                | Property::LabelColor
        )
    }

    pub(crate) fn is_viewport(&self) -> bool {
        self.name.starts_with("light_")
            || matches!(
                self.property,
                Property::Fov
                    | Property::Orthoscopic
                    | Property::Light(_)
                    | Property::Background
                    | Property::Playback(_)
            )
    }

    pub(crate) fn takes_target(&self) -> bool {
        !self.is_viewport() || self.takes_selection()
    }

    pub(crate) fn takes_selection(&self) -> bool {
        matches!(self.property, Property::Light(_) | Property::SurfaceColor)
    }

    fn needs_object(&self) -> bool {
        matches!(
            self.property,
            Property::SurfaceColor
                | Property::MaterialColor { .. }
                | Property::LabelColor
                | Property::LabelSize
        ) || self.affects_cartoon_geometry()
            || self.name.starts_with("stick_ball")
            || self.name == "cartoon_radial_segments"
            || self.name == "water_dot_radius"
            || self.is_representation_transparency()
    }

    fn affects_cartoon_geometry(&self) -> bool {
        self.name.starts_with("cartoon_")
            && !matches!(
                self.name,
                "cartoon_color" | "cartoon_transparency" | "cartoon_radial_segments"
            )
    }

    fn is_representation_transparency(&self) -> bool {
        matches!(
            self.name,
            "stick_transparency"
                | "sphere_transparency"
                | "cartoon_transparency"
                | "water_dot_transparency"
        )
    }

    fn parse_value(&self, input: &str) -> Result<Value, String> {
        let number = || {
            input
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or("expected a finite number")
        };
        let bounded = |range: &RangeInclusive<f32>| {
            let value = number().map_err(str::to_owned)?;
            if range.contains(&value) {
                Ok(Value::Number(value))
            } else {
                Err(format!("expected {range:?}"))
            }
        };
        match &self.property {
            Property::Number { range, .. }
                if range.start().to_bits() == f32::MIN_POSITIVE.to_bits() =>
            {
                number()
                    .ok()
                    .filter(|n| range.contains(n))
                    .map(Value::Number)
                    .ok_or_else(|| "expected a positive finite number".into())
            }
            Property::Number { range, .. } => bounded(range),
            Property::Fov => Ok(Value::Number(number()?.clamp(1.0, 120.0))),
            Property::Light(Light::Shininess) => Ok(Value::Number(number()?.max(0.0))),
            Property::Playback(_) | Property::Light(_) => Ok(Value::Number(number()?)),
            Property::Transparency => bounded(&(0.0..=1.0)),
            Property::LabelSize | Property::SurfaceColor | Property::MaterialColor { .. }
                if input.eq_ignore_ascii_case("auto") =>
            {
                Ok(Value::Auto)
            }
            Property::LabelSize => bounded(&LabelStyle::SIZE_RANGE),
            Property::Background => match Appearance::background(input) {
                Ok(Appearance::Background(rgb)) => Ok(Value::Color(rgb)),
                Err(error) => Err(error),
                _ => Err("expected a background color".into()),
            },
            Property::SurfaceColor | Property::MaterialColor { .. } | Property::LabelColor => {
                crate::color_input::parse(input).map(Value::Color)
            }
            Property::Orthoscopic | Property::Toggle { .. } => {
                match input.to_ascii_lowercase().as_str() {
                    "1" | "true" | "on" | "yes" => Ok(Value::Bool(true)),
                    "0" | "false" | "off" | "no" => Ok(Value::Bool(false)),
                    _ => Err("expected 0 or 1, off or on, false or true".into()),
                }
            }
            Property::BondValence => {
                Ok(Value::Valence(match input.to_ascii_lowercase().as_str() {
                    "1" | "on" | "offset" => BondValence::Offset,
                    "symmetric" => BondValence::Symmetric,
                    "0" | "off" => BondValence::Off,
                    _ => return Err("expected offset, symmetric, or off".into()),
                }))
            }
            Property::LineValenceMode => Ok(Value::LineValenceMode(
                match input.to_ascii_lowercase().as_str() {
                    "auto" => LineValenceMode::Screen,
                    "0" | "symmetric" => LineValenceMode::Symmetric,
                    "1" | "offset" => LineValenceMode::Offset,
                    _ => return Err("expected auto, 0 (symmetric), or 1 (offset)".into()),
                },
            )),
            Property::HelixMode => Ok(Value::HelixMode(
                match input.to_ascii_lowercase().as_str() {
                    "0" | "off" | "ribbon" => HelixMode::Ribbon,
                    "1" | "on" | "curved" => HelixMode::Curved,
                    "2" | "straight" => HelixMode::Straight,
                    _ => return Err("expected 0 (ribbon), 1 (curved), or 2 (straight)".into()),
                },
            )),
            Property::HelixProfile => Ok(Value::HelixProfile(
                match input.to_ascii_lowercase().as_str() {
                    "oval" => HelixProfile::Oval,
                    "rectangle" => HelixProfile::Rectangle,
                    "rounded" => HelixProfile::Rounded,
                    "dumbbell" | "barbell" => HelixProfile::Dumbbell,
                    _ => return Err("expected oval, rectangle, rounded, or dumbbell".into()),
                },
            )),
            Property::PuttyAttribute => putty_attribute(input).map(Value::PuttyAttribute),
            Property::PuttyRadiusRange => putty_radius_range(input).map(Value::PuttyRadiusRange),
            Property::BackboneLongitudinal => backbone_longitudinal(input),
            Property::BackboneRadial => backbone_radial(input),
            Property::Aromatic => Ok(Value::Aromatic(match input.to_ascii_lowercase().as_str() {
                "dashed" => AromaticStyle::Dashed,
                "solid" => AromaticStyle::Solid,
                _ => return Err("expected dashed or solid".into()),
            })),
        }
    }

    fn default_value(&self) -> Value {
        let mut style = Style::default();
        Lighting::Soft.apply(&mut style);
        self.read(
            &Camera::default(),
            &style,
            LabelStyle::default(),
            PlaybackRate::default(),
        )
    }

    fn read(
        &self,
        camera: &Camera,
        style: &Style,
        labels: LabelStyle,
        rate: PlaybackRate,
    ) -> Value {
        match self.property {
            Property::Playback(setting) => Value::Number(rate.value(setting)),
            Property::Number { read, .. } => Value::Number(read(style)),
            Property::Toggle { read, .. } => Value::Bool(read(style)),
            Property::MaterialColor { read, .. } => read(style).map_or(Value::Auto, Value::Color),
            Property::Light(field) => Value::Number(field.value(style)),
            Property::Fov => Value::Number(camera.fov_deg),
            Property::Orthoscopic => Value::Bool(!camera.projection.is_perspective()),
            Property::Background => Value::Color(style.background),
            Property::SurfaceColor => style.surface_color.map_or(Value::Auto, Value::Color),
            Property::Transparency => Value::Number(1.0 - style.surface_opacity),
            Property::LabelColor => Value::Color(labels.color),
            Property::LabelSize => labels.size.map_or(Value::Auto, Value::Number),
            Property::BondValence => Value::Valence(style.bond_display.valence),
            Property::LineValenceMode => {
                Value::LineValenceMode(style.bond_appearance.line_valence_mode)
            }
            Property::HelixMode => {
                Value::HelixMode(style.representation_styles.cartoon.helix_cylinder.mode)
            }
            Property::HelixProfile => {
                Value::HelixProfile(style.representation_styles.cartoon.helix_profile)
            }
            Property::PuttyAttribute => {
                Value::PuttyAttribute(style.representation_styles.cartoon.putty.attribute)
            }
            Property::PuttyRadiusRange => {
                Value::PuttyRadiusRange(style.representation_styles.cartoon.putty.radius_range)
            }
            Property::BackboneLongitudinal => Value::BackboneLongitudinal(
                style.representation_styles.cartoon.sampling.longitudinal,
            ),
            Property::BackboneRadial => {
                Value::BackboneRadial(style.representation_styles.cartoon.sampling.radial)
            }
            Property::Aromatic => Value::Aromatic(style.bond_display.aromatic),
        }
    }

    fn write(&self, value: Value, camera: &mut Camera, style: &mut Style, labels: &mut LabelStyle) {
        match (&self.property, value) {
            (Property::Number { write, .. }, Value::Number(value)) => write(style, value),
            (Property::Toggle { write, .. }, Value::Bool(value)) => write(style, value),
            (Property::MaterialColor { write, .. }, Value::Color(value)) => {
                write(style, Some(value));
            }
            (Property::MaterialColor { write, .. }, Value::Auto) => write(style, None),
            (Property::Light(field), Value::Number(value)) => field.apply(style, value),
            (Property::Fov, Value::Number(value)) => camera.fov_deg = value,
            (Property::Orthoscopic, Value::Bool(on)) => {
                camera.projection = if on {
                    ProjectionMode::Orthographic
                } else {
                    ProjectionMode::Perspective
                };
            }
            (Property::Background, Value::Color(value)) => style.background = value,
            (Property::SurfaceColor, Value::Color(value)) => style.surface_color = Some(value),
            (Property::SurfaceColor, Value::Auto) => style.surface_color = None,
            (Property::LabelColor, Value::Color(value)) => labels.color = value,
            (Property::LabelSize, Value::Number(value)) => labels.size = Some(value),
            (Property::LabelSize, Value::Auto) => labels.size = None,
            (Property::BondValence, Value::Valence(mode)) => style.bond_display.valence = mode,
            (Property::LineValenceMode, Value::LineValenceMode(mode)) => {
                style.bond_appearance.line_valence_mode = mode;
            }
            (Property::HelixMode, Value::HelixMode(mode)) => {
                style.representation_styles.cartoon.helix_cylinder.mode = mode;
            }
            (Property::HelixProfile, Value::HelixProfile(profile)) => {
                style.representation_styles.cartoon.helix_profile = profile;
            }
            (Property::PuttyAttribute, Value::PuttyAttribute(attribute)) => {
                style.representation_styles.cartoon.putty.attribute = attribute;
            }
            (Property::PuttyRadiusRange, Value::PuttyRadiusRange(range)) => {
                style.representation_styles.cartoon.putty.radius_range = range;
            }
            (Property::BackboneLongitudinal, Value::BackboneLongitudinal(samples)) => {
                style.representation_styles.cartoon.sampling.longitudinal = samples;
            }
            (Property::BackboneRadial, Value::BackboneRadial(segments)) => {
                style.representation_styles.cartoon.sampling.radial = segments;
            }
            (Property::Aromatic, Value::Aromatic(mode)) => style.bond_display.aromatic = mode,
            _ => unreachable!("a parsed setting value has the type declared by its setting"),
        }
    }

    fn invalidate(&self, app: &mut AxmolApp) {
        if matches!(self.property, Property::Playback(_)) {
            return;
        }
        if self.is_viewport()
            || matches!(self.property, Property::LabelColor | Property::LabelSize)
            || matches!(self.name, "surface_opacity" | "power")
        {
            app.dirty = true;
        } else {
            app.invalidate_geometry();
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SettingCommand<'a> {
    setting: &'static Setting,
    action: Action,
    target: Option<SceneTarget<'a>>,
}

#[derive(Clone, Copy)]
enum Action {
    Set(Value),
    Get,
    Unset,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Self::Set(_) => "set",
            Self::Get => "get",
            Self::Unset => "unset",
        }
    }
}

// Quoted scene names, bracketed triples and rgb(...) can contain commas.
pub(crate) fn arguments(input: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut depth = 0_u32;
    input
        .split(move |ch| {
            match ch {
                '"' => quoted = !quoted,
                '[' | '(' if !quoted => depth += 1,
                ']' | ')' if !quoted => depth = depth.saturating_sub(1),
                _ => {}
            }
            ch == ',' && !quoted && depth == 0
        })
        .map(str::trim)
}

pub(crate) fn setting_name(input: &str) -> (&str, &str) {
    input
        .split_once(char::is_whitespace)
        .map_or((input, ""), |(name, tail)| (name, tail.trim()))
}

impl<'a> SettingCommand<'a> {
    pub(crate) fn applied_color(self) -> Option<[f32; 3]> {
        let Action::Set(Value::Color(rgb)) = self.action else {
            return None;
        };
        if matches!(self.setting.property, Property::Background) {
            return Some(crate::color_input::background_to_linear(rgb));
        }
        Some(rgb)
    }

    pub(crate) fn parse(verb: &str, input: &'a str) -> Result<Self, String> {
        let mut fields = arguments(input);
        let (name, tail) = setting_name(fields.next().unwrap_or_default());
        let setting = Setting::find(name).ok_or_else(|| {
            if name.is_empty() {
                format!("usage: {verb} NAME; use help {verb} for parameters and examples")
            } else {
                format!("unknown setting {name:?}; use help {verb} for available settings")
            }
        })?;
        let action = match verb {
            "set" => {
                let value = if tail.is_empty() {
                    fields.next().unwrap_or_default()
                } else {
                    tail
                };
                let value = if value.is_empty()
                    && matches!(
                        setting.property,
                        Property::Orthoscopic
                            | Property::Toggle { .. }
                            | Property::Number { .. }
                            | Property::Fov
                            | Property::Light(_)
                            | Property::Transparency
                            | Property::BondValence
                    ) {
                    "1"
                } else {
                    value
                };
                Action::Set(
                    setting
                        .parse_value(value)
                        .map_err(|error| format!("set {}: {error}", setting.name))?,
                )
            }
            "get" | "unset" if !tail.is_empty() => {
                return Err(format!("usage: {verb} NAME [, TARGET [, STATE]]"));
            }
            "get" => Action::Get,
            _ => Action::Unset,
        };
        let target = fields
            .next()
            .filter(|value| !value.is_empty())
            .map(SceneTarget::parse)
            .transpose()?;
        if let Some(state) = fields.next().filter(|state| !state.is_empty()) {
            if state.parse::<i32>() != Ok(0) {
                return Err(format!(
                    "{verb} {}: only state 0 is supported for object settings",
                    setting.name
                ));
            }
            if setting.is_viewport() {
                return Err(format!(
                    "{} is a viewport setting and takes no state",
                    setting.name
                ));
            }
        }
        if fields.next().is_some() {
            return Err(format!(
                "too many arguments for {verb} {}; see help {verb}",
                setting.name
            ));
        }
        if target.is_some() && !setting.takes_target() {
            return Err(format!(
                "{} is a viewport setting and takes no object target",
                setting.name
            ));
        }
        Ok(Self {
            setting,
            action,
            target,
        })
    }

    pub(crate) fn set(setting: &'static Setting, value: Value) -> Self {
        Self {
            setting,
            action: Action::Set(value),
            target: None,
        }
    }

    pub(crate) fn surface_color(target: SceneTarget<'a>, color: [f32; 3]) -> Self {
        Self {
            setting: Setting::find("surface_color").expect("surface color setting"),
            action: Action::Set(Value::Color(color)),
            target: Some(target),
        }
    }

    pub(crate) fn representation_color(
        target: SceneTarget<'a>,
        kind: crate::Representation,
        color: Option<[f32; 3]>,
    ) -> Option<Self> {
        use crate::Representation;
        let name = match kind {
            Representation::Sticks => "stick_color",
            Representation::Spheres => "sphere_color",
            Representation::Lines => "line_color",
            Representation::Cartoon => "cartoon_color",
            Representation::Surface => "surface_color",
            Representation::WaterDots => "water_dot_color",
            Representation::Ribbon | Representation::Putty => return None,
        };
        Some(Self {
            setting: Setting::find(name)?,
            action: Action::Set(color.map_or(Value::Auto, Value::Color)),
            target: Some(target),
        })
    }

    pub(crate) fn inherit_light(field: Light, target: SceneTarget<'a>) -> Self {
        Self {
            setting: Setting::light(field),
            action: Action::Unset,
            target: Some(target),
        }
    }

    pub(crate) fn console_text(self) -> String {
        let mut line = format!("{} {}", self.action.verb(), self.setting.name);
        if let Action::Set(value) = self.action {
            let _ = write!(line, " {value}");
        }
        if let Some(target) = self.target {
            let _ = write!(line, ", {}", target.console_text());
        }
        line
    }

    fn targets(self, app: &AxmolApp) -> Result<Vec<Option<NodeId>>, String> {
        if self.setting.is_viewport() {
            return Ok(vec![None]);
        }
        let targets = match self.target {
            None if app.loaded.is_none() && !self.setting.needs_object() => return Ok(vec![None]),
            None | Some(SceneTarget::Active) => {
                vec![Some(app.loaded.as_ref().ok_or("no active object")?.node)]
            }
            Some(SceneTarget::All) => app
                .displayed_objects()
                .map(|(file, _)| Some(file.node))
                .collect(),
            Some(SceneTarget::Selected) => {
                return Err(format!(
                    "{} takes a whole object or group target. Atom selections are unsupported.",
                    self.setting.name
                ));
            }
            Some(target) => {
                let id = app
                    .scene_target_node(target)?
                    .ok_or("setting requires a whole object or group target")?;
                app.object_tree.targets(id)?.into_iter().map(Some).collect()
            }
        };
        if targets.is_empty() {
            return Err("setting target has no molecular objects".into());
        }
        Ok(targets)
    }

    pub(crate) fn execute(self, app: &mut AxmolApp) -> Result<(), String> {
        if let (&Property::Light(field), Some(target)) = (&self.setting.property, self.target) {
            if matches!(self.action, Action::Get) {
                let scopes = app.atom_style_targets(target)?;
                let light = app
                    .scoped_light(field, &scopes)
                    .ok_or("lighting target has no atoms")?;
                let value = if light.mixed {
                    "mixed".into()
                } else if light.overridden {
                    light.value.to_string()
                } else {
                    format!("{} (inherited)", light.value)
                };
                app.say(format!(
                    "{} = {value} ({})",
                    field.name(),
                    target.console_text()
                ));
            } else if let Some(patch) = self.apply_scoped_light(app, field, target)? {
                app.record_scene_patch(patch);
            }
            return Ok(());
        }
        if matches!(self.setting.property, Property::SurfaceColor)
            && let Some(target) = self.target
            && (matches!(target, SceneTarget::Selected)
                || matches!(target, SceneTarget::Name(name) if app.named_selection_masks(name).is_some()))
        {
            if matches!(self.action, Action::Get) {
                return app.report_surface_selection_color(target);
            }
            let color = match self.action {
                Action::Set(Value::Color(color)) => Some(color),
                Action::Set(Value::Auto) | Action::Unset => None,
                _ => unreachable!("surface color accepts a color or auto"),
            };
            return app.paint_surface_selection(target, color);
        }
        let targets = self.targets(app)?;
        if matches!(self.action, Action::Get) {
            let multiple = targets.len() > 1 || self.target.is_some();
            for target in targets {
                let value = app.setting_value(self.setting, target)?;
                if let Some(id) = target.filter(|_| multiple) {
                    let name = &app.object_tree.node(id)?.name;
                    app.say(format!("{} = {value} (#{} {name})", self.setting.name, id));
                } else {
                    app.say(format!("{} = {value}", self.setting.name));
                }
            }
        } else {
            let value = match self.action {
                Action::Set(value) => value,
                Action::Unset => self.setting.default_value(),
                Action::Get => unreachable!(),
            };
            if let Some(patch) = self.apply(app, &targets, value)? {
                app.record_scene_patch(patch);
            }
            app.say(format!(
                "{} {} = {value}",
                self.action.verb(),
                self.setting.name
            ));
            if self.setting.name == "power" {
                app.say(self.setting.description);
            }
        }
        Ok(())
    }

    fn apply_scoped_light(
        self,
        app: &mut AxmolApp,
        field: Light,
        target: SceneTarget<'_>,
    ) -> Result<Option<crate::object_panel::ScenePatch>, String> {
        let value = match self.action {
            Action::Set(Value::Number(value)) => Some(value),
            Action::Unset => None,
            _ => unreachable!("a scoped light edit sets a number or clears the override"),
        };
        app.set_scoped_light(field, target, value)
    }

    fn apply(
        self,
        app: &mut AxmolApp,
        targets: &[Option<NodeId>],
        value: Value,
    ) -> Result<Option<ScenePatch>, String> {
        if let Value::Number(number) = value
            && (self.setting.name == "surface_opacity"
                || matches!(self.setting.property, Property::Transparency))
            && number > 0.0
            && number < 1.0
            && app.viewport.supports_transparency() == Some(false)
        {
            return Err("surface transparency is unavailable on the active GPU adapter".into());
        }

        if let Value::Number(number) = value
            && self.setting.is_representation_transparency()
            && number > 0.0
            && number < 1.0
            && !app.viewport.supports_transparency().unwrap_or(false)
        {
            return Err(
                "partial representation transparency requires a GPU with transparency support"
                    .into(),
            );
        }

        // Save the canonical opacity value so repeated undo and redo are exact.
        let (setting, value) = if let (Property::Transparency, Value::Number(value)) =
            (&self.setting.property, value)
        {
            (
                Setting::find("surface_opacity").expect("surface opacity setting"),
                Value::Number(1.0 - value),
            )
        } else {
            (self.setting, value)
        };
        let mut pending = SettingPatch {
            setting,
            values: Vec::new(),
        };
        for &target in targets {
            if app.setting_value(setting, target)? != value {
                pending.values.push((target, value));
            }
        }
        let mut patch = if pending.values.is_empty() {
            ScenePatch::default()
        } else {
            pending.exchange(app)?;
            ScenePatch::setting(pending)
        };
        let representation = match setting.name {
            "surface_color" => Some(crate::Representation::Surface),
            "stick_color" => Some(crate::Representation::Sticks),
            "line_color" => Some(crate::Representation::Lines),
            "sphere_color" => Some(crate::Representation::Spheres),
            "cartoon_color" => Some(crate::Representation::Cartoon),
            "water_dot_color" => Some(crate::Representation::WaterDots),
            _ => None,
        };
        if let Some(kind) = representation {
            let color = match value {
                Value::Color(color) => Some(color),
                Value::Auto => None,
                _ => unreachable!("surface color accepts a color or auto"),
            };
            app.replace_material_colors(&mut patch, targets, kind, color);
        }
        Ok(patch.has_setting_or_objects().then_some(patch))
    }
}

pub(crate) struct SettingPatch {
    setting: &'static Setting,
    values: Vec<(Option<NodeId>, Value)>,
}

impl SettingPatch {
    pub(crate) fn bytes(&self) -> usize {
        std::mem::size_of_val(self.values.as_slice())
    }

    pub(crate) fn exchange(&mut self, app: &mut AxmolApp) -> Result<(), String> {
        let previous = self
            .values
            .iter()
            .map(|&(target, _)| app.setting_value(self.setting, target))
            .collect::<Result<Vec<_>, _>>()?;
        for ((target, value), previous) in self.values.iter_mut().zip(previous) {
            app.write_setting(self.setting, *target, *value)?;
            *value = previous;
        }
        if self.setting.affects_cartoon_geometry() && app.viewport.gpu_enabled() {
            for object in &mut app.other_objects {
                if app.object_tree.visible(object.file.node) {
                    object.prepare_backbone(&app.document);
                }
            }
        }
        self.setting.invalidate(app);
        Ok(())
    }
}

impl AxmolApp {
    pub(crate) fn set_color_setting(&mut self, name: &str, value: Value) {
        if let Some(setting) = Setting::find(name) {
            self.submit(Command::Setting(SettingCommand::set(setting, value)));
        } else {
            self.say(format!("unknown color setting: {name}"));
        }
    }

    fn setting_value(&self, setting: &Setting, target: Option<NodeId>) -> Result<Value, String> {
        let (style, labels) = if let Some(id) = target {
            let style = if self.loaded.as_ref().is_some_and(|file| file.node == id) {
                &self.style
            } else {
                &self
                    .other_objects
                    .iter()
                    .find(|object| object.file.node == id)
                    .ok_or("setting target has no desktop source")?
                    .style
            };
            (style, self.object_tree.node(id)?.label_style)
        } else {
            (&self.style, LabelStyle::default())
        };
        Ok(setting.read(&self.cam, style, labels, self.playback.rate))
    }

    fn write_setting(
        &mut self,
        setting: &Setting,
        target: Option<NodeId>,
        value: Value,
    ) -> Result<(), String> {
        if let (Property::Playback(field), Value::Number(value)) = (&setting.property, value) {
            return self.playback.set_rate(*field, value);
        }
        let mut unused_labels = LabelStyle::default();
        if let Some(id) = target {
            let labels = &mut self.object_tree.node_mut(id)?.label_style;
            let (style, backbone) = if self.loaded.as_ref().is_some_and(|file| file.node == id) {
                (&mut self.style, &mut self.backbone)
            } else {
                let object = self
                    .other_objects
                    .iter_mut()
                    .find(|object| object.file.node == id)
                    .ok_or("setting target has no desktop source")?;
                (&mut object.style, &mut object.backbone)
            };
            if setting.affects_cartoon_geometry() {
                *backbone = None;
            }
            setting.write(value, &mut self.cam, style, labels);
        } else {
            setting.write(value, &mut self.cam, &mut self.style, &mut unused_labels);
            if setting.name.starts_with("light_")
                || matches!(setting.property, Property::Light(_) | Property::Background)
            {
                for object in &mut self.other_objects {
                    setting.write(value, &mut self.cam, &mut object.style, &mut unused_labels);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn preview_setting(
        &mut self,
        response: &egui::Response,
        setting: &'static Setting,
        value: Value,
    ) {
        self.preview_targeted_setting(response, setting, value, None);
    }

    pub(crate) fn preview_targeted_setting(
        &mut self,
        response: &egui::Response,
        setting: &'static Setting,
        value: Value,
        target: Option<SceneTarget<'_>>,
    ) {
        let command = SettingCommand {
            setting,
            action: Action::Set(value),
            target,
        };
        self.begin_control_change(response.id);
        let result = if let (&Property::Light(field), Some(target)) = (&setting.property, target) {
            command.apply_scoped_light(self, field, target)
        } else {
            command
                .targets(self)
                .and_then(|targets| command.apply(self, &targets, value))
        };
        match result {
            Ok(Some(patch)) => {
                self.log_control_change(
                    &response.ctx,
                    response.id,
                    Command::Setting(command).console_text(self),
                    Some(patch),
                );
            }
            Ok(None) => {}
            Err(error) => self.say(error),
        }
    }

    pub(crate) fn setting_help(&mut self, verb: &str, topic: Option<&str>) {
        if let Some(name) = topic {
            let Some(setting) = Setting::find(name) else {
                self.say(format!("unknown setting {name:?}; use help {verb}"));
                return;
            };
            self.say(format!("{}   {}", setting.name, setting.description));
            let scope = if matches!(setting.property, Property::Playback(_)) {
                "Global playback scope for this desktop run. Omit the target."
            } else if matches!(setting.property, Property::Light(_)) {
                "Omit the target for viewport lighting. Use sele, a named selection, or an object/group target for atom lighting."
            } else if setting.is_viewport() {
                "Viewport scope. Omit the target."
            } else {
                "Object scope. Defaults to active. Targets include active, #ID, an object or group name, and all. State 0 is optional."
            };
            self.say(scope);
            if let Property::Number { range, .. } = &setting.property
                && range.end().to_bits() != f32::MAX.to_bits()
            {
                self.say(format!("Range {range:?}"));
            }
            self.say(format!("Default {}", setting.default_value()));
            self.say(setting.example);
            self.say(format!("get {}   /   unset {}", setting.name, setting.name));
            return;
        }

        self.say(match verb {
            "get" => "get NAME [, TARGET [, STATE]]",
            "unset" => "unset NAME [, TARGET [, STATE]]",
            _ => "set NAME [, VALUE [, TARGET [, STATE]]]   set NAME VALUE also works",
        });
        self.say("Viewport: orthoscopic, fov, bg_rgb and untargeted lighting. Object settings default to the active object.");
        self.say("Lighting accepts sele and named selections. Unset with a lighting target restores viewport inheritance.");
        self.say("Playback: movie_fps and movie_delay are global for this desktop run, with no object target.");
        self.say("Object targets: active, #ID, an object or group name, or all (current objects, including hidden objects). Quote names with spaces.");
        self.say("State 0 uses an object setting. Lighting targets apply across frames of the current record.");
        self.say(
            "Unset restores AXMol defaults or clears a scoped light override. An omitted numeric or boolean value uses 1 when valid.",
        );
        for line in [
            "set orthoscopic",
            "set line_width, 3",
            "set surface_color, white, ligand",
            "get line_width, all",
            "unset surface_color, ligand",
        ] {
            self.say(line);
        }
        self.say(format!(
            "Settings: {}",
            SETTINGS
                .iter()
                .map(|setting| setting.name)
                .collect::<Vec<_>>()
                .join(", ")
        ));
        self.say(format!(
            "Use help {verb} NAME for the parameter scope, default and an example."
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axmol_io::{ImportFormat, import_text};

    #[test]
    fn viewport_settings_support_short_commands_and_defaults() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        for command in [
            "set orthoscopic",
            "get orthoscopic",
            "set bg_rgb, [0.125, 0.25, 0.5]",
            "set ambient 2",
        ] {
            app.run_command(command);
        }
        assert_eq!(app.cam.projection, ProjectionMode::Orthographic);
        assert!(app.log.iter().any(|line| line == "orthoscopic = 1"));
        assert_eq!(
            app.style.background.map(f32::to_bits),
            [0.125_f32, 0.25, 0.5].map(f32::to_bits)
        );
        assert_eq!(app.style.ambient.to_bits(), 2.0_f32.to_bits());

        for command in ["unset orthoscopic", "unset bg_rgb", "unset ambient"] {
            app.run_command(command);
        }
        assert_eq!(app.cam.projection, ProjectionMode::Perspective);
        assert_eq!(
            app.style.background.map(f32::to_bits),
            [0.0_f32; 3].map(f32::to_bits)
        );
        assert_eq!(app.style.ambient.to_bits(), 0.34_f32.to_bits());
        app.run_command("undo");
        assert_eq!(app.style.ambient.to_bits(), 2.0_f32.to_bits());
    }

    #[test]
    fn selection_lighting_captures_atoms_and_inherits_each_parameter_independently() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        app.load_text(
            concat!(
                "MODEL        1\n",
                "HETATM    1  C1  LIG A   1       0.000   0.000   0.000  1.00 20.00           C\n",
                "HETATM    2  O1  LIG A   1       2.000   0.000   0.000  1.00 20.00           O\n",
                "ENDMDL\nMODEL        2\n",
                "HETATM    1  C1  LIG A   1       0.000   1.000   0.000  1.00 20.00           C\n",
                "HETATM    2  O1  LIG A   1       2.000   1.000   0.000  1.00 20.00           O\n",
                "ENDMDL\nEND\n",
            ),
            ImportFormat::Pdb,
            "pair",
        );
        for line in [
            "select ligand, elem O",
            "select sele, ligand",
            "set specular, 0.8, sele",
            "set shininess, 12, ligand",
            "set ambient, 0.55",
            "select none",
            "frame 2",
            "get ambient, ligand",
        ] {
            app.run_command(line);
        }
        let lights = |app: &AxmolApp| app.mol.as_ref().unwrap().lighting.clone();
        let original = [None, None, None, Some(0.8), Some(12.0)];
        assert_eq!(
            lights(&app),
            std::collections::BTreeMap::from([(1, original)])
        );
        assert!(
            app.log
                .iter()
                .any(|line| line == "ambient = 0.55 (inherited) (\"ligand\")")
        );
        assert_eq!(
            app.loaded.as_ref().and_then(|file| file.active),
            Some((0, 1))
        );
        app.geometry_dirty = false;
        app.run_command("unset specular, ligand");
        assert!(!app.geometry_dirty);
        assert_eq!(lights(&app)[&1], [None, None, None, None, Some(12.0)]);
        app.run_command("undo");
        assert!(!app.geometry_dirty);
        assert_eq!(lights(&app)[&1], original);
        app.run_command("redo");
        app.run_command("unset shininess, ligand");
        assert!(lights(&app).is_empty());
    }

    #[test]
    fn object_settings_resolve_groups_and_undo_as_one_edit() {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, std::sync::Arc::default());
        let xyz = "1\natom\nC 0 0 0\n";
        app.load_text(xyz, ImportFormat::Xyz, "first");
        app.append_result(
            import_text(ImportFormat::Xyz, xyz).unwrap(),
            "second".into(),
        )
        .unwrap();
        let width = |app: &AxmolApp, id| {
            app.setting_value(Setting::find("line_width").unwrap(), Some(id))
                .unwrap()
                .to_string()
        };
        app.run_command("set line_width, 3, first");
        app.run_command("set line_width 2");
        assert_eq!([width(&app, 1), width(&app, 2)], ["3", "2"]);

        for command in [
            "scene group \"Parts, all\"",
            "scene move 1 3",
            "scene move 2 3",
            "scene hide 1",
            "set line_width, 5, \"Parts, all\", 0",
            "get line_width, all",
        ] {
            app.run_command(command);
        }
        assert_eq!([width(&app, 1), width(&app, 2)], ["5", "5"]);
        assert!(
            app.log
                .iter()
                .any(|line| line == "line_width = 5 (#1 first)")
        );
        for bad in [
            "set line_width, 7, all, 2",
            "set line_width, NaN, all",
            "set line_width, 7, sele",
            "set line_width, -2, all",
            "set orthoscopic, on, first",
            "set line_width, 7, all, 0, extra",
        ] {
            app.run_command(bad);
            assert!(
                !app.log.last().unwrap().starts_with("set line_width ="),
                "{bad}"
            );
            assert_eq!([width(&app, 1), width(&app, 2)], ["5", "5"], "{bad}");
        }
        assert_eq!(app.cam.projection, ProjectionMode::Perspective);
        app.run_command("undo");
        assert_eq!([width(&app, 1), width(&app, 2)], ["3", "2"]);
        app.run_command("redo");
        assert_eq!([width(&app, 1), width(&app, 2)], ["5", "5"]);
        app.run_command("unset line_width, all");
        assert_eq!([width(&app, 1), width(&app, 2)], ["1.49", "1.49"]);
    }
}
