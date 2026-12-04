//! Molecule data, style settings and orbit camera.
//!
//! The `Molecule` type is a render-friendly projection of the immutable
//! `axmol_core::Topology` + `axmol_core::CoordinateFrame` produced by the
//! existing `axmol-io` parsers; per-atom state (selection/visibility/colour)
//! lives here, not in the topology.

use axmol_core::{BondOrder, ResidueKey};
use axmol_io::ImportedStructure;

use crate::elements;

/// The target's `connect_cutoff` default, read out of the CSettingInfo table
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
// order is kept for future double-/triple-bond rendering.
#[allow(dead_code)]
pub struct BondView {
    pub a: usize,
    pub b: usize,
    pub order: BondOrder,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Representation {
    Sticks,
    Spheres,
    Lines,
    Cartoon,
    Ribbon,
}

impl Representation {
    pub const ALL: [Self; 5] = [
        Self::Sticks,
        Self::Spheres,
        Self::Lines,
        Self::Cartoon,
        Self::Ribbon,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sticks => "sticks",
            Self::Spheres => "spheres",
            Self::Lines => "lines",
            Self::Cartoon => "cartoon",
            Self::Ribbon => "ribbon",
        }
    }

    pub const fn is_backbone(self) -> bool {
        matches!(self, Self::Cartoon | Self::Ribbon)
    }
}

/// A loaded molecule plus its per-atom render state.
#[derive(Clone, Debug)]
pub struct Molecule {
    pub name: String,
    pub atoms: Vec<AtomView>,
    pub bonds: Vec<BondView>,
    pub explicit_bond_table: bool,
    pub selected: Vec<bool>,
    pub visible: Vec<bool>,
    pub representation_masks: [Option<Vec<bool>>; Representation::ALL.len()],
    pub color: Vec<[f32; 3]>,
    pub center: [f32; 3],
    pub radius: f32,
}

impl Molecule {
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
        let topo = structure.topology();
        let n = topo.atoms().len();
        let mut positions = vec![None; n];
        if let Some(fr) = structure.frames().get(frame) {
            for (idx, p) in fr.present_positions() {
                let s = idx.get();
                if s < n {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "the viewport uses f32; non-finite results are excluded"
                    )]
                    let pos = [p[0] as f32, p[1] as f32, p[2] as f32];
                    if pos.iter().all(|value| value.is_finite()) {
                        positions[s] = Some(pos);
                    }
                }
            }
        }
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
                .and_then(|sn| sn.numeric())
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
        let mut bonds: Vec<BondView> = topo
            .bonds()
            .iter()
            .filter_map(|b| {
                let ia = topo.atom_index(b.atom_a())?.get();
                let ib = topo.atom_index(b.atom_b())?.get();
                Some(BondView {
                    a: ia,
                    b: ib,
                    order: b.order(),
                })
            })
            .collect();
        // Files without CONECT records get distance-derived bonds, using the
        // target's own rule and its `connect_cutoff` default of 0.35 A
        // (ObjectMoleculeConnect @0x24bfb8, setting index 182).
        let explicit_bond_table = structure.has_explicit_bond_table();
        if !explicit_bond_table && bonds.is_empty() {
            bonds = infer_bonds(&atoms, CONNECT_CUTOFF);
        }
        let mut mol = Molecule {
            name: name.to_string(),
            atoms,
            bonds,
            explicit_bond_table,
            selected: vec![false; n],
            visible: vec![true; n],
            representation_masks: Default::default(),
            color: Vec::new(),
            center: [0.0; 3],
            radius: 10.0,
        };
        mol.bonds.retain(|b| b.a < n && b.b < n);
        // A real molecule has about as many bonds as atoms. PDB files with no
        // (or almost no) CONECT records need distance-derived bonding, which is
        // also what the target does for files lacking connectivity.
        if !explicit_bond_table && !mol.bonds.is_empty() && mol.bonds.len() * 4 < n {
            let mut have: Vec<(usize, usize)> = mol
                .bonds
                .iter()
                .map(|b| (b.a.min(b.b), b.a.max(b.b)))
                .collect();
            have.sort_unstable();
            have.dedup();
            for b in infer_bonds(&mol.atoms, CONNECT_CUTOFF) {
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

    #[allow(dead_code)]
    pub fn clear_selection(&mut self) {
        self.selected = vec![false; self.atoms.len()];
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
            }
        }
    }

    pub fn color_cpk(&mut self) {
        for (i, a) in self.atoms.iter().enumerate() {
            self.color[i] = elements::cpk_color(&a.symbol);
        }
    }

    pub fn color_chain(&mut self) {
        let palette = chain_palette();
        let mut chains: Vec<char> = self.atoms.iter().map(|a| a.chain).collect();
        chains.sort_unstable();
        chains.dedup();
        for (i, a) in self.atoms.iter().enumerate() {
            let idx = chains.iter().position(|c| *c == a.chain).unwrap_or(0);
            self.color[i] = palette[idx % palette.len()];
        }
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

fn chain_palette() -> Vec<[f32; 3]> {
    vec![
        [0.95, 0.35, 0.35],
        [0.35, 0.75, 0.95],
        [0.45, 0.85, 0.45],
        [0.95, 0.75, 0.30],
        [0.80, 0.45, 0.90],
        [0.40, 0.85, 0.80],
        [0.95, 0.55, 0.75],
        [0.70, 0.75, 0.35],
    ]
}

/// Bond capacity of an element, mirroring the clamp the target applies to
/// `AtomInfoGetExpectedValence` @0x1aee24 before bonding
/// (`cmp w0,#0x0` / `csel w8,#0x6,w0,lt` at 0x24c1dc-0x24c1e4 inside
/// `ObjectMoleculeConnect` @0x24bfb8): a declared valence is used, anything
/// negative or missing becomes 6. Label: observed.
fn max_bonds(z: u8) -> u8 {
    elements::max_bonds(z)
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
fn infer_bonds(atoms: &[AtomView], cutoff: f32) -> Vec<BondView> {
    let mut left: Vec<u8> = atoms.iter().map(|a| max_bonds(a.z)).collect();
    let mut out = Vec::new();
    for i in 0..atoms.len() {
        for j in (i + 1)..atoms.len() {
            if !atoms[i].present || !atoms[j].present || left[i] == 0 || left[j] == 0 {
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
///   sulfur (0x24c4d8-0x24c4dc), and finally replaced by `s11 = connect_cutoff
///   - 0.2` if *j* is hydrogen (0x24c4e0-0x24c4e4) - the last select wins, so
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
pub struct Style {
    pub sticks: bool,
    pub spheres: bool,
    pub lines: bool,
    pub cartoon: bool,
    pub ribbon: bool,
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
        }
    }

    pub const fn set_representation(&mut self, kind: Representation, visible: bool) {
        match kind {
            Representation::Sticks => self.sticks = visible,
            Representation::Spheres => self.spheres = visible,
            Representation::Lines => self.lines = visible,
            Representation::Cartoon => self.cartoon = visible,
            Representation::Ribbon => self.ribbon = visible,
        }
    }
}

impl Default for Style {
    /// Every numeric default below is the value stored in the target's
    /// CSettingInfo table by `___cxx_global_var_init` (0x19adac..0x1a0a00);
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

/// Orbit camera around `Molecule::center`. Yaw spins around +Y; pitch tilts
/// around the local right axis; `distance` is camera-to-target in Angstroms.
#[derive(Clone, Debug)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub zoom: f32,
    pub fov_deg: f32,
    pub pan: [f32; 2],
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.2,
            distance: 60.0,
            zoom: 1.0,
            fov_deg: 20.0,
            pan: [0.0; 2],
        }
    }
}

impl Camera {
    pub fn fit(&mut self, radius: f32) {
        self.distance = (radius / (self.fov_deg.to_radians() * 0.5).tan()).max(10.0);
        self.zoom = 1.0;
        self.pan = [0.0; 2];
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw += dx;
        self.pitch = (self.pitch + dy).clamp(-1.5, 1.5);
    }

    /// Camera position relative to the target (spherical orbit).
    fn offset(&self) -> [f32; 3] {
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        [
            self.distance * sy * cp,
            self.distance * sp,
            self.distance * cy * cp,
        ]
    }

    pub fn eye_at(&self, center: [f32; 3]) -> [f32; 3] {
        let o = self.offset();
        [center[0] + o[0], center[1] + o[1], center[2] + o[2]]
    }

    /// Focal length in physical pixels for this view height.
    pub(crate) fn focal_px(&self, h: f32) -> f32 {
        (h * 0.5) / (self.fov_deg.to_radians() * 0.5).tan().max(1e-3) / self.zoom
    }

    pub(crate) fn view_transform(&self, center: [f32; 3]) -> ViewTransform {
        let eye = self.eye_at(center);
        let fwd = normalize([center[0] - eye[0], center[1] - eye[1], center[2] - eye[2]]);
        let up_hint = [0.0f32, 1.0, 0.0];
        let right = normalize(cross(fwd, up_hint));
        let up = cross(right, fwd);
        ViewTransform {
            eye,
            basis: [right, up, fwd],
        }
    }

    /// Projects a model point to a screen position (physical pixels, y down)
    /// plus view-space depth. Returns None if the point is behind the camera.
    pub fn project(&self, p: [f32; 3], center: [f32; 3], w: f32, h: f32) -> Option<Screen> {
        let [vx, vy, vz] = self.view_transform(center).position(p);
        if vz <= 1e-3 {
            return None;
        }
        let focal = self.focal_px(h);
        Some(Screen {
            x: w * 0.5 + focal * vx / vz + self.pan[0],
            y: h * 0.5 - focal * vy / vz + self.pan[1],
            depth: vz,
        })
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
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
