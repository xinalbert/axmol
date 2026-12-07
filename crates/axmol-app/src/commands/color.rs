use std::{
    collections::{BTreeSet, HashMap},
    error::Error,
    fmt,
};

use axmol_core::Topology;

use crate::elements;

/// Atom color policy. Stored RGB components are linear, in the inclusive range 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Color {
    Element,
    Chain,
    Solid([f32; 3]),
}

impl Color {
    /// Converts opaque eight-bit sRGB channels to the stored linear RGB color.
    #[must_use]
    pub fn from_srgb(rgb: [u8; 3]) -> Self {
        Self::Solid(srgb_to_linear(rgb))
    }

    /// Parses a named color, linear `r,g,b` or `r g b`, `element`, or `chain`.
    ///
    /// Also accepts sRGB `#RGB`, `#RRGGBB`, `0xRRGGBB`, and `rgb(R,G,B)`
    /// with integer channels from 0 to 255, converting them to linear RGB.
    ///
    /// # Errors
    ///
    /// Rejects unknown names and invalid RGB values.
    pub fn parse(value: &str) -> Result<Self, ColorError> {
        let value = value.trim();
        if let Some(color) = parse_srgb(value) {
            return color.map(Self::Solid);
        }
        let value = value
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(value)
            .trim();
        if value.contains(',') || value.split_whitespace().count() > 1 {
            let mut components: Box<dyn Iterator<Item = &str>> = if value.contains(',') {
                Box::new(value.split(',').map(str::trim))
            } else {
                Box::new(value.split_whitespace())
            };
            let mut rgb = [0.0; 3];
            for channel in &mut rgb {
                *channel = components
                    .next()
                    .and_then(|channel| channel.trim().parse().ok())
                    .ok_or(ColorError::InvalidRgb)?;
            }
            if components.next().is_some() {
                return Err(ColorError::InvalidRgb);
            }
            let color = Self::Solid(rgb);
            color.validate()?;
            return Ok(color);
        }
        match value.to_ascii_lowercase().as_str() {
            "element" => Ok(Self::Element),
            "chain" => Ok(Self::Chain),
            _ => named_color(value)
                .map(Self::Solid)
                .ok_or_else(|| ColorError::UnknownName(value.to_owned())),
        }
    }

    pub(super) fn validate(self) -> Result<(), ColorError> {
        if let Self::Solid(rgb) = self
            && !rgb
                .into_iter()
                .all(|channel| (0.0..=1.0).contains(&channel))
        {
            return Err(ColorError::InvalidRgb);
        }
        Ok(())
    }

    /// Builds an atom palette from the topology's author or label chain IDs.
    #[must_use]
    pub fn for_topology(self, topology: &Topology) -> Vec<[f32; 3]> {
        self.palette(topology_atoms(topology))
    }

    /// Builds colors in atom order from the atomic number and display chain label.
    #[must_use]
    pub fn palette<'a>(self, atoms: impl Iterator<Item = (u8, &'a str)> + Clone) -> Vec<[f32; 3]> {
        match self {
            Self::Element => atoms
                .map(|(number, _)| elements::cpk_color(elements::by_atomic_number(number).0))
                .collect(),
            Self::Solid(rgb) => atoms.map(|_| rgb).collect(),
            Self::Chain => {
                let chains: BTreeSet<_> = atoms.clone().map(|(_, chain)| chain).collect();
                let palette: HashMap<_, _> = chains
                    .into_iter()
                    .enumerate()
                    .map(|(index, chain)| (chain, chain_color(index)))
                    .collect();
                atoms.map(|(_, chain)| palette[chain]).collect()
            }
        }
    }
}

/// Recognizes explicit sRGB syntax without changing legacy linear RGB inputs.
fn parse_srgb(value: &str) -> Option<Result<[f32; 3], ColorError>> {
    let value = value.trim();
    if let Some(hex) = value
        .strip_prefix('#')
        .or_else(|| value.strip_prefix("0x"))
        .or_else(|| value.strip_prefix("0X"))
    {
        let parsed = if hex.is_ascii()
            && matches!(hex.len(), 3 | 6)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let expanded;
            let hex = if hex.len() == 3 {
                expanded = hex.chars().flat_map(|c| [c, c]).collect::<String>();
                &expanded
            } else {
                hex
            };
            u32::from_str_radix(hex, 16)
                .map(|packed| {
                    let [_, r, g, b] = packed.to_be_bytes();
                    srgb_to_linear([r, g, b])
                })
                .map_err(|_| ColorError::InvalidSrgb)
        } else {
            Err(ColorError::InvalidSrgb)
        };
        return Some(parsed);
    }
    let prefix = value.get(..3)?;
    if !prefix.eq_ignore_ascii_case("rgb") {
        return None;
    }
    let rest = value[3..].trim();
    // Do not reserve names such as rgb_custom.
    if !rest.starts_with('(') && !value[3..].starts_with(char::is_whitespace) {
        return None;
    }
    Some((|| {
        let channels = if let Some(inner) = rest.strip_prefix('(') {
            inner.strip_suffix(')').ok_or(ColorError::InvalidSrgb)?
        } else {
            rest
        };
        let channels: Vec<_> = if channels.contains(',') {
            channels.split(',').map(str::trim).collect()
        } else {
            channels.split_whitespace().collect()
        };
        if channels.len() != 3 {
            return Err(ColorError::InvalidSrgb);
        }
        let mut rgb = [0; 3];
        for (channel, text) in rgb.iter_mut().zip(channels) {
            *channel = text.parse().map_err(|_| ColorError::InvalidSrgb)?;
        }
        Ok(srgb_to_linear(rgb))
    })())
}

fn srgb_to_linear(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|channel| {
        let channel = f32::from(channel) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// Looks up a named atom color, including desktop selection aliases.
#[must_use]
pub fn named_color(name: &str) -> Option<[f32; 3]> {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "sel" | "selection" => Some([0.9, 0.9, 0.25]),
        _ => elements::named_color(&name),
    }
}

fn topology_atoms(topology: &Topology) -> impl Iterator<Item = (u8, &str)> + Clone {
    topology.atoms().iter().map(|atom| {
        let chain = topology
            .residue(atom.residue())
            .and_then(|residue| topology.chain(residue.chain()))
            .and_then(|chain| chain.auth_asym_id().or_else(|| chain.label_asym_id()))
            .unwrap_or("");
        (atom.element().atomic_number().unwrap_or(0), chain)
    })
}

/// Invalid atom color argument.
#[derive(Debug)]
pub enum ColorError {
    InvalidRgb,
    InvalidSrgb,
    UnknownName(String),
}

impl fmt::Display for ColorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRgb => {
                formatter.write_str("color needs three finite RGB components in 0–1")
            }
            Self::InvalidSrgb => formatter
                .write_str("use #RGB, #RRGGBB, 0xRRGGBB or rgb(R,G,B) with integer channels 0–255"),
            Self::UnknownName(name) => write!(formatter, "unknown color {name:?}"),
        }
    }
}

impl Error for ColorError {}

const CHAIN_PALETTE: [[f32; 3]; 8] = [
    [0.95, 0.35, 0.35],
    [0.35, 0.75, 0.95],
    [0.45, 0.85, 0.45],
    [0.95, 0.75, 0.30],
    [0.80, 0.45, 0.90],
    [0.40, 0.85, 0.80],
    [0.95, 0.55, 0.75],
    [0.70, 0.75, 0.35],
];

fn chain_color(index: usize) -> [f32; 3] {
    if let Some(&color) = CHAIN_PALETTE.get(index) {
        return color;
    }
    // Space additional hues around the color wheel without repeating the palette.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let hue = ((index as f64 * 0.618_033_988_749_895).fract()) as f32;
    [0.0, 2.0 / 3.0, 1.0 / 3.0].map(|offset| {
        let phase = (hue + offset).fract();
        0.90 - 0.48 * (6.0 * (phase - 0.5).abs() - 1.0).clamp(0.0, 1.0)
    })
}
