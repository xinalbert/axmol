//! Bounded molecular surface inputs in angstroms.

use crate::{
    jobs::Cancellation,
    scene::{Molecule, Representation, Style},
};
use std::hash::{Hash as _, Hasher as _};

mod incremental;
#[cfg(feature = "offscreen")]
pub(crate) use incremental::SurfaceChanges;
mod ses;
use ses::SesSeeds;

#[derive(Debug)]
pub enum SurfaceError {
    Budget(String),
    Invalid(String),
}

impl std::fmt::Display for SurfaceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Budget(message) | Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl From<String> for SurfaceError {
    fn from(message: String) -> Self {
        Self::Invalid(message)
    }
}

impl From<&str> for SurfaceError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

const MAX_GRID_POINTS: usize = 4_000_000;
const MAX_GRID_BINS: usize = 1_000_000;
const MAX_ATOM_BIN_REFERENCES: usize = 8_000_000;
const MAX_SURFACE_DOTS: usize = 2_000_000;
const MAX_SURFACE_DOTS_F64: f64 = 2_000_000.0;
pub(crate) const BIN_CELLS: u32 = 8;
const BIN_CELLS_AS_F32: f32 = 8.0;
const SAS_PROBE_RADIUS: f32 = 1.4;
const GRID_PADDING_CELLS: f32 = 2.0;
pub const GAUSSIAN_SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.25..=1.0;
pub const GAUSSIAN_ISO_RANGE: std::ops::RangeInclusive<f32> = 0.05..=0.95;
const GAUSSIAN_CUTOFF: f32 = 4.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum SurfaceKind {
    Vdw,
    Sas,
    Ses,
    Gaussian,
}

impl SurfaceKind {
    pub const ALL: [Self; 4] = [Self::Vdw, Self::Sas, Self::Ses, Self::Gaussian];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Vdw => "vdw",
            Self::Sas => "sas",
            Self::Ses => "ses",
            Self::Gaussian => "gaussian",
        }
    }

    pub(crate) const fn probe_radius(self) -> f32 {
        match self {
            Self::Vdw | Self::Gaussian => 0.0,
            Self::Sas | Self::Ses => SAS_PROBE_RADIUS,
        }
    }

    pub const fn supports_dots(self) -> bool {
        matches!(self, Self::Vdw | Self::Sas)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SurfaceDrawMode {
    #[default]
    Solid,
    Wireframe,
    Dots,
}

impl SurfaceDrawMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Wireframe => "wireframe",
            Self::Dots => "dots",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceAtom {
    pub center: [f32; 3],
    pub radius: f32,
    pub atom_slot: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GaussianField {
    pub radius_scale: f32,
    #[cfg_attr(not(feature = "offscreen"), allow(dead_code))]
    pub isovalue: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceGrid {
    pub origin: [f32; 3],
    pub spacing: f32,
    pub cells: [u32; 3],
    pub bins: [u32; 3],
}

#[derive(Debug)]
pub struct PreparedSurface {
    pub grid: SurfaceGrid,
    pub atoms: Vec<SurfaceAtom>,
    pub bin_offsets: Vec<u32>,
    pub bin_atom_indices: Vec<u32>,
    pub(super) ses: Option<SesSeeds>,
    #[cfg_attr(not(feature = "offscreen"), allow(dead_code))]
    pub(super) gaussian: Option<GaussianField>,
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceDot {
    pub center: [f32; 3],
    pub atom_slot: u32,
}

#[derive(Debug)]
pub struct PreparedSurfaceDots {
    pub dots: Vec<SurfaceDot>,
}

/// Surface contributors in the source molecule's atom slots.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct SurfaceInput<'a> {
    pub molecule: &'a Molecule,
    pub style: &'a Style,
    pub mask: Option<&'a [bool]>,
}

impl SurfaceInput<'_> {
    fn includes(self, slot: usize) -> bool {
        self.mask.map_or_else(
            || {
                self.molecule
                    .representation_at(self.style, Representation::Surface, slot)
            },
            |mask| mask.get(slot) == Some(&true),
        )
    }

    pub fn is_enabled(self) -> bool {
        self.mask.map_or_else(
            || {
                self.molecule
                    .has_representation(self.style, Representation::Surface)
            },
            |mask| mask.contains(&true),
        )
    }

    pub fn cache_key(self) -> u64 {
        self.geometry_key(self.style.surface_draw_mode == SurfaceDrawMode::Dots)
    }

    fn geometry_key(self, dots: bool) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let style = self.style;
        style.surface_kind.hash(&mut hasher);
        style.surface_spacing.to_bits().hash(&mut hasher);
        if dots {
            style.surface_dot_spacing.to_bits().hash(&mut hasher);
        }
        if style.surface_kind == SurfaceKind::Gaussian {
            style.gaussian_radius_scale.to_bits().hash(&mut hasher);
            style.gaussian_isovalue.to_bits().hash(&mut hasher);
        }
        for (slot, atom) in self.molecule.atoms.iter().enumerate() {
            let included = atom.present
                && self.molecule.visible[slot]
                && self.includes(slot)
                && atom.vdw.is_finite()
                && atom.vdw > 0.0;
            included.hash(&mut hasher);
            if included {
                atom.pos.map(f32::to_bits).hash(&mut hasher);
                atom.z.hash(&mut hasher);
                atom.vdw.to_bits().hash(&mut hasher);
                slot.hash(&mut hasher);
            }
        }
        hasher.finish()
    }
}

impl PreparedSurfaceDots {
    pub fn cache_key(molecule: &Molecule, style: &Style) -> u64 {
        SurfaceInput {
            molecule,
            style,
            mask: None,
        }
        .geometry_key(true)
    }

    #[cfg(test)]
    pub fn build(molecule: &Molecule, style: &Style) -> Result<Option<Self>, String> {
        Self::build_cancellable(molecule, style, &Cancellation::default())
    }

    pub fn build_cancellable(
        molecule: &Molecule,
        style: &Style,
        cancel: &Cancellation,
    ) -> Result<Option<Self>, String> {
        Self::build_scoped(
            SurfaceInput {
                molecule,
                style,
                mask: None,
            },
            cancel,
        )
    }

    fn build_scoped(
        input: SurfaceInput<'_>,
        cancel: &Cancellation,
    ) -> Result<Option<Self>, String> {
        cancel.check()?;
        let style = input.style;
        if !style.surface_kind.supports_dots() && input.is_enabled() {
            return Err(format!(
                "{} supports solid and wireframe surface display",
                style.surface_kind.name()
            ));
        }
        let spacing = style.surface_dot_spacing;
        if !spacing.is_finite() || !(0.5..=4.0).contains(&spacing) {
            return Err("surface dot spacing must be between 0.5 and 4.0 Å".into());
        }
        let Some(surface) =
            PreparedSurface::build_with_spacing(input, spacing, false, None, cancel)
                .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        let desired_count = surface.atoms.iter().try_fold(0_usize, |count, atom| {
            count.checked_add(dot_sample_count(atom.radius, spacing)?)
        });
        let desired_count = desired_count
            .filter(|&count| count <= MAX_SURFACE_DOTS)
            .ok_or_else(|| {
                format!(
                    "surface dot sampling exceeds the {MAX_SURFACE_DOTS}-point budget; increase surface_dot_spacing or narrow the selection"
                )
            })?;
        let mut dots = Vec::new();
        dots.try_reserve_exact(desired_count)
            .map_err(|error| format!("cannot allocate surface dot samples: {error}"))?;
        let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
        for (atom_index, atom) in surface.atoms.iter().enumerate() {
            cancel.check()?;
            let count = dot_sample_count(atom.radius, spacing).ok_or_else(|| {
                format!(
                    "surface dot sampling exceeds the {MAX_SURFACE_DOTS}-point budget; increase surface_dot_spacing or narrow the selection"
                )
            })?;
            let count = u32::try_from(count)
                .map_err(|_| "surface dot count exceeds the GPU index range")?;
            for sample in 0..count {
                let sample = f64::from(sample);
                let y = 1.0 - 2.0 * (sample + 0.5) / f64::from(count);
                let radial = (1.0 - y * y).max(0.0).sqrt();
                let angle = sample * golden_angle;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "unit-vector components fit safely in f32"
                )]
                let direction = [
                    (radial * angle.cos()) as f32,
                    y as f32,
                    (radial * angle.sin()) as f32,
                ];
                let point =
                    std::array::from_fn(|axis| atom.center[axis] + atom.radius * direction[axis]);
                if surface.is_exposed(point, atom_index) {
                    dots.push(SurfaceDot {
                        center: point,
                        atom_slot: atom.atom_slot,
                    });
                }
            }
        }
        Ok(Some(Self { dots }))
    }
}

fn dot_sample_count(radius: f32, spacing: f32) -> Option<usize> {
    let area = 4.0 * std::f64::consts::PI * f64::from(radius).powi(2);
    let samples = (area / f64::from(spacing).powi(2)).ceil().max(12.0);
    if !samples.is_finite() || samples > MAX_SURFACE_DOTS_F64 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sample count is finite, positive, and bounded by the dot budget"
    )]
    let count = samples as usize;
    Some(count)
}

impl PreparedSurface {
    pub fn cache_key(molecule: &Molecule, style: &Style) -> u64 {
        SurfaceInput {
            molecule,
            style,
            mask: None,
        }
        .geometry_key(false)
    }

    pub fn point_count(&self) -> usize {
        self.grid
            .cells
            .into_iter()
            .map(|dimension| usize::try_from(dimension).expect("validated grid dimension") + 1)
            .product()
    }

    pub fn cell_count(&self) -> usize {
        self.grid
            .cells
            .into_iter()
            .map(|dimension| usize::try_from(dimension).expect("validated grid dimension"))
            .product()
    }

    /// Build a padded grid and atom bins for the current visible surface target.
    #[cfg(test)]
    pub fn build(molecule: &Molecule, style: &Style) -> Result<Option<Self>, SurfaceError> {
        Self::build_cancellable(molecule, style, &Cancellation::default())
    }

    pub fn build_cancellable(
        molecule: &Molecule,
        style: &Style,
        cancel: &Cancellation,
    ) -> Result<Option<Self>, SurfaceError> {
        Self::build_mesh(
            SurfaceInput {
                molecule,
                style,
                mask: None,
            },
            None,
            cancel,
        )
    }

    fn build_mesh(
        input: SurfaceInput<'_>,
        previous: Option<&Self>,
        cancel: &Cancellation,
    ) -> Result<Option<Self>, SurfaceError> {
        let Some(mut prepared) = Self::build_with_spacing(
            input,
            input.style.surface_spacing,
            true,
            previous.map(|mesh| mesh.grid),
            cancel,
        )?
        else {
            return Ok(None);
        };
        if input.style.surface_kind == SurfaceKind::Ses {
            if let [atom] = prepared.atoms.as_mut_slice() {
                // Closing an isolated sphere by a spherical probe preserves its radius.
                let atom_slot = atom.atom_slot as usize;
                atom.radius = input.molecule.atoms[atom_slot].vdw;
                let (offsets, indices) = atom_bins(&prepared.atoms, prepared.grid, 1.0, cancel)?;
                prepared.bin_offsets = offsets;
                prepared.bin_atom_indices = indices;
            } else {
                prepared.ses = Some(SesSeeds::build(
                    &prepared,
                    SAS_PROBE_RADIUS,
                    previous,
                    cancel,
                )?);
            }
        }
        Ok(Some(prepared))
    }

    fn build_with_spacing(
        input: SurfaceInput<'_>,
        spacing: f32,
        enforce_field_budget: bool,
        previous: Option<SurfaceGrid>,
        cancel: &Cancellation,
    ) -> Result<Option<Self>, SurfaceError> {
        cancel.check()?;
        if !input.is_enabled() {
            return Ok(None);
        }
        let SurfaceInput {
            molecule, style, ..
        } = input;
        let valid_spacing = if enforce_field_budget {
            (0.25..=1.0).contains(&spacing)
        } else {
            (0.5..=4.0).contains(&spacing)
        };
        if !spacing.is_finite() || !valid_spacing {
            return Err(if enforce_field_budget {
                "surface spacing must be between 0.25 and 1.0 Å".into()
            } else {
                "surface dot spacing must be between 0.5 and 4.0 Å".into()
            });
        }

        let kind = style.surface_kind;
        let probe = kind.probe_radius();
        let gaussian = if kind == SurfaceKind::Gaussian {
            if !GAUSSIAN_SCALE_RANGE.contains(&style.gaussian_radius_scale) {
                return Err("Gaussian radius scale must be between 0.25 and 1.0".into());
            }
            if !GAUSSIAN_ISO_RANGE.contains(&style.gaussian_isovalue) {
                return Err("Gaussian isovalue must be between 0.05 and 0.95".into());
            }
            Some(GaussianField {
                radius_scale: style.gaussian_radius_scale,
                isovalue: style.gaussian_isovalue,
            })
        } else {
            None
        };
        let mut atoms = Vec::new();
        for (slot, atom) in molecule.atoms.iter().enumerate() {
            if slot.is_multiple_of(1024) {
                cancel.check()?;
            }
            if !atom.present || !molecule.visible[slot] || !input.includes(slot) {
                continue;
            }
            if atom.z == 0 || !atom.vdw.is_finite() || atom.vdw <= 0.0 {
                return Err(format!("surface atom {slot} has no supported element radius").into());
            }
            let atom_slot = u32::try_from(slot)
                .ok()
                .filter(|atom_slot| atom_slot.checked_add(1).is_some())
                .ok_or("surface atom slot exceeds the GPU ID range")?;
            atoms.push(SurfaceAtom {
                center: atom.pos,
                radius: atom.vdw + probe,
                atom_slot,
            });
        }
        if atoms.is_empty() {
            return Ok(None);
        }

        let support_scale = gaussian.map_or(1.0, |field| GAUSSIAN_CUTOFF * field.radius_scale);
        let grid = previous
            .filter(|grid| grid.spacing.to_bits() == spacing.to_bits())
            .filter(|grid| contains_surface(*grid, &atoms, support_scale))
            .map_or_else(
                || grid_for_atoms(&atoms, spacing, enforce_field_budget, support_scale),
                Ok,
            )?;
        let bin_offsets_and_indices = atom_bins(&atoms, grid, support_scale, cancel)?;
        Ok(Some(Self {
            grid,
            atoms,
            bin_offsets: bin_offsets_and_indices.0,
            bin_atom_indices: bin_offsets_and_indices.1,
            ses: None,
            gaussian,
        }))
    }

    #[cfg(test)]
    fn sample_binned(&self, point: [f32; 3]) -> f32 {
        let bin = self.bin_for_point(point);
        let start = self.bin_offsets[bin];
        let end = self.bin_offsets[bin + 1];
        let mut value = f32::INFINITY;
        for &index in &self.bin_atom_indices[start as usize..end as usize] {
            let atom = self.atoms[index as usize];
            value = value.min(distance(point, atom.center) - atom.radius);
        }
        if value.is_finite() {
            value
        } else {
            self.grid.spacing * 2.0
        }
    }

    #[cfg(test)]
    fn sample_all(&self, point: [f32; 3]) -> f32 {
        self.atoms
            .iter()
            .map(|atom| distance(point, atom.center) - atom.radius)
            .fold(f32::INFINITY, f32::min)
    }

    fn bin_for_point(&self, point: [f32; 3]) -> usize {
        let bin_width = self.grid.spacing * BIN_CELLS_AS_F32;
        let coordinates: [u32; 3] = std::array::from_fn(|axis| {
            let position = ((point[axis] - self.grid.origin[axis]) / bin_width).floor();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "positions are clamped to the validated surface grid"
            )]
            let coordinate = position as u32;
            coordinate.min(self.grid.bins[axis] - 1)
        });
        flatten(coordinates, self.grid.bins)
    }

    fn is_exposed(&self, point: [f32; 3], owner: usize) -> bool {
        let bin = self.bin_for_point(point);
        let start = self.bin_offsets[bin] as usize;
        let end = self.bin_offsets[bin + 1] as usize;
        self.bin_atom_indices[start..end].iter().all(|&candidate| {
            let candidate = candidate as usize;
            if candidate == owner {
                return true;
            }
            let atom = self.atoms[candidate];
            let radius = atom.radius - 1e-4;
            radius <= 0.0 || distance_squared(point, atom.center) >= radius * radius
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "bounded surface dimensions fit in f32"
)]
fn contains_surface(grid: SurfaceGrid, atoms: &[SurfaceAtom], scale: f32) -> bool {
    let padding = GRID_PADDING_CELLS * grid.spacing;
    atoms.iter().all(|atom| {
        let extent = atom.radius * scale + padding;
        (0..3).all(|axis| {
            let end = grid.origin[axis] + grid.cells[axis] as f32 * grid.spacing;
            atom.center[axis] - extent >= grid.origin[axis] && atom.center[axis] + extent <= end
        })
    })
}

fn grid_for_atoms(
    atoms: &[SurfaceAtom],
    spacing: f32,
    enforce_field_budget: bool,
    support_scale: f32,
) -> Result<SurfaceGrid, SurfaceError> {
    let mut minimum = [f32::INFINITY; 3];
    let mut maximum = [f32::NEG_INFINITY; 3];
    for atom in atoms {
        let support = atom.radius * support_scale;
        for axis in 0..3 {
            minimum[axis] = minimum[axis].min(atom.center[axis] - support);
            maximum[axis] = maximum[axis].max(atom.center[axis] + support);
        }
    }

    let mut origin = [0.0; 3];
    let mut cells = [0_u32; 3];
    for axis in 0..3 {
        let padded_minimum = minimum[axis] - GRID_PADDING_CELLS * spacing;
        let padded_maximum = maximum[axis] + GRID_PADDING_CELLS * spacing;
        let aligned_origin = (padded_minimum / spacing).floor() * spacing;
        if aligned_origin + spacing <= aligned_origin {
            return Err("surface coordinates are too large for the requested grid spacing".into());
        }
        let cell_count = (f64::from(padded_maximum - aligned_origin) / f64::from(spacing)).ceil();
        if !cell_count.is_finite() || cell_count < 1.0 || cell_count > f64::from(u32::MAX) {
            return Err("surface grid dimensions exceed the supported range".into());
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "finite whole cell counts were checked against the u32 range"
        )]
        let dimension = cell_count as u32;
        origin[axis] = aligned_origin;
        cells[axis] = dimension;
    }

    let points = cells
        .into_iter()
        .try_fold(1_usize, |count, dimension| {
            count.checked_mul(usize::try_from(dimension).ok()?.checked_add(1)?)
        })
        .ok_or_else(|| "surface grid size overflow".to_owned())?;
    if enforce_field_budget && points > MAX_GRID_POINTS {
        return Err(SurfaceError::Budget(format!(
            "surface grid requires {points} samples at {spacing:.3} Å spacing, exceeding the {MAX_GRID_POINTS}-sample limit"
        )));
    }

    let bins = cells.map(|dimension| dimension / BIN_CELLS + 1);
    let bin_count = bins
        .into_iter()
        .try_fold(1_usize, |count, dimension| {
            count.checked_mul(usize::try_from(dimension).ok()?)
        })
        .ok_or_else(|| "surface atom-bin count overflow".to_owned())?;
    if bin_count > MAX_GRID_BINS {
        return Err(SurfaceError::Budget(format!(
            "surface grid requires {bin_count} atom bins; limit is {MAX_GRID_BINS}"
        )));
    }
    Ok(SurfaceGrid {
        origin,
        spacing,
        cells,
        bins,
    })
}

fn atom_bins(
    atoms: &[SurfaceAtom],
    grid: SurfaceGrid,
    support_scale: f32,
    cancel: &Cancellation,
) -> Result<(Vec<u32>, Vec<u32>), SurfaceError> {
    cancel.check()?;
    let bin_width = grid.spacing * BIN_CELLS_AS_F32;
    let margin = 1.732_050_8 * grid.spacing;
    let bin_count = grid
        .bins
        .into_iter()
        .try_fold(1_usize, |count, dimension| {
            count.checked_mul(usize::try_from(dimension).ok()?)
        })
        .ok_or_else(|| "surface atom-bin count overflow".to_owned())?;
    let mut bins = Vec::new();
    bins.try_reserve_exact(bin_count)
        .map_err(|error| format!("cannot allocate surface atom bins: {error}"))?;
    bins.resize_with(bin_count, Vec::<u32>::new);

    let mut reference_count = 0_usize;
    for (atom_index, atom) in atoms.iter().enumerate() {
        if atom_index.is_multiple_of(1024) {
            cancel.check()?;
        }
        let support = atom.radius * support_scale;
        let lower: [u32; 3] = std::array::from_fn(|axis| {
            let position = ((atom.center[axis] - support - margin - grid.origin[axis]) / bin_width)
                .floor()
                .max(0.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "lower bin bounds are clamped to the validated grid"
            )]
            let coordinate = position as u32;
            coordinate.min(grid.bins[axis] - 1)
        });
        let upper: [u32; 3] = std::array::from_fn(|axis| {
            let position = ((atom.center[axis] + support + margin - grid.origin[axis]) / bin_width)
                .floor()
                .max(0.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "upper bin bounds are clamped to the validated grid"
            )]
            let coordinate = position as u32;
            coordinate.min(grid.bins[axis] - 1)
        });
        let atom_index = u32::try_from(atom_index)
            .map_err(|_| "surface atom count exceeds the GPU index range")?;
        for z in lower[2]..=upper[2] {
            for y in lower[1]..=upper[1] {
                for x in lower[0]..=upper[0] {
                    reference_count += 1;
                    if reference_count > MAX_ATOM_BIN_REFERENCES {
                        return Err(SurfaceError::Budget(format!(
                            "surface atom bins exceed the {MAX_ATOM_BIN_REFERENCES} reference limit"
                        )));
                    }
                    bins[flatten([x, y, z], grid.bins)].push(atom_index);
                }
            }
        }
    }

    let mut offsets = Vec::with_capacity(bin_count + 1);
    let mut indices = Vec::with_capacity(reference_count);
    offsets.push(0);
    for (index, bin) in bins.into_iter().enumerate() {
        if index.is_multiple_of(1024) {
            cancel.check()?;
        }
        indices.extend(bin);
        offsets.push(
            u32::try_from(indices.len())
                .map_err(|_| "surface atom-bin references exceed the GPU index range")?,
        );
    }
    Ok((offsets, indices))
}

fn flatten([x, y, z]: [u32; 3], [width, height, _]: [u32; 3]) -> usize {
    (z as usize * height as usize + y as usize) * width as usize + x as usize
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let delta = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    delta.into_iter().map(|value| value * value).sum()
}

#[cfg(test)]
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let delta = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    delta
        .into_iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt()
}

pub enum SurfaceGeometry {
    Mesh(Option<PreparedSurface>),
    Dots(Option<PreparedSurfaceDots>),
}

impl SurfaceGeometry {
    pub fn prepare(
        molecule: &Molecule,
        style: Style,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        Self::prepare_update(molecule, style, None, cancel)
    }

    #[doc(hidden)]
    pub fn prepare_update(
        molecule: &Molecule,
        style: Style,
        previous: Option<&PreparedSurface>,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        Self::prepare_in_scope(molecule, style, None, previous, cancel)
    }

    #[doc(hidden)]
    pub fn prepare_scoped(
        input: SurfaceInput<'_>,
        previous: Option<&PreparedSurface>,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        Self::prepare_in_scope(
            input.molecule,
            input.style.clone(),
            input.mask,
            previous,
            cancel,
        )
    }

    fn prepare_in_scope(
        molecule: &Molecule,
        mut style: Style,
        mask: Option<&[bool]>,
        previous: Option<&PreparedSurface>,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        if style.surface_draw_mode == SurfaceDrawMode::Dots {
            return PreparedSurfaceDots::build_scoped(
                SurfaceInput {
                    molecule,
                    style: &style,
                    mask,
                },
                cancel,
            )
            .map(Self::Dots)
            .map_err(SurfaceError::from);
        }
        loop {
            let result = PreparedSurface::build_mesh(
                SurfaceInput {
                    molecule,
                    style: &style,
                    mask,
                },
                previous,
                cancel,
            );
            if matches!(result, Err(SurfaceError::Budget(_)))
                && let Some(next) = coarser_surface_spacing(style.surface_spacing)
            {
                style.surface_spacing = next;
                continue;
            }
            return result.map(Self::Mesh);
        }
    }
}

pub fn coarser_surface_spacing(spacing: f32) -> Option<f32> {
    (spacing < 1.0).then(|| (spacing * 1.25).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Molecule;
    use axmol_io::{ImportFormat, import_text};

    const CRAMBIN: &str = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");

    pub(super) fn molecule() -> Molecule {
        let imported = import_text(ImportFormat::Pdb, CRAMBIN).unwrap();
        Molecule::from_structure(&imported.structures()[0], 0, "surface fixture")
    }

    fn overlapping_molecule() -> Molecule {
        let mut molecule = molecule();
        molecule.visible.fill(false);
        molecule.atoms[0].present = true;
        molecule.atoms[0].pos = [0.0, 0.0, 0.0];
        molecule.atoms[1].present = true;
        molecule.atoms[1].pos = [1.5, 0.0, 0.0];
        molecule.visible[0] = true;
        molecule.visible[1] = true;
        molecule
    }

    #[test]
    fn gaussian_parameters_validate_and_only_affect_gaussian_cache_keys() {
        let molecule = overlapping_molecule();
        let mut style = Style {
            surface: true,
            ..Style::default()
        };
        let vdw = PreparedSurface::cache_key(&molecule, &style);
        style.gaussian_radius_scale = 0.75;
        assert_eq!(vdw, PreparedSurface::cache_key(&molecule, &style));
        style.surface_kind = SurfaceKind::Gaussian;
        let gaussian = PreparedSurface::cache_key(&molecule, &style);
        style.gaussian_isovalue = 0.40;
        let raised = PreparedSurface::cache_key(&molecule, &style);
        assert_ne!(gaussian, raised);
        style.gaussian_radius_scale = 0.50;
        assert_ne!(raised, PreparedSurface::cache_key(&molecule, &style));
        assert!(PreparedSurfaceDots::build(&molecule, &style).is_err());
        style.gaussian_radius_scale = f32::NAN;
        assert!(
            PreparedSurface::build(&molecule, &style)
                .unwrap_err()
                .to_string()
                .contains("radius scale")
        );
        style.gaussian_radius_scale = 0.60;
        style.gaussian_isovalue = 0.0;
        assert!(
            PreparedSurface::build(&molecule, &style)
                .unwrap_err()
                .to_string()
                .contains("isovalue")
        );
    }

    #[test]
    fn vdw_uses_element_radius_and_sas_expands_by_probe_radius() {
        let molecule = molecule();
        let mut style = Style {
            surface: true,
            surface_kind: SurfaceKind::Vdw,
            ..Style::default()
        };
        let vdw = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let atom = molecule.atoms.iter().position(|atom| atom.present).unwrap();
        assert!((vdw.atoms[0].radius - molecule.atoms[atom].vdw).abs() < f32::EPSILON);

        style.surface_kind = SurfaceKind::Sas;
        let sas = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        assert!(
            (sas.atoms[0].radius - (molecule.atoms[atom].vdw + SAS_PROBE_RADIUS)).abs()
                < f32::EPSILON
        );
    }

    #[test]
    fn spatial_bins_preserve_field_values_around_each_surface() {
        let molecule = molecule();
        let style = Style {
            surface: true,
            surface_spacing: 0.5,
            ..Style::default()
        };
        let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        for atom in prepared.atoms.iter().take(16) {
            for axis in 0..3 {
                for offset in [-0.25_f32, 0.0, 0.25] {
                    let mut point = atom.center;
                    point[axis] += atom.radius + offset;
                    let expected = prepared.sample_all(point);
                    let actual = prepared.sample_binned(point);
                    assert!((expected - actual).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn empty_surface_mask_produces_no_job() {
        let mut molecule = molecule();
        let style = Style {
            surface: true,
            ..Style::default()
        };
        molecule.representation_masks[Representation::Surface as usize] =
            Some(vec![false; molecule.atoms.len()]);
        assert!(PreparedSurface::build(&molecule, &style).unwrap().is_none());
    }

    #[test]
    fn unknown_element_radius_fails_with_an_atom_diagnostic() {
        let mut molecule = molecule();
        molecule.atoms[0].z = 0;
        let style = Style {
            surface: true,
            ..Style::default()
        };
        let error = PreparedSurface::build(&molecule, &style)
            .unwrap_err()
            .to_string();
        assert!(error.contains("surface atom 0"));
        assert!(error.contains("element radius"));
    }

    #[test]
    fn default_surface_materials_follow_full_chain_ids() {
        use crate::render_data::surface_materials;

        let mut molecule = molecule();
        let atoms = &mut molecule.atoms;
        for atom in &mut *atoms {
            atom.chain_id = "AA".into();
        }
        let atom_colors = molecule.color.clone();
        let single_chain = surface_materials(&molecule);
        assert!(
            atom_colors
                .iter()
                .any(|color| color.map(f32::to_bits) != atom_colors[0].map(f32::to_bits))
        );
        assert!(
            single_chain
                .windows(2)
                .all(|pair| pair[0].map(f32::to_bits) == pair[1].map(f32::to_bits))
        );

        for (slot, atom) in molecule.atoms.iter_mut().take(10).enumerate() {
            atom.chain_id = format!("A{slot}");
        }
        let multiple_chains = surface_materials(&molecule);
        let distinct: std::collections::HashSet<_> = multiple_chains[..10]
            .iter()
            .map(|color| color.map(f32::to_bits))
            .collect();
        assert_eq!(distinct.len(), 10);
        assert_eq!(
            molecule.color[0].map(f32::to_bits),
            atom_colors[0].map(f32::to_bits)
        );
    }

    #[test]
    fn surface_cache_key_ignores_color_and_selection_changes() {
        let mut molecule = molecule();
        let mut style = Style {
            surface: true,
            ..Style::default()
        };
        let original = PreparedSurface::cache_key(&molecule, &style);
        molecule.color[0] = [1.0, 0.0, 0.0];
        molecule.selected[0] = true;
        style.selection_color = [0.0, 1.0, 0.0];
        assert_eq!(PreparedSurface::cache_key(&molecule, &style), original);

        style.surface_kind = SurfaceKind::Sas;
        assert_ne!(PreparedSurface::cache_key(&molecule, &style), original);
    }

    #[test]
    fn surface_dots_are_deterministic_and_lie_on_the_selected_spheres() {
        let molecule = molecule();
        let mut style = Style {
            surface: true,
            surface_kind: SurfaceKind::Vdw,
            surface_dot_spacing: 1.0,
            ..Style::default()
        };
        let dots = PreparedSurfaceDots::build(&molecule, &style)
            .unwrap()
            .unwrap();
        let repeat = PreparedSurfaceDots::build(&molecule, &style)
            .unwrap()
            .unwrap();
        assert_eq!(dots.dots.len(), repeat.dots.len());
        assert!(!dots.dots.is_empty());
        for (first, second) in dots.dots.iter().zip(&repeat.dots) {
            assert_eq!(
                first.center.map(f32::to_bits),
                second.center.map(f32::to_bits)
            );
            assert_eq!(first.atom_slot, second.atom_slot);
            let atom = &molecule.atoms[first.atom_slot as usize];
            let radius = atom.vdw + style.surface_kind.probe_radius();
            assert!((distance(first.center, atom.pos) - radius).abs() < 1e-4);
        }

        style.surface_dot_spacing = 2.0;
        let sparse = PreparedSurfaceDots::build(&molecule, &style)
            .unwrap()
            .unwrap();
        assert!(sparse.dots.len() < dots.dots.len());
    }

    #[test]
    fn surface_dots_filter_points_hidden_by_overlapping_atoms() {
        let molecule = overlapping_molecule();
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Vdw,
            surface_dot_spacing: 0.5,
            ..Style::default()
        };
        let prepared = PreparedSurface::build_with_spacing(
            SurfaceInput {
                molecule: &molecule,
                style: &style,
                mask: None,
            },
            style.surface_dot_spacing,
            false,
            None,
            &Cancellation::default(),
        )
        .unwrap()
        .unwrap();
        let possible_samples: usize = prepared
            .atoms
            .iter()
            .map(|atom| dot_sample_count(atom.radius, style.surface_dot_spacing).unwrap())
            .sum();
        let dots = PreparedSurfaceDots::build(&molecule, &style)
            .unwrap()
            .unwrap();
        assert!(dots.dots.len() < possible_samples);
        for dot in dots.dots {
            let owner = prepared
                .atoms
                .iter()
                .position(|atom| atom.atom_slot == dot.atom_slot)
                .unwrap();
            assert!(prepared.is_exposed(dot.center, owner));
        }
    }

    #[test]
    fn surface_dot_cache_key_tracks_density_but_ignores_material_changes() {
        let mut molecule = molecule();
        let mut style = Style {
            surface: true,
            ..Style::default()
        };
        let original = PreparedSurfaceDots::cache_key(&molecule, &style);
        molecule.color[0] = [0.1, 0.2, 0.3];
        molecule.selected[0] = true;
        assert_eq!(PreparedSurfaceDots::cache_key(&molecule, &style), original);
        style.surface_dot_spacing = 2.0;
        assert_ne!(PreparedSurfaceDots::cache_key(&molecule, &style), original);
    }

    #[test]
    fn oversized_grid_returns_a_resolution_diagnostic() {
        let mut molecule = molecule();
        molecule.atoms[0].pos = [2_000.0, 0.0, 0.0];
        let style = Style {
            surface: true,
            surface_spacing: 0.25,
            ..Style::default()
        };
        let SurfaceError::Budget(error) = PreparedSurface::build(&molecule, &style).unwrap_err()
        else {
            panic!("expected a recoverable surface budget error");
        };
        assert!(error.contains("0.250 Å spacing"));
        assert!(error.contains("4000000-sample limit"));
    }
}
