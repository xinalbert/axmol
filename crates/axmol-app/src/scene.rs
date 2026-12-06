//! Molecule data, style settings and orbit camera.
//!
//! The `Molecule` type is a render-friendly projection of the immutable
//! `axmol_core::Topology` + `axmol_core::CoordinateFrame` produced by the
//! existing `axmol-io` parsers; per-atom state (selection/visibility/colour)
//! lives here, not in the topology.

use std::collections::BTreeSet;

use axmol_core::{Atom, BondOrder, BondSource, ResidueKey};
use axmol_io::{ImportFormat, ImportedStructure};

use crate::{
    elements,
    surface::{SurfaceDrawMode, SurfaceKind},
};

/// The target's `connect_cutoff` default, read out of the `CSettingInfo` table
/// built by `___cxx_global_var_init` (row 182 = setting index 0xb6, `w0_f32`
/// 0.35) and confirmed as the value `_SettingGetIf(0xb6)` fetches inside
/// `ObjectMoleculeConnect` @0x24c054. The shipped `setting_help.csv` prints 0.4
/// for this setting; the binary value is authoritative. Label: observed.
pub const CONNECT_CUTOFF: f32 = 0.35;

/// One atom flattened for rendering (positions in model space, angstroms).
#[derive(Clone, Debug)]
// element_name / vdw are kept for tooltips and future surface styles.
#[allow(dead_code)]
pub struct AtomView {
    pub pos: [f32; 3],
    pub present: bool,
    pub symbol: String,
    pub element_name: String,
    pub z: u8,
    pub vdw: f32,
    pub radius: f32,
    pub name: String,
    pub residue: i32,
    pub residue_key: ResidueKey,
    pub residue_name: String,
    pub chain: char,
    pub chain_id: String,
}

/// Bond between two atom slots.
#[derive(Clone, Copy, Debug)]
pub struct BondView {
    pub a: usize,
    pub b: usize,
    pub order: BondOrder,
    pub source: BondSource,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Representation {
    Sticks,
    Spheres,
    Lines,
    Cartoon,
    Ribbon,
    Surface,
    Putty,
    WaterDots,
}

impl Representation {
    pub const ALL: [Self; 8] = [
        Self::Sticks,
        Self::Spheres,
        Self::Lines,
        Self::Cartoon,
        Self::Ribbon,
        Self::Surface,
        Self::Putty,
        Self::WaterDots,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sticks => "sticks",
            Self::Spheres => "spheres",
            Self::Lines => "lines",
            Self::Cartoon => "cartoon",
            Self::Ribbon => "ribbon",
            Self::Surface => "surface",
            Self::Putty => "putty",
            Self::WaterDots => "water_dots",
        }
    }

    pub const fn is_backbone(self) -> bool {
        matches!(self, Self::Cartoon | Self::Ribbon | Self::Putty)
    }
}

/// A loaded molecule plus its per-atom render state.
#[derive(Clone, Debug)]
pub struct Molecule {
    pub name: String,
    pub atoms: Vec<AtomView>,
    pub bonds: Vec<BondView>,
    pub explicit_bond_table: bool,
    pub draw_unbonded_xyz_atoms: bool,
    pub selected: Vec<bool>,
    pub highlight_selection: bool,
    pub visible: Vec<bool>,
    pub representation_masks: [Option<Vec<bool>>; Representation::ALL.len()],
    pub color: Vec<[f32; 3]>,
    pub explicit_color: Vec<bool>,
    pub center: [f32; 3],
    pub radius: f32,
}

impl Molecule {
    pub fn default_representation(
        &self,
        kind: Representation,
        cartoon: bool,
    ) -> (bool, Option<Vec<bool>>) {
        match kind {
            Representation::Cartoon => (cartoon, None),
            Representation::WaterDots => (self.atoms.iter().any(AtomView::is_water_oxygen), None),
            Representation::Sticks => {
                let mask: Vec<_> = self
                    .atoms
                    .iter()
                    .map(|atom| {
                        !crate::selection::is_water_residue(&atom.residue_name)
                            && (!cartoon
                                || !crate::selection::is_polymer_residue(&atom.residue_name))
                    })
                    .collect();
                let visible = mask.iter().any(|&show| show);
                let scoped = visible && !mask.iter().all(|&show| show);
                (visible && !scoped, scoped.then_some(mask))
            }
            _ => (false, None),
        }
    }

    pub fn representation_at(&self, style: &Style, kind: Representation, slot: usize) -> bool {
        self.representation_masks[kind as usize]
            .as_ref()
            .map_or_else(|| style.representation(kind), |mask| mask[slot])
    }

    pub fn has_representation(&self, style: &Style, kind: Representation) -> bool {
        self.representation_masks[kind as usize]
            .as_ref()
            .map_or_else(
                || style.representation(kind),
                |mask| mask.iter().any(|&show| show),
            )
    }

    /// Projects a topology + one frame into renderable form.
    #[must_use]
    pub fn from_structure(structure: &ImportedStructure, frame: usize, name: &str) -> Self {
        Self::from_frame(structure, structure.frames().get(frame), name)
    }

    pub fn from_frame(
        structure: &ImportedStructure,
        frame: Option<&axmol_core::CoordinateFrame>,
        name: &str,
    ) -> Self {
        let topo = structure.topology();
        let n = topo.atoms().len();
        let positions = viewport_positions(frame, n);
        let mut atoms = Vec::with_capacity(n);
        for (slot, atom) in topo.atoms().iter().enumerate() {
            let z = atom.element().atomic_number().unwrap_or(0);
            let (sym, nm) = if z == 0 {
                ("?", "unknown")
            } else {
                elements::by_atomic_number(z)
            };
            let res = topo.residue(atom.residue());
            let residue_number = res
                .and_then(|r| r.auth_sequence().or(r.label_sequence()))
                .and_then(axmol_core::ResidueNumber::numeric)
                .unwrap_or(0);
            let residue_name = res.map(|r| r.name().to_string()).unwrap_or_default();
            let chain_id = res
                .and_then(|r| topo.chain(r.chain()))
                .and_then(|c| c.auth_asym_id().or(c.label_asym_id()))
                .unwrap_or("");
            atoms.push(AtomView {
                pos: positions[slot].unwrap_or_default(),
                present: positions[slot].is_some(),
                symbol: sym.to_string(),
                element_name: nm.to_string(),
                z,
                vdw: elements::vdw_radius(z),
                radius: elements::display_radius(z),
                name: atom.name().to_string(),
                residue: residue_number,
                residue_key: atom.residue(),
                residue_name,
                chain: chain_id.chars().next().unwrap_or('?'),
                chain_id: chain_id.to_owned(),
            });
        }
        let bonds: Vec<BondView> = topo
            .bonds()
            .iter()
            .filter_map(|b| {
                let ia = topo.atom_index(b.atom_a())?.get();
                let ib = topo.atom_index(b.atom_b())?.get();
                Some(BondView {
                    a: ia,
                    b: ib,
                    order: b.order(),
                    source: b.source(),
                })
            })
            .collect();
        let explicit_bond_table = structure.has_explicit_bond_table();
        let mut mol = Molecule {
            name: name.to_string(),
            atoms,
            bonds,
            explicit_bond_table,
            draw_unbonded_xyz_atoms: structure.provenance().format() == ImportFormat::Xyz,
            selected: vec![false; n],
            highlight_selection: true,
            visible: vec![true; n],
            representation_masks: Default::default(),
            color: Vec::new(),
            explicit_color: vec![false; n],
            center: [0.0; 3],
            radius: 10.0,
        };
        mol.bonds.retain(|b| b.a < n && b.b < n);
        // A real molecule has about as many bonds as atoms. PDB files with no
        // (or almost no) CONECT records need distance-derived bonding, which is
        // also what the target does for files lacking connectivity.
        if !explicit_bond_table && mol.bonds.is_empty() {
            mol.bonds = infer_bonds(&mol.atoms, topo.atoms(), CONNECT_CUTOFF);
        } else if !explicit_bond_table && mol.bonds.len() * 4 < n {
            let mut have: Vec<(usize, usize)> = mol
                .bonds
                .iter()
                .map(|b| (b.a.min(b.b), b.a.max(b.b)))
                .collect();
            have.sort_unstable();
            have.dedup();
            for b in infer_bonds(&mol.atoms, topo.atoms(), CONNECT_CUTOFF) {
                let key = (b.a.min(b.b), b.a.max(b.b));
                if have.binary_search(&key).is_err() {
                    mol.bonds.push(b);
                }
            }
        }

        mol.color = mol
            .atoms
            .iter()
            .map(|a| elements::cpk_color(&a.symbol))
            .collect();
        mol.refresh_bounds();
        mol
    }

    fn refresh_bounds(&mut self) {
        if !self.atoms.iter().any(|atom| atom.present) {
            return;
        }
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for a in self.atoms.iter().filter(|atom| atom.present) {
            for k in 0..3 {
                mn[k] = mn[k].min(a.pos[k]);
                mx[k] = mx[k].max(a.pos[k]);
            }
        }
        self.center = [
            (mn[0] + mx[0]) * 0.5,
            (mn[1] + mx[1]) * 0.5,
            (mn[2] + mx[2]) * 0.5,
        ];
        let ext = [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]];
        self.radius = ext[0].max(ext[1]).max(ext[2]).max(1.0) * 0.5 + 3.0;
    }

    pub fn set_selection(&mut self, mask: Vec<bool>) {
        if mask.len() == self.selected.len() {
            self.selected = mask;
        }
    }

    pub fn highlighted(&self, slot: usize) -> bool {
        self.highlight_selection && self.selected[slot]
    }

    pub fn clear_selection(&mut self) {
        self.selected.fill(false);
    }

    pub fn set_visible_selected(&mut self, visible: bool) {
        for (i, sel) in self.selected.iter().enumerate() {
            if *sel {
                self.visible[i] = visible;
            }
        }
    }

    pub fn color_selected(&mut self, rgb: [f32; 3]) {
        for (i, sel) in self.selected.iter().enumerate() {
            if *sel {
                self.color[i] = rgb;
                self.explicit_color[i] = true;
            }
        }
    }

    pub fn color_all(&mut self, rgb: [f32; 3]) {
        self.color.fill(rgb);
        self.explicit_color.fill(true);
    }

    pub fn color_cpk(&mut self) {
        for (i, a) in self.atoms.iter().enumerate() {
            self.color[i] = elements::cpk_color(&a.symbol);
        }
        self.explicit_color.fill(true);
    }

    pub fn color_chain(&mut self) {
        self.color = self.chain_colors();
        self.explicit_color.fill(true);
    }

    pub fn chain_colors(&self) -> Vec<[f32; 3]> {
        let chains: BTreeSet<_> = self.atoms.iter().map(|a| a.chain_id.as_str()).collect();
        let palette: std::collections::HashMap<_, _> = chains
            .into_iter()
            .enumerate()
            .map(|(index, chain)| (chain, chain_color(index)))
            .collect();
        self.atoms
            .iter()
            .map(|atom| palette[atom.chain_id.as_str()])
            .collect()
    }

    pub fn selection_report(&self) -> String {
        let sel = self.selected.iter().filter(|b| **b).count();
        let vis = self.visible.iter().filter(|b| **b).count();
        format!(
            "{} atoms, {} bonds | selected {sel}, visible {vis}",
            self.atoms.len(),
            self.bonds.len()
        )
    }
}

impl AtomView {
    pub fn is_water_oxygen(&self) -> bool {
        self.z == 8 && crate::selection::is_water_residue(&self.residue_name)
    }
}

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

/// Bond capacity of an element, mirroring the clamp the target applies to
/// `AtomInfoGetExpectedValence` @0x1aee24 before bonding
/// (`cmp w0,#0x0` / `csel w8,#0x6,w0,lt` at 0x24c1dc-0x24c1e4 inside
/// `ObjectMoleculeConnect` @0x24bfb8): a declared valence is used, anything
/// negative or missing becomes 6. Label: observed.
fn max_bonds(z: u8) -> u8 {
    elements::max_bonds(z)
}

fn viewport_positions(
    frame: Option<&axmol_core::CoordinateFrame>,
    atom_count: usize,
) -> Vec<Option<[f32; 3]>> {
    let mut positions = vec![None; atom_count];
    if let Some(frame) = frame {
        for (index, position) in frame.present_positions() {
            if let Some(slot) = positions.get_mut(index.get()) {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "the viewport uses f32 and excludes non-finite results"
                )]
                let position = position.map(|coordinate| coordinate as f32);
                if position.iter().all(|value| value.is_finite()) {
                    *slot = Some(position);
                }
            }
        }
    }
    positions
}

/// Distance-based bonding, using the target's own rule.
///
/// `ObjectMoleculeConnect` @0x24bfb8 accepts a pair when
///
/// ```text
/// dist <= (vdw_i + vdw_j) / 2 + connect_cutoff
/// ```
///
/// built literally as `s1 = (vdw_i + vdw_j) * -0.5; s0 = dist + s1;
/// fcmp s0, s8` at 0x24c484-0x24c4a4, where the two radii are the f32 field at
/// atom+0x38 (the van der Waals radius from `_ElementTable` @0x414310) and s8 is
/// the `connect_cutoff` setting (index 182, read at 0x24c054 with
/// `_SettingGetIf`; binary default **0.35**). Two atoms closer than 1e-4
/// angstrom are skipped (0x24c464-0x24c474).
///
/// Three per-pair corrections are applied from the atomic-number byte at
/// atom+0x71 (0x24c498-0x24c4ec), all precomputed constants: hydrogen on either
/// side uses `connect_cutoff - 0.2`, and sulfur on the second side uses
/// `connect_cutoff + 0.2`. Finally each atom can only carry so many bonds: the
/// remaining-capacity byte array is decremented per accepted bond
/// (0x24c72c-0x24c75c).
///
/// Label: observed for the rule and constants, derived for the ordering (the
/// target's exact neighbour enumeration depends on `connect_mode`, which we
/// approximate with a plain all-pairs scan).
fn infer_bonds(atoms: &[AtomView], source: &[Atom], cutoff: f32) -> Vec<BondView> {
    let mut left: Vec<u8> = atoms.iter().map(|a| max_bonds(a.z)).collect();
    let mut out = Vec::new();
    for i in 0..atoms.len() {
        for j in (i + 1)..atoms.len() {
            if !atoms[i].present || !atoms[j].present || left[i] == 0 || left[j] == 0 {
                continue;
            }
            // Altloc labels describe mutually exclusive conformers within a
            // residue. Unlabelled atoms can belong to either conformer.
            if source[i].residue() == source[j].residue()
                && let (Some(a), Some(b)) = (
                    source[i].alternate_location(),
                    source[j].alternate_location(),
                )
                && a != b
            {
                continue;
            }
            let dx = atoms[i].pos[0] - atoms[j].pos[0];
            let dy = atoms[i].pos[1] - atoms[j].pos[1];
            let dz = atoms[i].pos[2] - atoms[j].pos[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            let dist = d2.sqrt();
            // 0x24c464: the pair must be at least 1e-4 angstrom apart
            if dist < 1e-4 {
                continue;
            }
            // 0x24c484: (vdw_i + vdw_j) * -0.5, added to the distance at 0x24c494
            let mean = (atoms[i].vdw + atoms[j].vdw) * 0.5;
            // 0x24c4ac-0x24c4b4: a hydrogen on one side and a hydrogen on the
            // other take the `b.ne` branch, so H-H pairs are never bonded no
            // matter how close they are.
            if atoms[i].z == 1 && atoms[j].z == 1 {
                continue;
            }
            if dist - mean <= bond_margin(atoms[i].z, atoms[j].z, cutoff) {
                out.push(BondView {
                    a: i,
                    b: j,
                    order: BondOrder::Single,
                    source: BondSource::GeometryInferred,
                });
                left[i] -= 1;
                left[j] -= 1;
            }
        }
    }
    out
}

/// The comparison value `s1` the target builds for one pair at
/// 0x24c4a4-0x24c4e8, i.e. how far past the mean van der Waals contact the
/// centre-to-centre distance may be. Read straight off the instruction chain:
///
/// * atom *i* is hydrogen (0x24c49c): the test is against `s11`, which is
///   `connect_cutoff - 0.2` (0x24c170-0x24c17c), and a second hydrogen on the
///   other side rejects the pair outright (0x24c4ac-0x24c4b4, so no H-H bond).
/// * otherwise `s1` starts at `connect_cutoff`, plus 0.2 if *j* is sulfur
///   (0x24c4c0-0x24c4d4), replaced by `s9 = connect_cutoff + 0.2` if *i* is
///   sulfur (0x24c4d8-0x24c4dc), and finally replaced by
///   `s11 = connect_cutoff - 0.2` if *j* is hydrogen (0x24c4e0-0x24c4e4), so
///   hydrogen beats sulfur.
///
/// Label: observed (the 0.2 offsets are the literal immediates 0x3e4ccccd,
/// 0xbe4ccccd and the `s9`/`s11` sums built at 0x24c150-0x24c17c).
pub(crate) fn bond_margin(zi: u8, zj: u8, cutoff: f32) -> f32 {
    if zi == 1 {
        return cutoff - 0.2;
    }
    let mut margin = cutoff;
    if zj == 16 || zi == 16 {
        margin = cutoff + 0.2;
    }
    if zj == 1 {
        margin = cutoff - 0.2;
    }
    margin
}

/// Rendering style (mirrors a subset of the target's settings table).
///
/// Defaults come from `tools/settings_table.tsv` — see MECHANICS.md for row
/// addresses. Values labelled "estimated" in MECHANICS.md are the ones whose
/// float field could not be confidently decoded (e.g. `ray_trace_frames`).
#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "representation visibility settings are independent toggles"
)]
pub struct Style {
    pub sticks: bool,
    pub spheres: bool,
    pub lines: bool,
    pub cartoon: bool,
    pub ribbon: bool,
    pub putty: bool,
    pub surface: bool,
    pub water_dots: bool,
    pub surface_kind: SurfaceKind,
    pub surface_draw_mode: SurfaceDrawMode,
    pub surface_spacing: f32,
    pub surface_dot_spacing: f32,
    pub gaussian_radius_scale: f32,
    pub gaussian_isovalue: f32,
    pub surface_opacity: f32,
    pub stick_radius: f32,
    pub sphere_scale: f32,
    pub line_width: f32,
    pub ambient: f32,
    pub direct: f32,
    pub reflect: f32,
    /// Specular power for the fixed lights (`power`, table row 12, default 1.0;
    /// the target's own help text calls it "controls how light is scattered").
    /// Exposed so `set power` behaves like the target, but `shade()` does not
    /// read it: the scattering rule behind it lives in the ray tracer, which was
    /// never decompiled, so wiring it to anything here would be a guess.
    /// Label: observed for the value, unused by this rebuild.
    pub power: f32,
    /// Specular exponent of the movable lights (`shininess`, table row 86).
    pub shininess: f32,
    pub specular: f32,
    pub background: [f32; 3],
    pub selection_color: [f32; 3],
}

impl Style {
    pub const fn representation(&self, kind: Representation) -> bool {
        match kind {
            Representation::Sticks => self.sticks,
            Representation::Spheres => self.spheres,
            Representation::Lines => self.lines,
            Representation::Cartoon => self.cartoon,
            Representation::Ribbon => self.ribbon,
            Representation::Putty => self.putty,
            Representation::Surface => self.surface,
            Representation::WaterDots => self.water_dots,
        }
    }

    pub const fn set_representation(&mut self, kind: Representation, visible: bool) {
        match kind {
            Representation::Sticks => self.sticks = visible,
            Representation::Spheres => self.spheres = visible,
            Representation::Lines => self.lines = visible,
            Representation::Cartoon => self.cartoon = visible,
            Representation::Ribbon => self.ribbon = visible,
            Representation::Putty => self.putty = visible,
            Representation::Surface => self.surface = visible,
            Representation::WaterDots => self.water_dots = visible,
        }
    }
}

impl Default for Style {
    /// Every numeric default below is the value stored in the target's
    /// `CSettingInfo` table by `___cxx_global_var_init` (0x19adac..0x1a0a00);
    /// the row number is the setting index. Evidence
    /// `ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0`;
    /// label: observed. `solvent_radius` (index 5) is the base for the `dots`
    /// and surface styles, `ambient` 8, `direct` 9, `stick_radius` 22,
    /// `line_width` 45, `specular` 85, `sphere_scale` 155, `reflect` 10.
    fn default() -> Self {
        Self {
            sticks: true,
            spheres: false,
            lines: false,
            cartoon: false,
            ribbon: false,
            putty: false,
            surface: false,
            water_dots: false,
            surface_kind: SurfaceKind::Ses,
            surface_draw_mode: SurfaceDrawMode::Solid,
            surface_spacing: 0.5,
            surface_dot_spacing: 1.0,
            gaussian_radius_scale: 0.60,
            gaussian_isovalue: 0.20,
            surface_opacity: 1.0,
            stick_radius: 0.25,
            sphere_scale: 1.0,
            line_width: 1.49,
            ambient: 0.14,
            direct: 0.45,
            reflect: 0.45,
            power: 1.0,
            shininess: 55.0,
            specular: 1.0,
            background: [0.0, 0.0, 0.0],
            selection_color: [0.9, 0.9, 0.25],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectionMode {
    #[default]
    Perspective,
    Orthographic,
}

impl ProjectionMode {
    pub fn is_perspective(self) -> bool {
        self == Self::Perspective
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Perspective => "perspective",
            Self::Orthographic => "orthographic",
        }
    }
}

pub(crate) const NEAR: f32 = 1.0e-3;

/// Orbit camera with distance in angstroms.
#[derive(Clone, Debug)]
pub struct Camera {
    /// Camera right, up and backward axes in model space.
    pub(super) axes: [[f32; 3]; 3],
    pub(super) target: Option<[f32; 3]>,
    pub distance: f32,
    pub zoom: f32,
    pub fov_deg: f32,
    pub projection: ProjectionMode,
    /// Screen-space offset in physical pixels, with positive Y down.
    pub pan: [f32; 2],
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            axes: Self::axes_from_angles(0.0, 0.2),
            target: None,
            distance: 60.0,
            zoom: 1.0,
            fov_deg: 20.0,
            projection: ProjectionMode::Perspective,
            pan: [0.0; 2],
        }
    }
}

impl Camera {
    pub fn fit(&mut self, radius: f32) {
        self.target = None;
        self.distance = (radius / (self.fov_deg.to_radians() * 0.5).tan()).max(10.0);
        self.zoom = 1.0;
        self.pan = [0.0; 2];
    }

    pub fn fit_at(&mut self, center: [f32; 3], radius: f32) {
        self.fit(radius);
        self.target = Some(center);
    }

    pub fn set_angles(&mut self, yaw: f32, pitch: f32) {
        self.axes = Self::axes_from_angles(yaw, pitch);
    }

    pub(super) fn set_orientation(&mut self, axes: [[f32; 3]; 3]) -> Result<(), String> {
        let [right, up, back] = axes;
        if !axes.into_iter().flatten().all(f32::is_finite)
            || axes
                .into_iter()
                .any(|axis| (dot(axis, axis) - 1.0).abs() > 0.001)
            || dot(right, up).abs() > 0.001
            || (dot(cross(right, up), back) - 1.0).abs() > 0.001
        {
            return Err("orientation requires three right-handed orthonormal axes".into());
        }
        self.axes = axes;
        Ok(())
    }

    fn axes_from_angles(yaw: f32, pitch: f32) -> [[f32; 3]; 3] {
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        [
            [cy, 0.0, -sy],
            [-sy * sp, cp, -cy * sp],
            [sy * cp, sp, cy * cp],
        ]
    }

    pub fn angles(&self) -> [f32; 2] {
        let [right, _, [x, y, z]] = self.axes;
        let horizontal = x.hypot(z);
        let yaw = if horizontal <= f32::EPSILON {
            (-right[2]).atan2(right[0])
        } else {
            x.atan2(z)
        };
        [yaw, y.atan2(horizontal)]
    }

    /// Rotates between two pointer positions in trackball radii from its center,
    /// with positive screen Y pointing down.
    pub fn orbit(&mut self, from: [f32; 2], to: [f32; 2]) -> bool {
        let start = trackball_point(from);
        let end = trackball_point(to);
        let axis = cross(start, end);
        let sine = dot(axis, axis).sqrt();
        let cosine = dot(start, end).clamp(-1.0, 1.0);
        let axis = if sine > f32::EPSILON {
            axis.map(|component| component / sine)
        } else if cosine < 0.0 {
            // Opposite rim points take the semicircle through the front pole.
            normalize(cross(start, [0.0, 0.0, 1.0]))
        } else {
            return false;
        };
        let world_axis = std::array::from_fn(|i| {
            axis[0] * self.axes[0][i] + axis[1] * self.axes[1][i] + axis[2] * self.axes[2][i]
        });
        // Turn the camera by the inverse rotation so the molecule follows the pointer.
        let rotate = |v| {
            let tangent = cross(world_axis, v);
            let along = dot(world_axis, v) * (1.0 - cosine);
            std::array::from_fn(|i| cosine * v[i] - sine * tangent[i] + along * world_axis[i])
        };
        let right = normalize(rotate(self.axes[0]));
        let up = normalize(cross(rotate(self.axes[2]), right));
        self.axes = [right, up, cross(right, up)];
        true
    }

    /// Focal length in physical pixels for this view height.
    pub(crate) fn focal_px(&self, h: f32) -> f32 {
        (h * 0.5) / (self.fov_deg.to_radians() * 0.5).tan().max(1e-3) / self.zoom
    }

    /// Orthographic scale matches perspective at the orbit target plane.
    pub(crate) fn projection_scale(&self, height: f32) -> f32 {
        let focal = self.focal_px(height);
        match self.projection {
            ProjectionMode::Perspective => focal,
            ProjectionMode::Orthographic => focal / self.distance,
        }
    }

    /// A finite clip range keeps orthographic depth linear on the GPU.
    pub(crate) fn far_clip(&self) -> f32 {
        match self.projection {
            ProjectionMode::Perspective => f32::INFINITY,
            ProjectionMode::Orthographic => (4.0 * self.distance).max(10_000.0),
        }
    }

    pub(crate) fn view_transform(&self, center: [f32; 3]) -> ViewTransform {
        let center = self.target.unwrap_or(center);
        let [right, up, back] = self.axes;
        ViewTransform {
            eye: std::array::from_fn(|i| center[i] + self.distance * back[i]),
            basis: [right, up, back.map(|component| -component)],
        }
    }

    /// Projects a model point to a screen position (physical pixels, y down)
    /// plus view-space depth. Returns None if the point is behind the camera.
    pub fn project(&self, p: [f32; 3], center: [f32; 3], w: f32, h: f32) -> Option<Screen> {
        let [vx, vy, vz] = self.view_transform(center).position(p);
        if vz <= NEAR || vz >= self.far_clip() {
            return None;
        }
        let mut scale = self.projection_scale(h);
        if self.projection.is_perspective() {
            scale /= vz;
        }
        Some(Screen {
            x: w * 0.5 + scale * vx + self.pan[0],
            y: h * 0.5 - scale * vy + self.pan[1],
            depth: vz,
        })
    }

    pub(crate) fn unproject(
        &self,
        [x, y]: [f32; 2],
        depth: f32,
        center: [f32; 3],
        [w, h]: [f32; 2],
    ) -> [f32; 3] {
        let transform = self.view_transform(center);
        let scale = self.projection_scale(h);
        let units_per_pixel = if self.projection.is_perspective() {
            depth
        } else {
            1.0
        } / scale;
        let [right, up, forward] = transform.basis;
        let vx = (x - w * 0.5 - self.pan[0]) * units_per_pixel;
        let vy = (h * 0.5 + self.pan[1] - y) * units_per_pixel;
        std::array::from_fn(|axis| {
            transform.eye[axis] + vx * right[axis] + vy * up[axis] + depth * forward[axis]
        })
    }
}

pub(super) fn fit_atoms(
    camera: &Camera,
    atoms: &[&AtomView],
    aspect: f32,
    orient: bool,
) -> Option<Camera> {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for atom in atoms {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(atom.pos[axis] - atom.radius);
            hi[axis] = hi[axis].max(atom.pos[axis] + atom.radius);
        }
    }
    let center = std::array::from_fn(|axis| lo[axis].midpoint(hi[axis]));
    let radius = atoms.iter().fold(0.0_f32, |radius, atom| {
        let offset = std::array::from_fn(|axis| atom.pos[axis] - center[axis]);
        radius.max(dot(offset, offset).sqrt() + atom.radius)
    });
    if atoms.is_empty() || !center.into_iter().all(f32::is_finite) || !radius.is_finite() {
        return None;
    }

    let mut camera = camera.clone();
    if orient && let Some(axes) = principal_axes(atoms, center) {
        camera.set_orientation(axes).ok()?;
    }
    let slope = (camera.fov_deg.to_radians() * 0.5).tan().max(1e-3) * aspect.min(1.0);
    let radius = radius * 1.1;
    let distance = if camera.projection.is_perspective() {
        // The limiting ray is tangent to the bounding sphere.
        (radius / slope).hypot(radius)
    } else {
        radius / slope
    };
    if !distance.is_finite() {
        return None;
    }
    camera.fit_at(center, radius);
    camera.distance = distance.max(10.0);
    Some(camera)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "unit eigenvectors fit in the f32 camera basis"
)]
fn principal_axes(atoms: &[&AtomView], origin: [f32; 3]) -> Option<[[f32; 3]; 3]> {
    // Center in f64 before computing the unweighted covariance of atom positions.
    let offset = |atom: &AtomView, axis: usize| f64::from(atom.pos[axis]) - f64::from(origin[axis]);
    let count = atoms.iter().map(|_| 1.0).sum::<f64>();
    let mean: [f64; 3] = std::array::from_fn(|axis| {
        atoms.iter().map(|atom| offset(atom, axis)).sum::<f64>() / count
    });
    let mut covariance = [[0.0; 3]; 3];
    for atom in atoms {
        let delta: [f64; 3] = std::array::from_fn(|axis| offset(atom, axis) - mean[axis]);
        for (i, row) in covariance.iter_mut().enumerate() {
            for (j, entry) in row.iter_mut().enumerate() {
                *entry += delta[i] * delta[j];
            }
        }
    }
    let trace = covariance[0][0] + covariance[1][1] + covariance[2][2];
    if trace <= f64::EPSILON {
        return None;
    }

    // Jacobi rotations diagonalize the symmetric 3×3 covariance matrix.
    let mut axes = [[1.0_f64, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..10 {
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let off = covariance[i][j];
            if off.abs() <= trace * 1e-12 {
                continue;
            }
            let delta = covariance[j][j] - covariance[i][i];
            let tangent = 2.0 * off / (delta + delta.hypot(2.0 * off).copysign(delta));
            let cosine = 1.0 / tangent.hypot(1.0);
            let sine = tangent * cosine;
            covariance[i][i] -= tangent * off;
            covariance[j][j] += tangent * off;
            covariance[i][j] = 0.0;
            covariance[j][i] = 0.0;
            let k = 3 - i - j;
            let [a, b] = [covariance[k][i], covariance[k][j]];
            covariance[k][i] = cosine * a - sine * b;
            covariance[i][k] = covariance[k][i];
            covariance[k][j] = sine * a + cosine * b;
            covariance[j][k] = covariance[k][j];
            let [a, b] = [axes[i], axes[j]];
            axes[i] = std::array::from_fn(|k| cosine * a[k] - sine * b[k]);
            axes[j] = std::array::from_fn(|k| sine * a[k] + cosine * b[k]);
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| covariance[b][b].total_cmp(&covariance[a][a]));
    let [right, up, _] = order.map(|index| {
        let direction = axes[index];
        let largest = direction
            .into_iter()
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(1.0);
        direction.map(|value| (value * 1.0_f64.copysign(largest)) as f32)
    });
    Some([right, up, cross(right, up)])
}

fn trackball_point([x, y]: [f32; 2]) -> [f32; 3] {
    let radius_squared = x * x + y * y;
    if radius_squared < 1.0 {
        [x, -y, (1.0 - radius_squared).sqrt()]
    } else {
        let radius = radius_squared.sqrt();
        [x / radius, -y / radius, 0.0]
    }
}

/// The camera basis has positive Z pointing into the scene.
pub(crate) struct ViewTransform {
    pub eye: [f32; 3],
    pub basis: [[f32; 3]; 3],
}

impl ViewTransform {
    pub fn position(&self, p: [f32; 3]) -> [f32; 3] {
        let rel = [p[0] - self.eye[0], p[1] - self.eye[1], p[2] - self.eye[2]];
        self.basis.map(|axis| dot(rel, axis))
    }
}

/// A projected vertex in physical pixels with view-space depth in angstroms.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).max(1e-9).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}
pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod camera_tests {
    use super::{Camera, Molecule, ProjectionMode, dot, fit_atoms};

    #[test]
    fn principal_axis_fit_respects_projection_and_narrow_aspect() {
        use axmol_io::{ImportFormat, import_text};
        let xyz = "4\ntilted rectangle\nC 14 26 10\nC 16 24 10\nC 6 14 10\nC 4 16 10\n";
        let result = import_text(ImportFormat::Xyz, xyz).unwrap();
        let mol = Molecule::from_structure(&result.structures()[0], 0, "tilted rectangle");
        let atoms = mol.atoms.iter().collect::<Vec<_>>();
        for projection in [ProjectionMode::Perspective, ProjectionMode::Orthographic] {
            let camera = Camera {
                projection,
                ..Camera::default()
            };
            let oriented = fit_atoms(&camera, &atoms, 0.4, true).unwrap();
            let diagonal = std::f32::consts::FRAC_1_SQRT_2;
            assert!(dot(oriented.axes[0], [diagonal, diagonal, 0.0]).abs() > 0.9999);
            assert!(oriented.axes[2][2].abs() > 0.9999);
            assert_eq!(oriented.target, Some([10.0, 20.0, 10.0]));
            let fitted = fit_atoms(&oriented, &atoms, 0.4, false).unwrap();
            assert_eq!(fitted.axes, oriented.axes);
            assert_eq!(fitted.projection, projection);
            for atom in &atoms {
                for basis in fitted.axes {
                    for sign in [-1.0, 1.0] {
                        let end = std::array::from_fn(|axis| {
                            atom.pos[axis] + sign * atom.radius * basis[axis]
                        });
                        let point = fitted.project(end, mol.center, 200.0, 500.0).unwrap();
                        assert!((0.0..200.0).contains(&point.x));
                        assert!((0.0..500.0).contains(&point.y));
                    }
                }
            }
        }
    }

    #[test]
    fn trackball_follows_drag_in_screen_coordinates() {
        let mut camera = Camera::default();
        let origin = [0.0; 3];
        let project = |camera: &Camera, point| camera.project(point, origin, 200.0, 200.0).unwrap();
        for pointer in [[0.25, 0.0], [-0.25, 0.0], [0.0, 0.25], [0.0, -0.25]] {
            camera.set_angles(0.0, 0.0);
            assert!(camera.orbit([0.0; 2], pointer));
            let screen = project(&camera, [0.0, 0.0, 10.0]);
            let [dx, dy] = [screen.x - 100.0, screen.y - 100.0];
            let direction = |delta: f32| {
                if delta.abs() < 1e-4 {
                    0.0
                } else {
                    delta.signum()
                }
            };
            assert_eq!(
                [dx, dy].map(|delta| direction(delta).to_bits()),
                pointer.map(|delta| direction(delta).to_bits())
            );
        }

        camera.set_angles(0.0, 0.0);
        let right = project(&camera, [10.0, 0.0, 0.0]);
        assert!(camera.orbit([1.0, 0.0], [1.0, 0.25]));
        let rolled = project(&camera, [10.0, 0.0, 0.0]);
        assert!(rolled.y > right.y && (rolled.depth - right.depth).abs() < 1e-4);
    }

    #[test]
    fn trackball_passes_both_poles_and_completes_repeated_turns() {
        let mut camera = Camera::default();
        camera.set_angles(0.0, 0.0);
        let origin = [0.0; 3];
        for _ in 0..20 {
            for [expected_y, expected_z] in [[1.0, 0.0], [0.0, -1.0], [-1.0, 0.0], [0.0, 1.0]] {
                assert!(camera.orbit([0.0; 2], [0.0, 1.0]));
                let view = camera.view_transform(origin);
                assert!((view.eye[1] / camera.distance - expected_y).abs() < 1e-5);
                assert!((view.eye[2] / camera.distance - expected_z).abs() < 1e-5);
                let right = camera
                    .project([10.0, 0.0, 0.0], origin, 200.0, 200.0)
                    .unwrap();
                assert!(right.x > 100.0);
                assert!((right.y - 100.0).abs() < 1e-4);
            }
        }
    }
}
