//! Molecule data, style settings and orbit camera.
//!
//! The `Molecule` type is a render-friendly projection of the immutable
//! `axmol_core::Topology` + `axmol_core::CoordinateFrame` produced by the
//! existing `axmol-io` parsers; per-atom state (selection/visibility/colour)
//! lives here, not in the topology.

use std::collections::{HashMap, HashSet};

use crate::commands::Color;

use axmol_core::{
    Atom, BondKind, BondOrder, BondSource, CoordinateAxis, CoordinateFrame, PositionAngstrom,
    ResidueKey,
};
use axmol_io::{ImportFormat, ImportedStructure};

use crate::{
    elements,
    representation::surface_fields::SurfaceFieldSource,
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
    // Derived from immutable topology; frame changes only replace coordinates.
    water_oxygen: bool,
    pub chain: char,
    pub chain_id: String,
}

/// Bond between two atom slots.
#[derive(Clone, Copy, Debug)]
pub struct BondView {
    pub a: usize,
    pub b: usize,
    pub order: BondOrder,
    pub kind: BondKind,
    pub source: BondSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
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

/// Optional per-atom colors from a property ramp.
#[derive(Clone, Copy, Debug, Default)]
pub struct PropertyColors {
    pub all: Option<[f32; 3]>,
    pub backbone: Option<[f32; 3]>,
    pub surface: Option<[f32; 3]>,
    /// Override the legacy precedence when a palette or material was applied later.
    pub priority: u16,
}

impl PropertyColors {
    const fn palette_bit(kind: Representation) -> u16 {
        1 << kind as u16
    }
    const fn material_bit(kind: Representation) -> u16 {
        1 << (8 + kind as u16)
    }

    pub fn prefer_palette(&mut self, kind: Representation) {
        self.clear_priority(kind);
        self.priority |= Self::palette_bit(kind);
    }

    pub fn prefer_material(&mut self, kind: Representation) {
        self.clear_priority(kind);
        self.priority |= Self::material_bit(kind);
    }

    pub fn clear_priority(&mut self, kind: Representation) {
        self.priority &= !(Self::palette_bit(kind) | Self::material_bit(kind));
    }

    pub fn resolve(
        &self,
        kind: Representation,
        palette: [f32; 3],
        material: Option<[f32; 3]>,
        property: Option<[f32; 3]>,
    ) -> [f32; 3] {
        let material_first = self.priority & Self::material_bit(kind) != 0;
        let palette_first = self.priority & Self::palette_bit(kind) != 0;
        if material_first && let Some(color) = material {
            color
        } else if palette_first {
            palette
        } else {
            property.or(material).unwrap_or(palette)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_none()
            && self.backbone.is_none()
            && self.surface.is_none()
            && self.priority == 0
    }

    pub fn valid_priority(priority: u16) -> bool {
        // Only these representations have an independent uniform color.
        const MASK: u16 = (1 << Representation::Sticks as u16)
            | (1 << Representation::Spheres as u16)
            | (1 << Representation::Lines as u16)
            | (1 << Representation::Cartoon as u16)
            | (1 << Representation::Surface as u16);
        priority & !(MASK | (MASK << 8)) == 0 && priority & (priority >> 8) == 0
    }
}

/// A surface field for the current molecular record, in atom slot order.
#[derive(Clone, Debug)]
pub struct SurfaceField {
    pub source: SurfaceFieldSource,
    pub mask: Vec<bool>,
    pub values: [f32; 3],
    pub colors: [[f32; 3]; 3],
}

impl SurfaceField {
    /// Bounds the unbatched MLP, ionizability and aromatic ring fields.
    pub const MAX_ATOMS: usize = 8192;

    pub fn valid_stops([low, middle, high]: [f32; 3]) -> bool {
        low.is_finite() && middle.is_finite() && high.is_finite() && low < middle && middle < high
    }
}

/// A loaded molecule plus its per-atom render state.
#[derive(Clone, Debug)]
pub struct Molecule {
    pub name: String,
    #[cfg(feature = "desktop")]
    pub topology_id: axmol_core::TopologyId,
    pub atoms: Vec<AtomView>,
    pub bonds: Vec<BondView>,
    pub explicit_bond_table: bool,
    pub draw_unbonded_atoms: bool,
    pub selected: Vec<bool>,
    pub highlight_selection: bool,
    pub visible: Vec<bool>,
    pub representation_masks: [Option<Vec<bool>>; Representation::ALL.len()],
    /// Residue-wide dashed Cartoon overrides in the active record's atom order.
    pub cartoon_dash: Option<Vec<bool>>,
    pub color: Vec<[f32; 3]>,
    pub explicit_color: Vec<bool>,
    pub property_colors: std::collections::BTreeMap<usize, PropertyColors>,
    pub stick_colors: std::collections::BTreeMap<usize, [f32; 3]>,
    pub lighting: std::collections::BTreeMap<usize, [Option<f32>; 5]>,
    pub surface_fields: Vec<SurfaceField>,
    pub center: [f32; 3],
    pub radius: f32,
}

impl Molecule {
    #[cfg(feature = "desktop")]
    pub fn copy_atom_overrides(&mut self, slot: usize, previous: &Self, old_slot: usize) {
        if let Some(&color) = previous.property_colors.get(&old_slot) {
            self.property_colors.insert(slot, color);
        }
        if let Some(&color) = previous.stick_colors.get(&old_slot) {
            self.stick_colors.insert(slot, color);
        }
        if let Some(&lighting) = previous.lighting.get(&old_slot) {
            self.lighting.insert(slot, lighting);
        }
    }

    #[cfg(feature = "desktop")]
    pub fn remap_cartoon_dash(&mut self, previous: &Self, previous_slots: &[Option<usize>]) {
        use std::collections::HashSet;

        self.cartoon_dash = previous.cartoon_dash.as_ref().and_then(|old| {
            let residues: HashSet<_> = self
                .atoms
                .iter()
                .zip(previous_slots)
                .filter_map(|(atom, slot)| {
                    slot.is_some_and(|slot| old[slot])
                        .then_some(atom.residue_key)
                })
                .collect();
            (!residues.is_empty()).then(|| {
                self.atoms
                    .iter()
                    .map(|atom| residues.contains(&atom.residue_key))
                    .collect()
            })
        });
    }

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
                        !crate::residue_class::is_water_residue(&atom.residue_name)
                            && (!cartoon
                                || !crate::residue_class::is_polymer_residue(&atom.residue_name))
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
        if structure.provenance().format() == ImportFormat::Gro
            && frame != 0
            && let Some(data) = structure.frames().get(frame)
        {
            let mut molecule = Self::from_frame(structure, structure.frames().first(), name);
            molecule.update_frame_positions(data);
            return molecule;
        }
        Self::from_frame(structure, structure.frames().get(frame), name)
    }

    /// Projects an inline or indexed frame, using frame one to infer fixed GRO bonds.
    ///
    /// # Errors
    ///
    /// Returns a read error if the indexed reference frame is unavailable.
    pub fn from_record_frame(
        structure: &ImportedStructure,
        frame: usize,
        data: &CoordinateFrame,
        name: &str,
    ) -> std::io::Result<Self> {
        if frame != 0
            && structure.provenance().format() == ImportFormat::Gro
            && structure.infers_missing_bonds()
        {
            let reference = structure.load_frame(0)?;
            let mut molecule = Self::from_frame(structure, Some(&reference), name);
            molecule.update_frame_positions(data);
            return Ok(molecule);
        }
        Ok(Self::from_frame(structure, Some(data), name))
    }

    /// Whether subsequent frames can use the same display connectivity.
    pub fn reuses_frame_bonds(structure: &ImportedStructure) -> bool {
        structure.provenance().format() == ImportFormat::Gro || !structure.infers_missing_bonds()
    }

    /// Updates coordinates and presence from a frame in the same atom-slot order.
    pub fn update_frame_positions(&mut self, frame: &CoordinateFrame) {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        if frame.present().count_present() != self.atoms.len() {
            for atom in &mut self.atoms {
                atom.present = false;
                atom.pos = [0.0; 3];
            }
        }
        for (index, position) in frame.present_positions() {
            let atom = &mut self.atoms[index.get()];
            let position = viewport_position(position);
            atom.present = position.is_some();
            atom.pos = position.unwrap_or_default();
            if let Some(position) = position {
                for k in 0..3 {
                    mn[k] = mn[k].min(position[k]);
                    mx[k] = mx[k].max(position[k]);
                }
            }
        }
        self.set_bounds(mn, mx);
    }

    pub fn from_frame(
        structure: &ImportedStructure,
        frame: Option<&CoordinateFrame>,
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
            let water_oxygen = z == 8 && crate::residue_class::is_water_residue(&residue_name);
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
                water_oxygen,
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
                    kind: b.kind(),
                    source: b.source(),
                })
            })
            .collect();
        let explicit_bond_table = structure.has_explicit_bond_table();
        let format = structure.provenance().format();
        let mut mol = Molecule {
            name: name.to_string(),
            #[cfg(feature = "desktop")]
            topology_id: topo.identity(),
            atoms,
            bonds,
            explicit_bond_table,
            draw_unbonded_atoms: draw_unbonded_atoms(format),
            selected: vec![false; n],
            highlight_selection: true,
            visible: vec![true; n],
            representation_masks: Default::default(),
            cartoon_dash: None,
            color: Vec::new(),
            explicit_color: vec![false; n],
            property_colors: std::collections::BTreeMap::new(),
            stick_colors: std::collections::BTreeMap::new(),
            lighting: std::collections::BTreeMap::new(),
            surface_fields: Vec::new(),
            center: [0.0; 3],
            radius: 10.0,
        };
        infer_missing_bond_views(&mut mol, structure);

        mol.color = mol
            .atoms
            .iter()
            .map(|a| elements::cpk_color(&a.symbol))
            .collect();
        mol.refresh_bounds();
        mol
    }

    fn refresh_bounds(&mut self) {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for a in self.atoms.iter().filter(|atom| atom.present) {
            for k in 0..3 {
                mn[k] = mn[k].min(a.pos[k]);
                mx[k] = mx[k].max(a.pos[k]);
            }
        }
        self.set_bounds(mn, mx);
    }

    fn set_bounds(&mut self, mn: [f32; 3], mx: [f32; 3]) {
        if mn[0] > mx[0] {
            self.center = [0.0; 3];
            self.radius = 10.0;
            return;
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
        self.color = self.palette(Color::Element);
        self.explicit_color.fill(true);
    }

    pub fn color_chain(&mut self) {
        self.color = self.chain_colors();
        self.explicit_color.fill(true);
    }

    pub fn chain_colors(&self) -> Vec<[f32; 3]> {
        self.palette(Color::Chain)
    }

    pub fn palette(&self, color: Color) -> Vec<[f32; 3]> {
        color.palette(
            self.atoms
                .iter()
                .map(|atom| (atom.z, atom.chain_id.as_str())),
        )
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
        self.water_oxygen
    }
}

/// Bond capacity of an element, mirroring the clamp the target applies to
/// `AtomInfoGetExpectedValence` @0x1aee24 before bonding
/// (`cmp w0,#0x0` / `csel w8,#0x6,w0,lt` at 0x24c1dc-0x24c1e4 inside
/// `ObjectMoleculeConnect` @0x24bfb8): a declared valence is used, anything
/// negative or missing becomes 6. Label: observed.
fn max_bonds(z: u8) -> u8 {
    elements::max_bonds(z)
}

fn infer_missing_bond_views(mol: &mut Molecule, structure: &ImportedStructure) {
    // PDB files with no (or almost no) CONECT records need distance-derived
    // bonding. Component templates can be sparse, so they do not satisfy the
    // legacy connectivity threshold on their own.
    if !structure.infers_missing_bonds() {
        return;
    }

    let topology = structure.topology();
    let suppressed: HashSet<_> = structure
        .suppressed_bonds()
        .iter()
        .filter_map(|&[a, b]| {
            let a = topology.atom_index(a)?.get();
            let b = topology.atom_index(b)?.get();
            Some((a.min(b), a.max(b)))
        })
        .collect();
    let mut template_atoms = vec![false; mol.atoms.len()];
    let mut bonded_hydrogens = HashSet::new();
    let existing: std::collections::HashSet<_> = mol
        .bonds
        .iter()
        .map(|bond| {
            for slot in [bond.a, bond.b] {
                if mol.atoms[slot].z == 1 && bond.kind == BondKind::Covalent {
                    bonded_hydrogens.insert(slot);
                }
            }
            if bond.source == BondSource::ComponentDictionary {
                template_atoms[bond.a] = true;
                template_atoms[bond.b] = true;
            }
            (bond.a.min(bond.b), bond.a.max(bond.b))
        })
        .collect();
    let inferred = infer_bonds(
        &mol.atoms,
        topology.atoms(),
        CONNECT_CUTOFF,
        &template_atoms,
        &suppressed,
        structure.provenance().format() == ImportFormat::Gro,
        &bonded_hydrogens,
    );
    mol.bonds.extend(
        inferred
            .into_iter()
            .filter(|bond| !existing.contains(&(bond.a, bond.b))),
    );
}

fn draw_unbonded_atoms(format: ImportFormat) -> bool {
    matches!(
        format,
        ImportFormat::Xyz
            | ImportFormat::Pdbqt
            | ImportFormat::Pqr
            | ImportFormat::CrystalCif
            | ImportFormat::Cml
            | ImportFormat::Maestro
            | ImportFormat::AmberTopology
            | ImportFormat::CharmmTopology
            | ImportFormat::Tpr
    )
}

fn viewport_positions(frame: Option<&CoordinateFrame>, atom_count: usize) -> Vec<Option<[f32; 3]>> {
    let mut positions = vec![None; atom_count];
    if let Some(frame) = frame {
        for (index, position) in frame.present_positions() {
            if let Some(slot) = positions.get_mut(index.get()) {
                *slot = viewport_position(position);
            }
        }
    }
    positions
}

fn viewport_position(position: PositionAngstrom) -> Option<[f32; 3]> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the viewport uses f32 and excludes non-finite results"
    )]
    let position = position.map(|coordinate| coordinate as f32);
    position
        .iter()
        .all(|value| value.is_finite())
        .then_some(position)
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
/// Enumerate nearby pairs with a spatial grid, then apply the existing greedy
/// valence limits in atom-slot order.
fn infer_bonds(
    atoms: &[AtomView],
    source: &[Atom],
    cutoff: f32,
    template_atoms: &[bool],
    suppressed: &HashSet<(usize, usize)>,
    gro: bool,
    bonded_hydrogens: &HashSet<usize>,
) -> Vec<BondView> {
    const SEARCH_PADDING: f64 = 0.01;
    let mut left: Vec<u8> = atoms.iter().map(|a| max_bonds(a.z)).collect();
    // An explicitly attached H must not compete with inferred heavy-atom connectivity.
    for &slot in bonded_hydrogens {
        left[slot] = 0;
    }
    let max_radius = atoms.iter().map(|atom| atom.vdw).fold(0.0, f32::max);
    // The sulfur correction gives the largest possible cutoff. Padding
    // includes pairs that pass because of f32 distance and radius rounding.
    let cell_width = f64::from(max_radius + bond_margin(16, 16, cutoff)) + SEARCH_PADDING;
    let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, atom) in atoms.iter().enumerate() {
        if atom.present && left[i] > 0 {
            cells
                .entry(bond_cell(atom.pos.map(f64::from), cell_width))
                .or_default()
                .push(i);
        }
    }

    let mut out = Vec::new();
    let mut candidates = Vec::new();
    for (i, atom) in atoms.iter().enumerate() {
        if !atom.present || left[i] == 0 {
            continue;
        }
        let position = atom.pos.map(f64::from);
        let reach = f64::from((atom.vdw + max_radius) * 0.5 + bond_margin(atom.z, 16, cutoff))
            + SEARCH_PADDING;
        let [min_x, min_y, min_z] = bond_cell(position.map(|axis| axis - reach), cell_width);
        let [max_x, max_y, max_z] = bond_cell(position.map(|axis| axis + reach), cell_width);
        candidates.clear();
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    for &j in cells.get(&[x, y, z]).into_iter().flatten() {
                        if i < j
                            && left[j] > 0
                            && bonds_by_distance(atoms, source, cutoff, template_atoms, gro, i, j)
                            && !suppressed.contains(&(i, j))
                        {
                            candidates.push(j);
                        }
                    }
                }
            }
        }
        // Slot order determines which pairs win when a valence limit is hit.
        candidates.sort_unstable();
        for &j in candidates.iter().take(usize::from(left[i])) {
            out.push(BondView {
                a: i,
                b: j,
                order: BondOrder::Single,
                kind: BondKind::Covalent,
                source: BondSource::GeometryInferred,
            });
            left[i] -= 1;
            left[j] -= 1;
        }
    }
    out
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "integer grid cells use floor and saturate extreme coordinates"
)]
fn bond_cell(position: [f64; 3], width: f64) -> [i32; 3] {
    position.map(|axis| (axis / width).floor() as i32)
}

fn bonds_by_distance(
    atoms: &[AtomView],
    source: &[Atom],
    cutoff: f32,
    template_atoms: &[bool],
    gro: bool,
    i: usize,
    j: usize,
) -> bool {
    let (a, b) = (&atoms[i], &atoms[j]);
    if a.z == 1 && b.z == 1 {
        return false;
    }
    let dx = a.pos[0] - b.pos[0];
    let dy = a.pos[1] - b.pos[1];
    let dz = a.pos[2] - b.pos[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let mean = (a.vdw + b.vdw) * 0.5;
    if distance < 1e-4 || distance - mean > bond_margin(a.z, b.z, cutoff) {
        return false;
    }
    if source[i].residue() != source[j].residue() {
        // A coordinate-only GRO has no molecule table. Permit polymer links,
        // but avoid joining separate solvent or ligand residues by contact.
        return !gro
            || (crate::residue_class::is_polymer_residue(&a.residue_name)
                && crate::residue_class::is_polymer_residue(&b.residue_name));
    }
    // Labelled alternative conformers in one residue are mutually exclusive.
    !(template_atoms[i] && template_atoms[j]
        || source[i]
            .alternate_location()
            .zip(source[j].alternate_location())
            .is_some_and(|(a, b)| a != b))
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
pub fn bond_margin(zi: u8, zj: u8, cutoff: f32) -> f32 {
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum BondValence {
    #[default]
    Offset,
    Symmetric,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum AromaticStyle {
    #[default]
    Dashed,
    Solid,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct BondDisplay {
    pub valence: BondValence,
    pub aromatic: AromaticStyle,
    /// Separation as a multiplier of the default lane spacing.
    pub spacing: f32,
}

impl BondDisplay {
    pub const SPACING: std::ops::RangeInclusive<f32> = 0.5..=3.0;
}

impl Default for BondDisplay {
    fn default() -> Self {
        Self {
            valence: BondValence::Offset,
            aromatic: AromaticStyle::Dashed,
            spacing: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum LineValenceMode {
    #[default]
    Screen,
    Symmetric,
    Offset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct BondAppearance {
    pub stick_valence_scale: f32,
    pub line_color: Option<[f32; 3]>,
    pub line_valence_mode: LineValenceMode,
    pub line_valence_size: f32,
}

impl BondAppearance {
    pub const STICK_SCALE: std::ops::RangeInclusive<f32> = 0.25..=3.0;
    pub const LINE_SIZE: std::ops::RangeInclusive<f32> = 0.01..=0.5;

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for BondAppearance {
    fn default() -> Self {
        Self {
            stick_valence_scale: 1.0,
            line_color: None,
            line_valence_mode: LineValenceMode::Screen,
            line_valence_size: 0.06,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(default, deny_unknown_fields))]
pub struct RepresentationMaterial {
    pub color: Option<[f32; 3]>,
    pub transparency: f32,
}

impl RepresentationMaterial {
    pub fn opacity(self) -> f32 {
        1.0 - self.transparency
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct LightRig {
    pub x: f32,
    pub y: f32,
    pub key: f32,
    pub fill: f32,
    pub rim: f32,
}

impl Default for LightRig {
    fn default() -> Self {
        Self {
            x: 0.4,
            y: 0.6,
            key: 1.0,
            fill: 0.0,
            rim: 0.0,
        }
    }
}

impl LightRig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn valid(self) -> bool {
        [self.x, self.y].iter().all(|v| (-2.0..=2.0).contains(v))
            && [self.key, self.fill, self.rim]
                .iter()
                .all(|v| (0.0..=2.0).contains(v))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct WaterDotStyle {
    pub radius: f32,
    pub material: RepresentationMaterial,
}

impl WaterDotStyle {
    pub const RADIUS: std::ops::RangeInclusive<f32> = 0.02..=2.0;

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for WaterDotStyle {
    fn default() -> Self {
        Self {
            radius: 0.20,
            material: RepresentationMaterial::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum HelixMode {
    #[default]
    Ribbon,
    Curved,
    Straight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum HelixProfile {
    #[default]
    Oval,
    Rectangle,
    Rounded,
    Dumbbell,
}

impl HelixProfile {
    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::Oval
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct HelixCylinder {
    pub mode: HelixMode,
    pub radius: f32,
}

impl Default for HelixCylinder {
    fn default() -> Self {
        Self {
            mode: HelixMode::Ribbon,
            radius: 2.25,
        }
    }
}

impl HelixCylinder {
    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct CartoonArrows {
    pub helices: bool,
    pub width: f32,
    pub length: f32,
}

impl CartoonArrows {
    #[cfg(feature = "desktop")]
    pub const WIDTH: std::ops::RangeInclusive<f32> = 0.75..=2.5;
    #[cfg(feature = "desktop")]
    pub const LENGTH: std::ops::RangeInclusive<f32> = 0.5..=1.5;

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for CartoonArrows {
    fn default() -> Self {
        Self {
            helices: false,
            width: 1.0,
            length: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct PuttyStyle {
    pub attribute: crate::scalar_color::ScalarField,
    pub radius_range: [f32; 2],
    pub power: f32,
}

impl PuttyStyle {
    pub const RADIUS: std::ops::RangeInclusive<f32> = 0.01..=5.0;
    pub const POWER: std::ops::RangeInclusive<f32> = 0.1..=5.0;
    pub const DEFAULT_RANGE: [f32; 2] = [0.2, 0.6];

    pub fn valid(&self) -> bool {
        let [min, max] = self.radius_range;
        Self::RADIUS.contains(&min)
            && Self::RADIUS.contains(&max)
            && min <= max
            && Self::POWER.contains(&self.power)
    }

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for PuttyStyle {
    fn default() -> Self {
        Self {
            attribute: crate::scalar_color::ScalarField::BFactor,
            radius_range: Self::DEFAULT_RANGE,
            power: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum BackboneRadialSegments {
    #[default]
    Eight,
    Sixteen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(deny_unknown_fields))]
pub struct BackboneSampling {
    pub longitudinal: u16,
    pub radial: BackboneRadialSegments,
}

impl BackboneSampling {
    pub const DEFAULT_LONGITUDINAL: u16 = 8;
    pub const LONGITUDINAL: std::ops::RangeInclusive<u16> = 4..=24;

    pub fn valid_longitudinal(value: u16) -> bool {
        Self::LONGITUDINAL.contains(&value) && value.is_multiple_of(2)
    }

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for BackboneSampling {
    fn default() -> Self {
        Self {
            longitudinal: Self::DEFAULT_LONGITUDINAL,
            radial: BackboneRadialSegments::Eight,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(default, deny_unknown_fields))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "orientation, centerline smoothing, strand cross-section and arrowheads are independent"
)]
pub struct CartoonStyle {
    pub oval_length: f32,
    pub oval_width: f32,
    #[cfg_attr(
        feature = "desktop",
        serde(skip_serializing_if = "HelixProfile::is_default")
    )]
    pub helix_profile: HelixProfile,
    #[cfg_attr(
        feature = "desktop",
        serde(skip_serializing_if = "HelixCylinder::is_default")
    )]
    pub helix_cylinder: HelixCylinder,
    pub rect_length: f32,
    pub rect_width: f32,
    pub loop_radius: f32,
    pub round_helices: bool,
    #[cfg_attr(feature = "desktop", serde(default))]
    pub flat_sheets: bool,
    #[cfg_attr(feature = "desktop", serde(default))]
    pub rectangular_sheets: bool,
    pub fancy_sheets: bool,
    #[cfg_attr(
        feature = "desktop",
        serde(skip_serializing_if = "CartoonArrows::is_default")
    )]
    pub arrowheads: CartoonArrows,
    #[cfg_attr(
        feature = "desktop",
        serde(skip_serializing_if = "PuttyStyle::is_default")
    )]
    pub putty: PuttyStyle,
    #[cfg_attr(
        feature = "desktop",
        serde(skip_serializing_if = "BackboneSampling::is_default")
    )]
    pub sampling: BackboneSampling,
}

impl Default for CartoonStyle {
    fn default() -> Self {
        Self {
            oval_length: 1.10,
            oval_width: 0.24,
            helix_profile: HelixProfile::Oval,
            helix_cylinder: HelixCylinder::default(),
            rect_length: 0.79,
            rect_width: 0.15,
            loop_radius: 0.24,
            round_helices: true,
            flat_sheets: true,
            rectangular_sheets: true,
            fancy_sheets: true,
            arrowheads: CartoonArrows::default(),
            putty: PuttyStyle::default(),
            sampling: BackboneSampling::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(default, deny_unknown_fields))]
pub struct RepresentationStyles {
    pub cartoon: CartoonStyle,
    pub cartoon_material: RepresentationMaterial,
    pub stick_material: RepresentationMaterial,
    pub sphere_material: RepresentationMaterial,
    pub stick_ball: bool,
    pub stick_ball_ratio: f32,
}

impl Default for RepresentationStyles {
    fn default() -> Self {
        Self {
            cartoon: CartoonStyle::default(),
            cartoon_material: RepresentationMaterial::default(),
            stick_material: RepresentationMaterial::default(),
            sphere_material: RepresentationMaterial::default(),
            stick_ball: false,
            stick_ball_ratio: 1.0,
        }
    }
}

impl RepresentationStyles {
    pub const CARTOON_SIZE: std::ops::RangeInclusive<f32> = 0.01..=5.0;
    pub const STICK_BALL_RATIO: std::ops::RangeInclusive<f32> = 0.05..=10.0;

    #[cfg(feature = "desktop")]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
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
    pub water_dot_style: WaterDotStyle,
    pub surface_kind: SurfaceKind,
    pub surface_draw_mode: SurfaceDrawMode,
    pub surface_spacing: f32,
    pub surface_dot_spacing: f32,
    pub gaussian_radius_scale: f32,
    pub gaussian_isovalue: f32,
    pub surface_opacity: f32,
    pub surface_color: Option<[f32; 3]>,
    pub bond_display: BondDisplay,
    pub bond_appearance: BondAppearance,
    pub representation_styles: RepresentationStyles,
    pub stick_radius: f32,
    pub sphere_scale: f32,
    pub line_width: f32,
    pub ambient: f32,
    pub lights: LightRig,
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
    pub fn representation_color(&self, kind: Representation) -> Option<[f32; 3]> {
        match kind {
            Representation::Surface => self.surface_color,
            Representation::Sticks => self.representation_styles.stick_material.color,
            Representation::Spheres => self.representation_styles.sphere_material.color,
            Representation::Lines => self.bond_appearance.line_color,
            Representation::Cartoon => self.representation_styles.cartoon_material.color,
            Representation::WaterDots => self.water_dot_style.material.color,
            _ => None,
        }
    }

    pub const fn lighting(&self) -> [f32; 5] {
        [
            self.ambient,
            self.direct,
            self.reflect,
            self.specular,
            self.shininess,
        ]
    }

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
            water_dot_style: WaterDotStyle::default(),
            surface_kind: SurfaceKind::Ses,
            surface_draw_mode: SurfaceDrawMode::Solid,
            surface_spacing: 0.5,
            surface_dot_spacing: 1.0,
            gaussian_radius_scale: 0.60,
            gaussian_isovalue: 0.20,
            surface_opacity: 1.0,
            surface_color: None,
            bond_display: BondDisplay::default(),
            bond_appearance: BondAppearance::default(),
            representation_styles: RepresentationStyles::default(),
            stick_radius: 0.25,
            sphere_scale: 1.0,
            line_width: 1.49,
            ambient: 0.14,
            lights: LightRig::default(),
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum ProjectionMode {
    #[default]
    Perspective,
    Orthographic,
}

impl ProjectionMode {
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Perspective, Self::Orthographic]
            .into_iter()
            .find(|mode| name.eq_ignore_ascii_case(mode.name()))
    }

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

pub const NEAR: f32 = 1.0e-3;

/// Orbit camera with distance in angstroms.
#[derive(Clone, Debug)]
pub struct Camera {
    /// Camera right, up and backward axes in model space.
    pub axes: [[f32; 3]; 3],
    pub target: Option<[f32; 3]>,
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

    pub fn set_orientation(&mut self, axes: [[f32; 3]; 3]) -> Result<(), String> {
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
        self.rotate_basis(world_axis, sine, cosine);
        true
    }

    /// Turns the view about a camera axis through the current camera target.
    ///
    /// # Errors
    /// Rejects non-finite angles.
    pub fn turn(&mut self, axis: CoordinateAxis, degrees: f32) -> Result<(), String> {
        if !degrees.is_finite() {
            return Err("turn angle must be finite".into());
        }
        let angle = degrees % 360.0;
        if angle != 0.0 {
            let axis = match axis {
                CoordinateAxis::X => self.axes[0],
                CoordinateAxis::Y => self.axes[1],
                CoordinateAxis::Z => self.axes[2],
            };
            let (sine, cosine) = angle.to_radians().sin_cos();
            self.rotate_basis(axis, sine, cosine);
        }
        Ok(())
    }

    fn rotate_basis(&mut self, world_axis: [f32; 3], sine: f32, cosine: f32) {
        let rotate = |v| {
            let tangent = cross(world_axis, v);
            let along = dot(world_axis, v) * (1.0 - cosine);
            std::array::from_fn(|i| cosine * v[i] - sine * tangent[i] + along * world_axis[i])
        };
        let right = normalize(rotate(self.axes[0]));
        let up = normalize(cross(rotate(self.axes[2]), right));
        self.axes = [right, up, cross(right, up)];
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

    pub fn unproject(
        &self,
        [x, y]: [f32; 2],
        depth: f32,
        center: [f32; 3],
        [w, h]: [f32; 2],
    ) -> [f32; 3] {
        let transform = self.view_transform(center);
        let units_per_pixel = self.units_per_pixel(depth, h);
        let [right, up, forward] = transform.basis;
        let vx = (x - w * 0.5 - self.pan[0]) * units_per_pixel;
        let vy = (h * 0.5 + self.pan[1] - y) * units_per_pixel;
        std::array::from_fn(|axis| {
            transform.eye[axis] + vx * right[axis] + vy * up[axis] + depth * forward[axis]
        })
    }

    /// Converts a pointer displacement in physical pixels to an Å displacement
    /// parallel to the screen at the given view-space depth.
    pub fn view_plane_offset(&self, [dx, dy]: [f32; 2], depth: f32, height: f32) -> [f64; 3] {
        let scale = f64::from(self.units_per_pixel(depth, height));
        let [right, up, _] = self.axes;
        std::array::from_fn(|axis| {
            (f64::from(dx) * f64::from(right[axis]) - f64::from(dy) * f64::from(up[axis])) * scale
        })
    }

    fn units_per_pixel(&self, depth: f32, height: f32) -> f32 {
        let scale = self.projection_scale(height);
        if self.projection.is_perspective() {
            depth / scale
        } else {
            1.0 / scale
        }
    }
}

pub fn fit_atoms(
    camera: &Camera,
    atoms: &[&AtomView],
    aspect: f32,
    orient: bool,
) -> Option<Camera> {
    let points = atoms.iter().map(|atom| FitPoint {
        position: atom.pos,
        radius: atom.radius,
    });
    let mut camera = fit_points(camera, points, aspect)?;
    if orient && let Some(axes) = principal_axes(atoms, camera.target?) {
        camera.set_orientation(axes).ok()?;
    }
    Some(camera)
}

#[derive(Clone, Copy, Debug)]
pub struct FitPoint {
    pub position: [f32; 3],
    pub radius: f32,
}

pub fn fit_points(
    camera: &Camera,
    points: impl Iterator<Item = FitPoint> + Clone,
    aspect: f32,
) -> Option<Camera> {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for point in points.clone() {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point.position[axis] - point.radius);
            hi[axis] = hi[axis].max(point.position[axis] + point.radius);
        }
    }
    let center = std::array::from_fn(|axis| lo[axis].midpoint(hi[axis]));
    if !center.into_iter().all(f32::is_finite) {
        return None;
    }
    let radius = points.fold(0.0_f32, |radius, point| {
        let offset = std::array::from_fn(|axis| point.position[axis] - center[axis]);
        radius.max(dot(offset, offset).sqrt() + point.radius)
    });
    let mut camera = camera.clone();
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
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod bond_tests {
    use super::*;

    #[test]
    fn gro_fallback_connects_atoms_within_ligands_without_joining_neighbors() {
        let imported = axmol_io::import_text(
            ImportFormat::Gro,
            concat!(
                "close ligand residues\n4\n",
                "    1LIG    C1x    1   0.000   0.000   0.000\n",
                "    1LIG    O1x    2  -0.140   0.000   0.000\n",
                "    2LIG    C1x    3   0.180   0.000   0.000\n",
                "    2LIG    O1x    4   0.320   0.000   0.000\n",
                "2 2 2\n",
            ),
        )
        .unwrap();
        let molecule = Molecule::from_structure(&imported.structures()[0], 0, "two ligands");
        let pairs: Vec<_> = molecule.bonds.iter().map(|bond| (bond.a, bond.b)).collect();
        assert_eq!(pairs, [(0, 1), (2, 3)]);
    }

    #[test]
    fn spatial_bond_search_preserves_atom_order_and_exclusions() {
        let imported = axmol_io::import_text(
            ImportFormat::Xyz,
            concat!(
                "9\nneighboring cells\n",
                "H -0.2 -0.2 -0.2\n",
                "O 0.3 0.3 0.3\n",
                "O -1.1 -0.2 -0.2\n",
                "H 0.3 0.3 1.2\n",
                "C 20 0 0\n",
                "O 21.2 0 0\n",
                "H 22.1 0 0\n",
                "S -12 3.1 6.4\n",
                "S -12 5.25 6.4\n",
            ),
        )
        .unwrap();
        let structure = &imported.structures()[0];
        let mut mol = Molecule::from_structure(structure, 0, "neighboring cells");
        assert_eq!((mol.bonds[0].a, mol.bonds[0].b), (0, 1));
        mol.atoms[5].present = false;
        let atoms = &mol.atoms;
        let source = structure.topology().atoms();
        let template = [false; 9];
        let suppressed = HashSet::from([(0, 1)]);
        let mut left: Vec<_> = atoms.iter().map(|atom| max_bonds(atom.z)).collect();
        let mut expected = Vec::new();
        for i in 0..atoms.len() {
            for j in i + 1..atoms.len() {
                if atoms[i].present
                    && atoms[j].present
                    && left[i] > 0
                    && left[j] > 0
                    && !suppressed.contains(&(i, j))
                    && bonds_by_distance(atoms, source, CONNECT_CUTOFF, &template, false, i, j)
                {
                    expected.push((i, j));
                    left[i] -= 1;
                    left[j] -= 1;
                }
            }
        }
        assert_eq!(expected.first(), Some(&(0, 2)));
        assert!(expected.contains(&(7, 8)));
        let actual: Vec<_> = infer_bonds(
            atoms,
            source,
            CONNECT_CUTOFF,
            &template,
            &suppressed,
            false,
            &HashSet::new(),
        )
        .iter()
        .map(|bond| (bond.a, bond.b))
        .collect();
        assert_eq!(actual, expected);
    }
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
