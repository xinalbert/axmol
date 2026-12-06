use std::{
    collections::{BTreeSet, HashMap},
    error::Error,
    fmt,
};

use axmol_core::Topology;

use crate::elements;

/// Atom color policy. Explicit RGB components are in the inclusive range 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Color {
    Element,
    Chain,
    Solid([f32; 3]),
}

impl Color {
    /// Parses a named color, `r,g,b`, `element`, or `chain`.
    ///
    /// # Errors
    ///
    /// Rejects unknown names and invalid RGB values.
    pub fn parse(value: &str) -> Result<Self, ColorError> {
        let value = value.trim();
        if value.contains(',') {
            let mut components = value.split(',');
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
    UnknownName(String),
}

impl fmt::Display for ColorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRgb => {
                formatter.write_str("color needs three finite RGB components in 0–1")
            }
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
