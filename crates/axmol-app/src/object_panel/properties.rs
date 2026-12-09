//! Property ramp commands, snapshot assignment, and desktop controls.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axmol_app::{
    commands::Color,
    jobs::{Cancellation, Job},
    representation::{
        property_color::{Property, Ramp, template_charges},
        surface_fields::{SpatialField, SurfaceFieldSource},
    },
    scene::{Molecule, SurfaceField},
};
use axmol_core::{CoordinateFrame, ResidueKey};
use axmol_io::ImportedStructure;

use super::{AxmolApp, Command, NodeId, ObjectPatch, ScenePatch, SceneTarget, find_object_view};

pub(crate) const HELP: &[&str] = &[
    "color_property surface|all FIELD [LOW MID HIGH LOW_COLOR MID_COLOR HIGH_COLOR] [, TARGET]",
    "Fields: aromaticity, partial_charge, formal_charge, residue_charge, hydrophobicity, ionizability, sasa.",
    "Surface fields: mlp, aromatic_face_edge, coulombic (imported charges or ff14SB), ionizable_surface, surface_sasa.",
    "Use three increasing values and three HEX or named colors, or omit all six to use the field preset.",
    "color_property surface|all clear [, TARGET]   restore ordinary colors",
    "Example: color_property surface hydrophobicity -4.5 0 4.5 #2563A6 #F5F5F5 #AA581F, #1",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Surface,
    All,
}

impl Scope {
    const fn name(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::All => "all",
        }
    }
}

const PALETTES: [(&str, [[u8; 3]; 3]); 5] = [
    (
        "Blue · White · Orange",
        [[37, 99, 166], [245, 245, 245], [170, 88, 31]],
    ),
    (
        "Red · White · Blue",
        [[203, 53, 58], [247, 247, 247], [36, 96, 177]],
    ),
    (
        "Gray · Lilac · Purple",
        [[171, 177, 184], [203, 176, 232], [111, 49, 165]],
    ),
    (
        "Navy · Teal · Yellow",
        [[35, 56, 118], [35, 166, 154], [250, 213, 67]],
    ),
    (
        "Blue · Gray · Orange",
        [[41, 98, 182], [200, 202, 204], [224, 117, 27]],
    ),
];

fn defaults(field: Property) -> ([f64; 3], usize) {
    match field {
        Property::Aromaticity => ([0.0, 0.5, 1.0], 2),
        Property::PartialCharge => ([-0.5, 0.0, 0.5], 1),
        Property::FormalCharge
        | Property::ResidueCharge
        | Property::Ionizability
        | Property::IonizableSurface => ([-1.0, 0.0, 1.0], 1),
        Property::Hydrophobicity => ([-4.5, 0.0, 4.5], 0),
        Property::Sasa | Property::SurfaceSasa => ([0.0, 40.0, 100.0], 3),
        Property::Coulombic => ([-10.0, 0.0, 10.0], 1),
        Property::Mlp => ([-20.0, 0.0, 20.0], 0),
        Property::AromaticFaceEdge => ([-1.0, 0.0, 1.0], 4),
    }
}

fn linear(rgb: [u8; 3]) -> [f32; 3] {
    let Color::Solid(color) = Color::from_srgb(rgb) else {
        unreachable!()
    };
    color
}

#[derive(Clone, Copy)]
pub(crate) struct PropertyCommand<'a> {
    target: SceneTarget<'a>,
    scope: Scope,
    assignment: Option<(Property, Ramp)>,
}

impl<'a> PropertyCommand<'a> {
    pub(crate) fn parse(text: &'a str) -> Result<Self, String> {
        let (settings, target) = text
            .split_once(',')
            .map_or((text, "active"), |(options, target)| {
                (options, target.trim())
            });
        let words: Vec<_> = settings.split_whitespace().collect();
        let [scope, field, rest @ ..] = words.as_slice() else {
            return Err(HELP[0].into());
        };
        let scope = match *scope {
            "surface" => Scope::Surface,
            "all" => Scope::All,
            _ => return Err("property color scope must be surface or all".into()),
        };
        let target = SceneTarget::parse(target)?;
        if *field == "clear" && rest.is_empty() {
            return Ok(Self {
                target,
                scope,
                assignment: None,
            });
        }
        let field_name = match *field {
            "aromatic" => "aromaticity",
            "charge" if scope == Scope::Surface => "coulombic",
            "charge" => "partial_charge",
            "hydrophobic" => "hydrophobicity",
            "sas" => "sasa",
            field => field,
        };
        let field = Property::ALL
            .into_iter()
            .find(|property| property.name() == field_name)
            .ok_or_else(|| format!("unknown color property {field}; use help color_property"))?;
        let ramp = match rest {
            [] => {
                let (values, palette) = defaults(field);
                Ramp {
                    values,
                    colors: PALETTES[palette].1.map(linear),
                }
            }
            [low, mid, high, a, b, c] => {
                let threshold = |text: &str| text.parse().map_err(|_| "invalid ramp threshold");
                Ramp {
                    values: [threshold(low)?, threshold(mid)?, threshold(high)?],
                    colors: [
                        crate::color_input::parse(a)?,
                        crate::color_input::parse(b)?,
                        crate::color_input::parse(c)?,
                    ],
                }
            }
            _ => return Err(HELP[0].into()),
        };
        ramp.validate()?;
        if scope == Scope::All && field.surface_only() {
            return Err(format!("{} applies to Surface", field.label()));
        }
        Ok(Self {
            target,
            scope,
            assignment: Some((field, ramp)),
        })
    }

    pub(crate) fn console_text(self) -> String {
        let target = self.target.console_text();
        let scope = self.scope.name();
        let Some((field, ramp)) = self.assignment else {
            return format!("color_property {scope} clear, {target}");
        };
        let [low, mid, high] = ramp.values;
        let [a, b, c] = ramp.colors.map(|rgb| {
            let [r, g, b, _] = crate::color_input::to_color32(rgb).to_array();
            format!("#{r:02X}{g:02X}{b:02X}")
        });
        format!(
            "color_property {scope} {} {low} {mid} {high} {a} {b} {c}, {target}",
            field.name()
        )
    }
}

type Scopes = Vec<(NodeId, Vec<bool>)>;
type Updates = Vec<(usize, Option<[f32; 3]>)>;
type BackboneUpdates = BTreeMap<ResidueKey, Option<[f32; 3]>>;

struct Input {
    node: NodeId,
    record: usize,
    key: crate::ObjectKey,
    frame: Arc<CoordinateFrame>,
    structure: ImportedStructure,
    molecule: Molecule,
    selected: Vec<bool>,
}

struct ResultRow {
    node: NodeId,
    record: usize,
    key: crate::ObjectKey,
    frame: Arc<CoordinateFrame>,
    colors: Updates,
    backbone: BackboneUpdates,
    potential: Option<SurfaceField>,
    charge_note: Option<String>,
}

pub(crate) struct Pending {
    targets: Vec<NodeId>,
    scope: Scope,
    job: Job<Result<Vec<ResultRow>, String>>,
}

impl Pending {
    pub(crate) fn cancel(&self) {
        self.job.cancel();
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "validated finite values uploaded as f32"
)]
fn coulombic_charges(input: &Input) -> Result<(Vec<f32>, String), String> {
    let count = input.molecule.atoms.len();
    if let Some(record) = input.structure.record()
        && record
            .atoms
            .iter()
            .any(|atom| atom.partial_charge.is_some())
    {
        let charges: Option<Vec<_>> = record
            .atoms
            .iter()
            .map(|atom| {
                atom.partial_charge
                    .map(|charge| charge as f32)
                    .filter(|charge| charge.is_finite())
            })
            .collect();
        let charges = charges
            .filter(|charges| charges.len() == count)
            .ok_or("Coulombic requires a complete set of imported partial charges; use PQR")?;
        return Ok((charges, "using imported partial charges".into()));
    }
    let (charges, assigned) = template_charges(&input.structure);
    if assigned == 0 {
        return Err(
            "Coulombic needs a supported protein or imported partial charges (such as PQR)".into(),
        );
    }
    Ok((
        charges,
        format!(
            "using ff14SB template charges for {assigned}/{count} atoms; unsupported atoms contribute no charge"
        ),
    ))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "GPU ramp uses finite f32 values"
)]
fn surface_field(
    input: &Input,
    field: Property,
    ramp: Ramp,
    cancel: &Cancellation,
) -> Result<(SurfaceField, Option<String>), String> {
    let values = ramp.values.map(|value| value as f32);
    if !SurfaceField::valid_stops(values) {
        return Err("surface field thresholds must remain distinct and finite on the GPU".into());
    }
    let (source, note) = if field == Property::Coulombic {
        let (charges, note) = coulombic_charges(input)?;
        (
            SurfaceFieldSource::Coulombic(charges),
            Some(format!("{}: {note}", input.molecule.name)),
        )
    } else {
        let method = match field {
            Property::Mlp => SpatialField::Mlp,
            Property::AromaticFaceEdge => SpatialField::AromaticFaceEdge,
            Property::IonizableSurface => SpatialField::IonizableSurface,
            Property::SurfaceSasa => SpatialField::SurfaceSasa,
            _ => return Err("expected a spatial surface field".into()),
        };
        (method.prepare(&input.molecule, cancel)?, None)
    };
    Ok((
        SurfaceField {
            source,
            mask: input.selected.clone(),
            values,
            colors: ramp.colors,
        },
        note,
    ))
}

fn evaluate(
    inputs: Vec<Input>,
    assignment: Option<(Property, Ramp)>,
    scope: Scope,
    cancel: &Cancellation,
) -> Result<Vec<ResultRow>, String> {
    let mut result = Vec::new();
    for input in inputs {
        cancel.check()?;
        let mut backbone = BTreeMap::new();
        let mut potential = None;
        let mut charge_note = None;
        let colors: Updates =
            if let Some((field, ramp)) = assignment.filter(|(field, _)| field.surface_only()) {
                let (field, note) = surface_field(&input, field, ramp, cancel)?;
                potential = Some(field);
                charge_note = note;
                Vec::new()
            } else if let Some((field, ramp)) = assignment {
                let values =
                    field.values(&input.molecule, &input.structure, &input.selected, cancel)?;
                if scope == Scope::All {
                    let mut averages = BTreeMap::<ResidueKey, (f64, u32)>::new();
                    for (atom, &value) in input.molecule.atoms.iter().zip(&values) {
                        if let Some(value) = value {
                            let (sum, count) = averages.entry(atom.residue_key).or_default();
                            *sum += value;
                            *count += 1;
                        }
                    }
                    backbone.extend(averages.into_iter().map(|(residue, (sum, count))| {
                        (residue, Some(ramp.color(sum / f64::from(count))))
                    }));
                }
                values
                    .into_iter()
                    .enumerate()
                    .filter_map(|(slot, value)| value.map(|value| (slot, Some(ramp.color(value)))))
                    .collect()
            } else {
                if scope == Scope::All {
                    backbone.extend(
                        input
                            .molecule
                            .atoms
                            .iter()
                            .zip(&input.selected)
                            .filter(|(_, included)| **included)
                            .map(|(atom, _)| (atom.residue_key, None)),
                    );
                }
                input
                    .selected
                    .into_iter()
                    .enumerate()
                    .filter_map(|(slot, selected)| selected.then_some((slot, None)))
                    .collect()
            };
        if !colors.is_empty() || potential.is_some() {
            result.push(ResultRow {
                node: input.node,
                record: input.record,
                key: input.key,
                frame: input.frame,
                colors,
                backbone,
                potential,
                charge_note,
            });
        }
    }
    if result.is_empty() {
        if assignment.is_some_and(|(field, _)| field == Property::FormalCharge) {
            return Err("No explicit formal charges in the target. Use color_property surface coulombic for an electrostatic surface.".into());
        }
        return Err("no values for this property on the target atoms".into());
    }
    Ok(result)
}

fn replace_property_surface(
    molecule: &mut Molecule,
    potential: Option<SurfaceField>,
    colors: &[(usize, Option<[f32; 3]>)],
) -> usize {
    if let Some(next) = potential {
        let count = next.mask.iter().filter(|&&selected| selected).count();
        super::remove_surface_field_targets(
            molecule,
            next.mask
                .iter()
                .enumerate()
                .filter_map(|(slot, &selected)| selected.then_some(slot)),
        );
        for (slot, entry) in &mut molecule.property_colors {
            if next.mask[*slot] {
                entry.surface = None;
            }
        }
        molecule.surface_fields.push(next);
        count
    } else {
        super::remove_surface_field_targets(molecule, colors.iter().map(|&(slot, _)| slot));
        0
    }
}

impl AxmolApp {
    pub(super) fn cancel_property_colors_for(&self, ids: impl IntoIterator<Item = NodeId>) {
        if let Some(pending) = &self.property_job
            && ids.into_iter().any(|id| pending.targets.contains(&id))
        {
            pending.cancel();
        }
    }

    pub(super) fn cancel_all_representation_property_colors_for(
        &self,
        ids: impl IntoIterator<Item = NodeId>,
    ) {
        if self
            .property_job
            .as_ref()
            .is_some_and(|pending| pending.scope == Scope::All)
        {
            self.cancel_property_colors_for(ids);
        }
    }

    pub(crate) fn report_surface_selection_color(
        &mut self,
        target: SceneTarget<'_>,
    ) -> Result<(), String> {
        let scopes: BTreeMap<_, _> = self.atom_style_targets(target)?.into_iter().collect();
        let mut color = None;
        let mut mixed = false;
        'objects: for (file, view) in self.displayed_objects() {
            let Some(scope) = scopes.get(&file.node).filter(|scope| scope.contains(&true)) else {
                continue;
            };
            let materials = crate::render_data::object_surface_materials(view.molecule, view.style);
            for (slot, _) in scope.iter().enumerate().filter(|(_, selected)| **selected) {
                let [r, g, b, _] = materials[slot];
                let rgb = [r, g, b];
                if view
                    .molecule
                    .surface_fields
                    .iter()
                    .any(|field| field.mask[slot])
                    || color.is_some_and(|current| current != rgb)
                {
                    mixed = true;
                    break 'objects;
                }
                color = Some(rgb);
            }
        }
        let value = if mixed {
            "mixed or gradient".into()
        } else {
            crate::command::rgb_text(color.ok_or("surface color target has no atoms")?)
        };
        self.say(format!(
            "surface_color = {value} ({})",
            target.console_text()
        ));
        Ok(())
    }

    pub(crate) fn paint_surface_selection(
        &mut self,
        target: SceneTarget<'_>,
        color: Option<[f32; 3]>,
    ) -> Result<(), String> {
        let scopes = self.atom_style_targets(target)?;
        if scopes.iter().all(|(_, mask)| !mask.contains(&true)) {
            return Err("surface color target has no atoms".into());
        }
        self.cancel_property_colors_for(
            scopes
                .iter()
                .filter(|(_, scope)| scope.contains(&true))
                .map(|(id, _)| *id),
        );
        let mut patch = ScenePatch::default();
        for (id, scope) in scopes {
            if !scope.contains(&true) {
                continue;
            }
            let Some(view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let record = view.file.active.ok_or("object has no active record")?.0;
            let molecule = view.molecule;
            let previous = molecule.property_colors.clone();
            let potential = molecule.surface_fields.clone();
            let slots = || {
                scope
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, &selected)| selected.then_some(slot))
            };
            for slot in slots() {
                molecule.property_colors.entry(slot).or_default().surface = color;
            }
            molecule
                .property_colors
                .retain(|_, entry| !entry.is_empty());
            super::remove_surface_field_targets(molecule, slots());
            patch.objects.push(ObjectPatch::PropertyColors {
                id,
                record,
                previous,
                potential,
            });
        }
        self.record_scene_patch(patch);
        self.invalidate_geometry();
        Ok(())
    }

    pub(crate) fn replace_material_colors(
        &mut self,
        patch: &mut ScenePatch,
        targets: &[Option<NodeId>],
        kind: crate::Representation,
        color: Option<[f32; 3]>,
    ) {
        use crate::Representation;

        if kind == Representation::Surface {
            self.cancel_property_colors_for(targets.iter().copied().flatten());
        } else {
            self.cancel_all_representation_property_colors_for(targets.iter().copied().flatten());
        }
        for id in targets.iter().copied().flatten() {
            let Some(view) = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                id,
            ) else {
                continue;
            };
            let Some((record, _)) = view.file.active else {
                continue;
            };
            let molecule = view.molecule;
            let previous = molecule.property_colors.clone();
            let mut changed = false;
            molecule.property_colors.retain(|_, entry| {
                let priority = entry.priority;
                let property = if kind == Representation::Cartoon {
                    entry.backbone
                } else {
                    entry.all
                };
                if color.is_some() && property.is_some() {
                    entry.prefer_material(kind);
                } else {
                    entry.clear_priority(kind);
                }
                changed |= priority != entry.priority;
                if kind == Representation::Surface {
                    changed |= entry.surface.take().is_some();
                }
                !entry.is_empty()
            });
            if changed || (kind == Representation::Surface && !molecule.surface_fields.is_empty()) {
                let potential = if kind == Representation::Surface {
                    std::mem::take(&mut molecule.surface_fields)
                } else {
                    molecule.surface_fields.clone()
                };
                patch.objects.push(ObjectPatch::PropertyColors {
                    id,
                    record,
                    previous,
                    potential,
                });
            }
            if kind == Representation::Sticks
                && !molecule.stick_colors.is_empty()
                && color.is_some()
            {
                let values = std::mem::take(&mut molecule.stick_colors)
                    .into_iter()
                    .map(|(slot, rgb)| (slot, Some(rgb)))
                    .collect();
                patch
                    .objects
                    .push(ObjectPatch::StickColors { id, record, values });
            }
        }
        if !patch.objects.is_empty() {
            self.invalidate_geometry();
        }
    }

    pub(crate) fn atom_style_targets(&self, target: SceneTarget<'_>) -> Result<Scopes, String> {
        if matches!(target, SceneTarget::Selected) {
            return Ok(self
                .displayed_objects()
                .map(|(file, view)| (file.node, view.molecule.selected.clone()))
                .collect());
        }
        if let SceneTarget::Name(name) = target
            && let Some(masks) = self.named_selection_masks(name)
        {
            return Ok(masks);
        }
        let ids = if matches!(target, SceneTarget::All) {
            None
        } else {
            let id = self
                .scene_target_node(target)?
                .ok_or("load a molecular object first")?;
            Some(self.object_tree.targets(id)?)
        };
        Ok(self
            .displayed_objects()
            .filter(|(file, _)| ids.as_ref().is_none_or(|ids| ids.contains(&file.node)))
            .map(|(file, view)| (file.node, vec![true; view.molecule.atoms.len()]))
            .collect())
    }

    pub(crate) fn apply_property_color(
        &mut self,
        command: PropertyCommand<'_>,
    ) -> Result<(), String> {
        if self.property_job.is_some() {
            return Err("a property color calculation is already running".into());
        }
        let scopes: BTreeMap<_, _> = self
            .atom_style_targets(command.target)?
            .into_iter()
            .filter(|(_, mask)| mask.contains(&true))
            .collect();
        let inputs: Vec<_> = self
            .displayed_objects()
            .filter_map(|(file, view)| {
                let selected = scopes.get(&file.node)?.clone();
                let key = file.identity()?.0;
                let record = file.active?.0;
                Some(Input {
                    node: file.node,
                    record,
                    key,
                    frame: self.document.object(key).ok()?.shared_frame(),
                    structure: file.result.structures()[record].clone(),
                    molecule: view.molecule.clone(),
                    selected,
                })
            })
            .collect();
        if inputs.is_empty() {
            return Err("property color target has no atoms".into());
        }
        if command
            .assignment
            .is_some_and(|(field, _)| matches!(field, Property::Sasa | Property::SurfaceSasa))
        {
            let targets = inputs.iter().map(|input| input.node).collect();
            let assignment = command.assignment;
            let scope = command.scope;
            let job = Job::spawn("axmol-sasa-color", move |cancel| {
                evaluate(inputs, assignment, scope, cancel)
            })
            .map_err(|error| error.to_string())?;
            self.property_job = Some(Pending {
                scope: command.scope,
                targets,
                job,
            });
            self.say("calculating atomic SASA for property colors");
        } else {
            let rows = evaluate(
                inputs,
                command.assignment,
                command.scope,
                &Cancellation::default(),
            )?;
            self.commit_property_colors(command.scope, rows)?;
        }
        Ok(())
    }

    pub(crate) fn poll_property_colors(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.property_job else {
            return;
        };
        if !pending.job.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        }
        if let Some(pending) = self.property_job.take() {
            match pending.job.finish() {
                None => self.say("property color calculation cancelled"),
                Some(result) => {
                    if let Err(error) = result
                        .and_then(|result| result)
                        .and_then(|rows| self.commit_property_colors(pending.scope, rows))
                    {
                        self.say(error);
                    }
                }
            }
        }
    }

    fn commit_property_colors(
        &mut self,
        scope: Scope,
        results: Vec<ResultRow>,
    ) -> Result<(), String> {
        for row in &results {
            let live = self
                .displayed_objects()
                .find(|(file, _)| file.node == row.node);
            if !live.is_some_and(|(file, _)| {
                file.identity().is_some_and(|(key, _)| key == row.key)
                    && file.active.is_some_and(|(record, _)| record == row.record)
                    && self
                        .document
                        .object(row.key)
                        .is_ok_and(|object| std::ptr::eq(object.frame(), row.frame.as_ref()))
            }) {
                return Err(
                    "property colors discarded because the target coordinates changed".into(),
                );
            }
        }
        let mut patch = ScenePatch::default();
        let mut count = 0;
        let mut charge_notes = Vec::new();
        for row in results {
            let view = find_object_view(
                &mut self.loaded,
                &mut self.mol,
                &mut self.style,
                &mut self.backbone,
                &mut self.other_objects,
                row.node,
            )
            .ok_or("property color target was removed")?;
            let previous = view.molecule.property_colors.clone();
            charge_notes.extend(row.charge_note);
            let potential = view.molecule.surface_fields.clone();
            count += row.colors.len();
            count += replace_property_surface(view.molecule, row.potential, &row.colors);
            let mut sticks = Vec::new();
            let property_colors = &mut view.molecule.property_colors;
            for (slot, color) in row.colors {
                let entry = property_colors.entry(slot).or_default();
                match scope {
                    Scope::Surface => {
                        entry.surface = color;
                    }
                    Scope::All => {
                        if color.is_some() {
                            for kind in crate::Representation::ALL
                                .into_iter()
                                .filter(|kind| !kind.is_backbone())
                            {
                                entry.clear_priority(kind);
                            }
                            if let Some(value) = view.molecule.stick_colors.remove(&slot) {
                                sticks.push((slot, Some(value)));
                            }
                        }
                        entry.all = color;
                        entry.surface = None;
                    }
                }
            }
            if !row.backbone.is_empty() {
                for (slot, atom) in view.molecule.atoms.iter().enumerate() {
                    if let Some(&color) = row.backbone.get(&atom.residue_key) {
                        let entry = property_colors.entry(slot).or_default();
                        if color.is_some() {
                            entry.clear_priority(crate::Representation::Cartoon);
                        }
                        entry.backbone = color;
                    }
                }
            }
            property_colors.retain(|_, entry| !entry.is_empty());
            if !sticks.is_empty() {
                patch.objects.push(ObjectPatch::StickColors {
                    id: row.node,
                    record: row.record,
                    values: sticks,
                });
            }
            patch.objects.push(ObjectPatch::PropertyColors {
                id: row.node,
                record: row.record,
                previous,
                potential,
            });
        }
        self.record_scene_patch(patch);
        self.invalidate_geometry();
        self.say(format!("updated {} colors on {count} atoms", scope.name()));
        for note in charge_notes {
            self.say(note);
        }
        Ok(())
    }
}

pub(super) struct Draft {
    target: String,
    scope: Scope,
    scope_locked: bool,
    field: Property,
    values: [f64; 3],
    colors: [[u8; 3]; 3],
}

impl Draft {
    fn select_field(&mut self, field: Property) {
        self.field = field;
        let (values, palette) = defaults(field);
        self.values = values;
        self.colors = PALETTES[palette].1;
    }
}

impl AxmolApp {
    pub(super) fn property_color_menu(&mut self, ui: &mut egui::Ui, target: SceneTarget<'_>) {
        let mut open = None;
        ui.menu_button("Surface", |ui| {
            if ui.button("Custom surface color / cards…").clicked() {
                self.open_surface_color(target);
                ui.close();
            }
            if ui.button("Color by property…").clicked() {
                open = Some(Scope::Surface);
                ui.close();
            }
        });
        if ui
            .button("Color all representations by property…")
            .clicked()
        {
            open = Some(Scope::All);
            ui.close();
        }
        if let Some(scope) = open {
            self.open_property_color(target, scope, false);
        }
    }

    pub(super) fn open_surface_property_color(&mut self, target: SceneTarget<'_>) {
        self.open_property_color(target, Scope::Surface, true);
    }

    fn open_property_color(&mut self, target: SceneTarget<'_>, scope: Scope, scope_locked: bool) {
        let mut draft = Draft {
            target: target.console_text(),
            scope,
            scope_locked,
            field: Property::Hydrophobicity,
            values: [0.0; 3],
            colors: [[0; 3]; 3],
        };
        draft.select_field(match scope {
            Scope::Surface => Property::Mlp,
            Scope::All => Property::Hydrophobicity,
        });
        self.object_panel.property_edit = Some(draft);
    }

    pub(super) fn draw_property_color(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.object_panel.property_edit.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut clear = false;
        egui::Window::new("Color by property")
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("Target {}", draft.target));
                if draft.scope_locked {
                    ui.label("Surface only");
                } else {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut draft.scope, Scope::Surface, "Surface only");
                        ui.selectable_value(&mut draft.scope, Scope::All, "All representations");
                    });
                }
                if draft.scope == Scope::All && draft.field.surface_only() {
                    draft.select_field(match draft.field {
                        Property::Mlp => Property::Hydrophobicity,
                        Property::AromaticFaceEdge => Property::Aromaticity,
                        _ => Property::PartialCharge,
                    });
                }
                let scope = draft.scope;
                egui::ComboBox::from_id_salt("property")
                    .selected_text(draft.field.label())
                    .show_ui(ui, |ui| {
                        for field in Property::ALL
                            .into_iter()
                            .filter(|&field| field.surface_only() == (scope == Scope::Surface))
                        {
                            if ui
                                .selectable_label(draft.field == field, field.label())
                                .clicked()
                            {
                                draft.select_field(field);
                            }
                        }
                    });
                ui.menu_button("Presets", |ui| {
                    if ui.button("Property defaults").clicked() {
                        draft.select_field(draft.field);
                        ui.close();
                    }
                    for (name, colors) in PALETTES {
                        if ui.button(name).clicked() {
                            draft.colors = colors;
                            ui.close();
                        }
                    }
                });
                let stops = if draft.field == Property::AromaticFaceEdge {
                    ["Edge", "Neutral", "Face"]
                } else {
                    ["Low", "Middle", "High"]
                };
                for (index, label) in stops.into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        ui.add(egui::DragValue::new(&mut draft.values[index]).speed(0.05));
                        ui.color_edit_button_srgb(&mut draft.colors[index]);
                    });
                }
                let pending = self.property_job.is_some();
                let valid = draft.values.into_iter().all(f64::is_finite)
                    && draft.values[0] < draft.values[1]
                    && draft.values[1] < draft.values[2];
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(!pending && valid, egui::Button::new("Apply property color"))
                        .clicked();
                    clear = ui
                        .add_enabled(!pending, egui::Button::new("Clear property color"))
                        .clicked();
                });
            });
        if apply || clear {
            match SceneTarget::parse(&draft.target) {
                Ok(target) => self.submit(Command::PropertyColor(PropertyCommand {
                    target,
                    scope: draft.scope,
                    assignment: apply.then(|| {
                        (
                            draft.field,
                            Ramp {
                                values: draft.values,
                                colors: draft.colors.map(linear),
                            },
                        )
                    }),
                })),
                Err(error) => self.say(error),
            }
        }
        if open {
            self.object_panel.property_edit = Some(draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click_tree, draw_tree, label_bounds, row_action_center};
    use super::*;
    use crate::{Representation, render_data};
    use axmol_io::ImportFormat;

    const FIXTURE: &str = "ATOM      1  CA  ASP A   1       0.000   0.000   0.000  1.00 10.00           C\nATOM      2  CA  ILE A   2       3.800   0.000   0.000  1.00 10.00           C\nATOM      3  CA  LYS A   3       7.600   0.000   0.000  1.00 10.00           C\nEND\n";

    fn app() -> AxmolApp {
        let mut app = AxmolApp::new_empty(None, Vec::new(), None, Arc::default());
        app.load_text(FIXTURE, ImportFormat::Pdb, "property.pdb");
        app
    }

    #[test]
    fn surface_row_property_dialog_stays_scoped_to_surface() {
        let mut app = app();
        app.run_command("show surface, #1");
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let button = row_action_center(&shapes, "Surface", "C");
        let menu = click_tree(&context, &mut app, button);
        let opener = label_bounds(&menu, "Color by property…").unwrap();
        click_tree(&context, &mut app, opener.center());
        let dialog = draw_tree(&context, &mut app, Vec::new());
        let draft = app.object_panel.property_edit.as_ref().unwrap();
        assert_eq!(draft.target, "#1");
        assert!(draft.scope == Scope::Surface);
        assert!(label_bounds(&dialog, "Surface only").is_some());
        assert!(label_bounds(&dialog, "All representations").is_none());
    }

    #[test]
    fn color_menu_applies_the_same_property_command_as_the_console() {
        let mut app = app();
        let context = egui::Context::default();
        context.all_styles_mut(|style| style.animation_time = 0.0);
        draw_tree(&context, &mut app, Vec::new());
        let shapes = draw_tree(&context, &mut app, Vec::new());
        let color_button = row_action_center(&shapes, "property.pdb", "C");
        let menu = click_tree(&context, &mut app, color_button);
        let opener = label_bounds(&menu, "Color all representations by property…").unwrap();
        click_tree(&context, &mut app, opener.center());
        let draft = app.object_panel.property_edit.as_ref().unwrap();
        assert!(draft.scope == Scope::All);
        assert!(app.mol.as_ref().unwrap().property_colors.is_empty());
        let dialog = draw_tree(&context, &mut app, Vec::new());
        let apply = label_bounds(&dialog, "Apply property color").unwrap();
        click_tree(&context, &mut app, apply.center());
        assert_eq!(app.mol.as_ref().unwrap().property_colors.len(), 3);
        assert!(
            app.log
                .iter()
                .any(|line| line.starts_with("> color_property all hydrophobicity"))
        );
    }

    #[test]
    fn backbone_uses_the_mean_before_the_color_ramp() {
        let mut viewer = app();
        viewer.load_text(
            "ATOM 1 CA ASP A 1 0.0 0.0 0.0 -1.0 1.7\nATOM 2 OD1 ASP A 1 1.0 0.0 0.0 3.0 1.4\nEND\n",
            ImportFormat::Pqr,
            "charges.pqr",
        );
        viewer.run_command("color_property all partial_charge -1 0 1 red white blue");
        let molecule = viewer.mol.as_ref().unwrap();
        let blue = crate::named_color("blue");
        assert_eq!(molecule.property_colors[&0].all, crate::named_color("red"));
        assert_eq!(molecule.property_colors[&0].backbone, blue);
        assert_eq!(molecule.property_colors[&1].backbone, blue);
    }

    #[test]
    fn later_colors_replace_only_their_representations_and_selection() {
        let mut app = app();
        app.run_command("set sphere_color, yellow, active");
        app.run_command("color_property all residue_charge -1 0 1 red white blue, active");
        app.run_command("color_sticks orange, active");
        app.run_command("color_property surface mlp, active");
        app.run_command("select (resn ASP)");
        app.run_command("set surface_color, cyan, sele");
        let surface = |app: &AxmolApp| {
            render_data::object_surface_materials(app.mol.as_ref().unwrap(), &app.style)
        };
        let rgba = |name| {
            let [r, g, b] = crate::named_color(name).unwrap();
            [r, g, b, 1.0]
        };
        let molecule = app.mol.as_ref().unwrap();
        assert_eq!(surface(&app)[0], rgba("cyan"));
        assert_eq!(molecule.surface_fields[0].mask, [false, true, true]);
        assert_eq!(molecule.stick_colors.len(), 3);

        app.run_command("color magenta, sele");
        let molecule = app.mol.as_ref().unwrap();
        assert_eq!(surface(&app)[0], rgba("magenta"));
        assert_eq!(molecule.surface_fields[0].mask, [false, true, true]);
        assert!(!molecule.stick_colors.contains_key(&0));
        assert_eq!(molecule.stick_colors.len(), 2);
        let sphere_colors = |app: &AxmolApp| {
            let style = crate::scene::Style {
                spheres: true,
                sticks: false,
                ..app.style
            };
            render_data::primitives(app.mol.as_ref().unwrap(), &style, 0)
                .into_iter()
                .filter_map(|primitive| {
                    if let render_data::Primitive::Sphere { material, .. } = primitive {
                        Some(material.color.map(f32::to_bits))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let rgb = |name| crate::named_color(name).unwrap().map(f32::to_bits);
        assert_eq!(
            sphere_colors(&app),
            [rgb("magenta"), rgb("white"), rgb("blue")]
        );
        app.run_command("undo");
        assert_eq!(surface(&app)[0], rgba("cyan"));
        assert_eq!(sphere_colors(&app), [rgb("red"), rgb("white"), rgb("blue")]);
        app.run_command("redo");
        app.run_command("set sphere_color, yellow, active");
        assert_eq!(surface(&app)[0], rgba("magenta"));
        assert_eq!(sphere_colors(&app), [rgb("yellow"); 3]);
        app.run_command("color_property all residue_charge -1 0 1 red white blue, sele");
        assert_eq!(surface(&app)[0], rgba("red"));
        assert_eq!(
            sphere_colors(&app),
            [rgb("red"), rgb("yellow"), rgb("yellow")]
        );
    }

    #[test]
    fn spatial_surface_colors_replace_only_the_requested_patches() {
        let mut app = app();
        app.run_command("color_property surface mlp, active");
        app.run_command("select patch, resn ASP");
        app.run_command("color_property surface mlp -1 0 1 red white blue, patch");
        let masks = |app: &AxmolApp| {
            app.mol
                .as_ref()
                .unwrap()
                .surface_fields
                .iter()
                .map(|field| field.mask.clone())
                .collect::<Vec<_>>()
        };
        let split = vec![vec![false, true, true], vec![true, false, false]];
        assert_eq!(masks(&app), split);
        app.run_command("undo");
        assert_eq!(masks(&app), [vec![true; 3]]);
        app.run_command("redo");
        assert_eq!(masks(&app), split);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("surface-layers.axmol");
        app.run_command(&format!("save_session \"{}\"", path.display()));
        assert!(path.is_file());
        app.run_command(&format!("open_session \"{}\"", path.display()));
        assert_eq!(masks(&app), split);
        app.run_command("set surface_color, cyan, patch");
        assert_eq!(masks(&app), [vec![false, true, true]]);
        app.run_command("undo");
        assert_eq!(masks(&app), split);
    }

    #[test]
    fn fixed_surface_color_overrides_gradients_and_is_undoable() {
        let mut app = app();
        app.run_command("show surface");
        app.run_command("set surface_color, yellow, active");
        app.run_command("color_property all residue_charge -1 0 1 red white blue, active");
        app.run_command("color_property surface mlp, active");
        let surface = |app: &AxmolApp| {
            render_data::object_surface_materials(app.mol.as_ref().unwrap(), &app.style)
        };
        let color = |slot| app.mol.as_ref().unwrap().property_colors[&slot].all;
        let original_all = [color(0), color(1), color(2)];
        let before = surface(&app);
        let geometry =
            crate::surface::PreparedSurface::cache_key(app.mol.as_ref().unwrap(), &app.style);
        assert!(!app.mol.as_ref().unwrap().surface_fields.is_empty());

        // Reapplying the existing base color is still a meaningful style edit.
        app.run_command("set surface_color, yellow, active");
        let [r, g, b] = crate::named_color("yellow").unwrap();
        let yellow = vec![[r, g, b, 1.0]; 3];
        assert_eq!(surface(&app), yellow);
        let molecule = app.mol.as_ref().unwrap();
        assert!(molecule.surface_fields.is_empty());
        assert_eq!(
            std::array::from_fn(|slot| molecule.property_colors[&slot].all),
            original_all
        );
        assert_eq!(
            crate::surface::PreparedSurface::cache_key(molecule, &app.style),
            geometry
        );
        app.run_command("undo");
        assert_eq!(surface(&app), before);
        assert!(!app.mol.as_ref().unwrap().surface_fields.is_empty());
        app.run_command("redo");
        assert_eq!(surface(&app), yellow);
        assert!(app.mol.as_ref().unwrap().surface_fields.is_empty());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("surface-color.axmol");
        app.run_command(&format!("save_session \"{}\"", path.display()));
        assert!(path.is_file());
        app.run_command(&format!("open_session \"{}\"", path.display()));
        assert_eq!(surface(&app), yellow);

        app.run_command("color_property surface residue_charge -1 0 1 red white blue, active");
        assert_eq!(surface(&app), before);
        app.run_command("color_property surface clear, active");
        assert_eq!(surface(&app), yellow);
        app.run_command("unset surface_color, active");
        assert_eq!(surface(&app), before);
        app.run_command("undo");
        assert_eq!(surface(&app), yellow);
        assert_eq!(app.style.surface_color, crate::named_color("yellow"));
    }

    #[test]
    fn property_colors_scope_fallback_undo_and_session_round_trip() {
        let mut app = app();
        app.run_command("set surface_color, yellow, active");
        app.run_command("set sphere_color, yellow, active");
        app.style.set_representation(Representation::Spheres, true);
        let surface = render_data::object_surface_materials(app.mol.as_ref().unwrap(), &app.style);
        let old_atoms = app.mol.as_ref().unwrap().color.clone();
        let geometry =
            crate::surface::PreparedSurface::cache_key(app.mol.as_ref().unwrap(), &app.style);
        app.run_command("select (name CA & resn ASP)");
        app.run_command("color_property surface residue_charge -1 0 1 red white blue, sele");
        let molecule = app.mol.as_ref().unwrap();
        let colored = render_data::object_surface_materials(molecule, &app.style);
        assert_ne!(colored[0].map(f32::to_bits), surface[0].map(f32::to_bits));
        assert_eq!(colored[1].map(f32::to_bits), surface[1].map(f32::to_bits));
        assert_eq!(molecule.color, old_atoms);
        assert!(molecule.property_colors[&0].all.is_none());
        assert_eq!(
            crate::surface::PreparedSurface::cache_key(molecule, &app.style),
            geometry
        );
        app.run_command("color_property all residue_charge -1 0 1 red white blue, active");
        let molecule = app.mol.as_ref().unwrap();
        let expected = ["red", "white", "blue"].map(|name| crate::named_color(name).unwrap());
        for (slot, primitive) in render_data::primitives(molecule, &app.style, 0)
            .into_iter()
            .filter_map(|primitive| {
                if let render_data::Primitive::Sphere { material, .. } = primitive {
                    Some((material.slot, material.color))
                } else {
                    None
                }
            })
        {
            assert_eq!(primitive, expected[slot]);
        }
        let folder = tempfile::tempdir().unwrap();
        let session = folder.path().join("colors.axmol");
        app.run_command(&format!("save_session \"{}\"", session.display()));
        assert!(session.is_file());
        app.run_command("undo");
        assert_eq!(app.mol.as_ref().unwrap().property_colors.len(), 1);
        assert!(app.mol.as_ref().unwrap().property_colors[&0].all.is_none());
        app.run_command("redo");
        assert_eq!(app.mol.as_ref().unwrap().property_colors.len(), 3);
        app.run_command("color_property all clear, active");
        assert!(app.mol.as_ref().unwrap().property_colors.is_empty());
    }
}
