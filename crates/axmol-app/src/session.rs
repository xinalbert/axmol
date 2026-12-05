//! Versioned desktop session persistence.

mod container;
#[cfg(test)]
mod tests;
mod trajectory;

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use axmol_io::{
    ImportFormat, ImportedStructure,
    session::{StructureIds, StructureSnapshot, restore_records},
};
use serde::{Deserialize, Serialize};
use trajectory::ExternalXtc;

use crate::{
    AxmolApp, LoadedFile, Measure,
    measurement::{MEASUREMENT_LIMIT, Measurement, valid_name},
    scene::{Camera, Molecule, Representation, Style},
    selection::SelStore,
    surface::{SurfaceDrawMode, SurfaceKind},
};

const SCHEMA_MAJOR: u16 = 1;
const SCHEMA_MINOR: u16 = 3;
const NAMED_MEASUREMENTS: &str = "named_measurements";
const GRO_RECORDS: &str = "gro_records";
const EXTERNAL_XTC: &str = "external_xtc";
const SELECTION_SLOT_LIMIT: usize = 128 * 1024 * 1024;

pub(super) struct SessionState {
    ids: Vec<StructureIds>,
    read_only: bool,
}

#[derive(Clone, Copy)]
pub(super) enum SessionCommand<'a> {
    Open(&'a Path),
    Save(&'a Path),
    SaveLinked(&'a Path),
}

#[derive(Serialize, Deserialize)]
struct Version {
    schema_major: u16,
    schema_minor: u16,
    required_features: Vec<String>,
}

fn contains_gro(structures: &[ImportedStructure]) -> bool {
    structures
        .iter()
        .any(|structure| structure.provenance().format() == ImportFormat::Gro)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DisplayBondPolicy {
    AxmolV1,
}

#[derive(Serialize, Deserialize)]
struct Session {
    #[serde(flatten)]
    version: Version,
    source_name: String,
    display_bond_policy: DisplayBondPolicy,
    records: Vec<StructureSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    external_xtc: Vec<ExternalXtc>,
    active_record: String,
    active_frame: String,
    view: View,
}

#[derive(Serialize, Deserialize)]
struct View {
    camera: CameraRow,
    #[serde(with = "StyleRow")]
    style: Style,
    atoms: Vec<AtomViewRow>,
    representations: BTreeMap<String, Option<Vec<String>>>,
    named_selections: BTreeMap<String, Vec<String>>,
    measure: [Option<String>; 2],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    named_measurements: BTreeMap<String, MeasurementRow>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "atoms", rename_all = "snake_case")]
enum MeasurementRow {
    Distance([String; 2]),
    Angle([String; 3]),
    Dihedral([String; 4]),
}

struct RestoredView {
    camera: Camera,
    style: Style,
    selections: SelStore,
    measure: Measure,
    named_measurements: BTreeMap<String, Measurement>,
}

#[derive(Serialize, Deserialize)]
struct AtomViewRow {
    id: String,
    color: [f32; 3],
    visible: bool,
    selected: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Style")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each representation is an independent setting"
)]
struct StyleRow {
    sticks: bool,
    spheres: bool,
    lines: bool,
    cartoon: bool,
    ribbon: bool,
    putty: bool,
    surface: bool,
    #[serde(with = "SurfaceKindRow")]
    surface_kind: SurfaceKind,
    #[serde(with = "SurfaceDrawModeRow")]
    surface_draw_mode: SurfaceDrawMode,
    surface_spacing: f32,
    surface_dot_spacing: f32,
    gaussian_radius_scale: f32,
    gaussian_isovalue: f32,
    surface_opacity: f32,
    stick_radius: f32,
    sphere_scale: f32,
    line_width: f32,
    ambient: f32,
    direct: f32,
    reflect: f32,
    power: f32,
    shininess: f32,
    specular: f32,
    background: [f32; 3],
    selection_color: [f32; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SurfaceKind", rename_all = "snake_case")]
enum SurfaceKindRow {
    Vdw,
    Sas,
    Ses,
    Gaussian,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SurfaceDrawMode", rename_all = "snake_case")]
enum SurfaceDrawModeRow {
    Solid,
    Wireframe,
    Dots,
}

#[derive(Serialize, Deserialize)]
struct CameraRow {
    axes: [[f32; 3]; 3],
    target_angstrom: Option<[f32; 3]>,
    distance_angstrom: f32,
    zoom: f32,
    fov_degrees: f32,
    pan: [f32; 2],
}

impl From<&Camera> for CameraRow {
    fn from(camera: &Camera) -> Self {
        Self {
            axes: camera.axes,
            target_angstrom: camera.target,
            distance_angstrom: camera.distance,
            zoom: camera.zoom,
            fov_degrees: camera.fov_deg,
            pan: camera.pan,
        }
    }
}

impl CameraRow {
    fn validate(&self) -> Result<(), String> {
        let [right, up, back] = self.axes;
        let dot = |a: [f32; 3], b: [f32; 3]| a.into_iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        let cross = [
            right[1] * up[2] - right[2] * up[1],
            right[2] * up[0] - right[0] * up[2],
            right[0] * up[1] - right[1] * up[0],
        ];
        if !self
            .axes
            .into_iter()
            .flatten()
            .chain(self.pan)
            .chain(self.target_angstrom.into_iter().flatten())
            .all(f32::is_finite)
            || !self.distance_angstrom.is_finite()
            || self.distance_angstrom <= 0.0
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
            || !(1.0..=120.0).contains(&self.fov_degrees)
            || self
                .axes
                .into_iter()
                .any(|axis| (dot(axis, axis) - 1.0).abs() > 0.001)
            || dot(right, up).abs() > 0.001
            || (dot(cross, back) - 1.0).abs() > 0.001
        {
            return Err("invalid session camera".into());
        }
        Ok(())
    }

    fn restore(self) -> Camera {
        Camera {
            axes: self.axes,
            target: self.target_angstrom,
            distance: self.distance_angstrom,
            zoom: self.zoom,
            fov_deg: self.fov_degrees,
            pan: self.pan,
        }
    }
}

fn valid_color(color: [f32; 3]) -> bool {
    color
        .into_iter()
        .all(|channel| (0.0..=1.0).contains(&channel))
}

fn validate_style(style: &Style) -> Result<(), String> {
    let positive = [
        style.surface_spacing,
        style.surface_dot_spacing,
        style.gaussian_radius_scale,
        style.gaussian_isovalue,
    ];
    let values = [
        style.stick_radius,
        style.sphere_scale,
        style.line_width,
        style.ambient,
        style.direct,
        style.reflect,
        style.power,
        style.shininess,
        style.specular,
    ];
    if !positive
        .into_iter()
        .all(|value| value.is_finite() && value > 0.0)
        || !values.into_iter().all(f32::is_finite)
        || !(0.0..=1.0).contains(&style.surface_opacity)
        || !valid_color(style.background)
        || !valid_color(style.selection_color)
    {
        return Err("invalid session display settings".into());
    }
    Ok(())
}

fn check_selection_budget(atoms: usize, masks: usize) -> Result<(), String> {
    if atoms.saturating_mul(masks) > SELECTION_SLOT_LIMIT {
        return Err("session named selections exceed the restoration budget".into());
    }
    Ok(())
}

impl View {
    fn capture(app: &AxmolApp, molecule: &Molecule, ids: &[String]) -> Result<Self, String> {
        let camera = CameraRow::from(&app.cam);
        camera.validate()?;
        validate_style(&app.style)?;
        check_selection_budget(ids.len(), app.sel_store.named.len())?;
        let atoms = ids
            .iter()
            .enumerate()
            .map(|(slot, id)| AtomViewRow {
                id: id.clone(),
                color: molecule.color[slot],
                visible: molecule.visible[slot],
                selected: molecule.selected[slot],
            })
            .collect::<Vec<_>>();
        if atoms.iter().any(|atom| !valid_color(atom.color)) {
            return Err("invalid atom color".into());
        }
        let store_mask = |mask: &[bool]| {
            ids.iter()
                .zip(mask)
                .filter(|(_, include)| **include)
                .map(|(id, _)| id.clone())
                .collect()
        };
        let representations = Representation::ALL
            .into_iter()
            .map(|kind| {
                (
                    kind.name().to_owned(),
                    molecule.representation_masks[kind as usize]
                        .as_deref()
                        .map(store_mask),
                )
            })
            .collect();
        let named_selections = app
            .sel_store
            .named
            .iter()
            .map(|(name, mask)| (name.clone(), store_mask(mask)))
            .collect();
        let atom_id = |slot: usize| ids[slot].clone();
        let named_measurements = app
            .named_measurements
            .iter()
            .map(|(name, &measurement)| {
                let row = match measurement {
                    Measurement::Distance(slots) => MeasurementRow::Distance(slots.map(atom_id)),
                    Measurement::Angle(slots) => MeasurementRow::Angle(slots.map(atom_id)),
                    Measurement::Dihedral(slots) => MeasurementRow::Dihedral(slots.map(atom_id)),
                };
                (name.clone(), row)
            })
            .collect();
        Ok(Self {
            camera,
            style: app.style.clone(),
            atoms,
            representations,
            named_selections,
            measure: [app.measure.a, app.measure.b].map(|slot| slot.map(|i| ids[i].clone())),
            named_measurements,
        })
    }

    fn restore(self, molecule: &mut Molecule, ids: &[String]) -> Result<RestoredView, String> {
        self.camera.validate()?;
        validate_style(&self.style)?;
        check_selection_budget(ids.len(), self.named_selections.len())?;
        let slots: HashMap<_, _> = ids
            .iter()
            .enumerate()
            .map(|(slot, id)| (id.as_str(), slot))
            .collect();
        let resolve = |id: &str| {
            slots
                .get(id)
                .copied()
                .ok_or_else(|| format!("unknown view atom ID {id:?}"))
        };
        if self.atoms.len() != ids.len() {
            return Err("view atom table must match the active record".into());
        }
        let mut seen = vec![false; ids.len()];
        for row in self.atoms {
            let slot = resolve(&row.id)?;
            if std::mem::replace(&mut seen[slot], true) || !valid_color(row.color) {
                return Err(format!("invalid or duplicate view atom {:?}", row.id));
            }
            molecule.color[slot] = row.color;
            molecule.visible[slot] = row.visible;
            molecule.selected[slot] = row.selected;
        }
        let load_mask = |references: &[String]| {
            let mut mask = vec![false; ids.len()];
            for id in references {
                let slot = resolve(id)?;
                if std::mem::replace(&mut mask[slot], true) {
                    return Err(format!("duplicate selected atom ID {id:?}"));
                }
            }
            Ok(mask)
        };
        if self.representations.len() != Representation::ALL.len() {
            return Err("invalid session representation set".into());
        }
        for kind in Representation::ALL {
            let mask = self
                .representations
                .get(kind.name())
                .ok_or_else(|| format!("missing representation {}", kind.name()))?;
            molecule.representation_masks[kind as usize] =
                mask.as_deref().map(load_mask).transpose()?;
        }
        let mut selections = SelStore::default();
        for (name, references) in self.named_selections {
            if name.is_empty() || name != name.to_ascii_lowercase() {
                return Err(format!("invalid named selection {name:?}"));
            }
            selections.define(&name, load_mask(&references)?);
        }
        let [a, b] = self
            .measure
            .each_ref()
            .map(|id| id.as_deref().map(resolve).transpose());
        if self.named_measurements.len() > MEASUREMENT_LIMIT {
            return Err("too many named measurements".into());
        }
        let mut named_measurements = BTreeMap::new();
        for (name, row) in self.named_measurements {
            if !valid_name(&name) {
                return Err(format!("invalid measurement name {name:?}"));
            }
            let resolve_id = |id: &String| resolve(id);
            let measurement = match row {
                MeasurementRow::Distance(ids) => {
                    let [a, b] = ids.each_ref().map(resolve_id);
                    Measurement::Distance([a?, b?])
                }
                MeasurementRow::Angle(ids) => {
                    let [a, b, c] = ids.each_ref().map(resolve_id);
                    Measurement::Angle([a?, b?, c?])
                }
                MeasurementRow::Dihedral(ids) => {
                    let [a, b, c, d] = ids.each_ref().map(resolve_id);
                    Measurement::Dihedral([a?, b?, c?, d?])
                }
            };
            named_measurements.insert(name, measurement);
        }
        Ok(RestoredView {
            camera: self.camera.restore(),
            style: self.style,
            selections,
            measure: Measure { a: a?, b: b? },
            named_measurements,
        })
    }
}

pub(super) fn is_session_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("axmol"))
}

impl AxmolApp {
    pub(super) fn session_command(&mut self, command: SessionCommand<'_>) -> Result<(), String> {
        let (path, message) = match command {
            SessionCommand::Open(path) => (path, self.open_session(path)),
            SessionCommand::Save(path) => (path, self.save_session(path, false)),
            SessionCommand::SaveLinked(path) => (path, self.save_session(path, true)),
        };
        self.say(message.map_err(|error| format!("{}: {error}", path.display()))?);
        Ok(())
    }

    fn save_session(&self, path: &Path, link_xtc: bool) -> Result<String, String> {
        if !is_session_path(path) {
            return Err("use a .axmol session path".into());
        }
        if self.volume.is_some() {
            return Err("close the OpenDX volume before saving a v1 session".into());
        }
        if !self.other_objects.is_empty() {
            return Err("v1 sessions support one loaded source file".into());
        }
        let file = self
            .loaded
            .as_ref()
            .ok_or("load a structure before saving a session")?;
        let (record, frame) = file.active.ok_or("no active record")?;
        let molecule = self.mol.as_ref().ok_or("no active molecule")?;
        let structures = file.result.structures();
        let is_indexed_xtc = |structure: &ImportedStructure| {
            structure
                .xtc_source()
                .is_some_and(axmol_io::XtcSource::is_indexed)
        };
        if link_xtc && !structures.iter().any(is_indexed_xtc) {
            return Err("attach an indexed XTC before saving a linked session".into());
        }
        for structure in structures
            .iter()
            .filter(|s| !link_xtc || !is_indexed_xtc(s))
        {
            check_inline_trajectory_size(structure)?;
        }
        let fresh_ids;
        let ids = if let Some(session) = &file.session {
            if session.read_only {
                return Err("session is read-only in this AXMol version".into());
            }
            &session.ids
        } else {
            fresh_ids = structures
                .iter()
                .enumerate()
                .map(|(i, structure)| StructureIds::new(i, structure))
                .collect();
            &fresh_ids
        };
        let view = View::capture(self, molecule, ids[record].atoms())?;
        let has_measurements = !view.named_measurements.is_empty();
        let has_gro = contains_gro(structures);
        let mut external_xtc = Vec::new();
        let records = structures
            .iter()
            .zip(ids)
            .map(|(structure, ids)| {
                let snapshot = if link_xtc && is_indexed_xtc(structure) {
                    external_xtc.push(ExternalXtc::capture(path, structure, ids)?);
                    StructureSnapshot::capture_seed(structure, ids)
                } else {
                    StructureSnapshot::capture(structure, ids)
                };
                snapshot.map_err(|error| error.to_string())
            })
            .collect::<Result<_, _>>()?;
        let has_external = !external_xtc.is_empty();
        let data = Session {
            version: Version {
                schema_major: SCHEMA_MAJOR,
                schema_minor: if has_external {
                    3
                } else if has_gro {
                    2
                } else {
                    u16::from(has_measurements)
                },
                required_features: [
                    has_measurements.then_some(NAMED_MEASUREMENTS),
                    has_gro.then_some(GRO_RECORDS),
                    has_external.then_some(EXTERNAL_XTC),
                ]
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .collect(),
            },
            source_name: file.name.clone(),
            display_bond_policy: DisplayBondPolicy::AxmolV1,
            records,
            external_xtc,
            active_record: ids[record].record().to_owned(),
            active_frame: ids[record].frame_id(frame).into_owned(),
            view,
        };
        container::write(path, &data)?;
        Ok(format!("saved session {}", path.display()))
    }

    fn open_session(&mut self, path: &Path) -> Result<String, String> {
        let bytes = container::read(path)?;
        let version: Version = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if version.schema_major != SCHEMA_MAJOR {
            return Err(format!(
                "unsupported session schema {}.{}",
                version.schema_major, version.schema_minor
            ));
        }
        let mut has_measurements = false;
        let mut has_gro = false;
        let mut has_external = false;
        for feature in &version.required_features {
            match feature.as_str() {
                NAMED_MEASUREMENTS if version.schema_minor >= 1 && !has_measurements => {
                    has_measurements = true;
                }
                GRO_RECORDS if version.schema_minor >= 2 && !has_gro => has_gro = true,
                EXTERNAL_XTC if version.schema_minor >= 3 && !has_external => has_external = true,
                _ => {
                    return Err(format!(
                        "unsupported required session features {:?}",
                        version.required_features
                    ));
                }
            }
        }
        let read_only = version.schema_minor > SCHEMA_MINOR;
        let data: Session = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        let has_measurement_rows = !data.view.named_measurements.is_empty();
        if has_measurements != has_measurement_rows
            || (version.schema_minor == 1 && !has_measurements)
        {
            return Err(
                "session named measurements do not match the schema and required features".into(),
            );
        }
        let (mut result, ids) = restore_records(data.records)?;
        if has_gro != contains_gro(result.structures()) || (version.schema_minor == 2 && !has_gro) {
            return Err("session GRO records do not match the schema and required features".into());
        }
        let has_external_rows = !data.external_xtc.is_empty();
        if has_external != has_external_rows || (version.schema_minor == 3 && !has_external) {
            return Err(
                "session external XTC references do not match the schema and required features"
                    .into(),
            );
        }
        for external in &data.external_xtc {
            external.restore(path, &mut result, &ids)?;
        }
        let record = ids
            .iter()
            .position(|ids| ids.record() == data.active_record)
            .ok_or_else(|| format!("unknown active record {:?}", data.active_record))?;
        let structure = &result.structures()[record];
        let frame = resolve_frame(structure, &ids[record], &data.active_frame)
            .ok_or_else(|| format!("unknown active frame {:?}", data.active_frame))?;
        let frame_data = structure
            .load_frame(frame)
            .map_err(|error| error.to_string())?;
        let name = LoadedFile::molecule_name(structure, &data.source_name);
        let mut molecule = match data.display_bond_policy {
            DisplayBondPolicy::AxmolV1 => Molecule::from_frame(structure, Some(&frame_data), name),
        };
        let view = data.view.restore(&mut molecule, ids[record].atoms())?;
        let message = format!(
            "opened {}session {}: record {}/{}, frame {}/{}",
            if read_only { "read-only " } else { "" },
            path.display(),
            record + 1,
            ids.len(),
            frame + 1,
            structure.frame_count(),
        );
        let mut document = axmol_app::Document::default();
        let mut file = LoadedFile::register(&mut document, data.source_name, result)?;
        file.active = Some((record, frame));
        let (object, _) = file.identity().ok_or("missing session object identity")?;
        document
            .set_object_frame(object, frame_data)
            .map_err(|error| error.to_string())?;
        file.session = Some(SessionState { ids, read_only });
        self.playback.pause();
        self.document = document;
        self.other_objects.clear();
        self.loaded = Some(file);
        self.mol = Some(molecule);
        self.style = view.style;
        self.cam = view.camera;
        self.sel_store = view.selections;
        self.measure = view.measure;
        self.clear_measurement_workspace();
        self.named_measurements = view.named_measurements;
        self.volume = None;
        self.backbone = None;
        self.viewport.clear();
        self.invalidate_geometry();
        Ok(message)
    }
}

fn check_inline_trajectory_size(structure: &ImportedStructure) -> Result<(), String> {
    let Some(source) = structure
        .trajectory_source()
        .filter(|source| source.is_indexed())
    else {
        return Ok(());
    };
    // Each atom needs one coordinate triplet and two null scalar entries.
    let minimum_bytes = structure
        .frame_count()
        .saturating_mul(structure.topology().atom_count())
        .saturating_mul(16);
    if u64::try_from(minimum_bytes).unwrap_or(u64::MAX) <= container::LIMIT {
        return Ok(());
    }
    let limit = "frames exceed the 128 MiB session payload limit.";
    Err(match source.format() {
        axmol_io::TrajectoryFormat::Xtc => {
            format!("XTC {limit} Use Save linked session or save_session --external-xtc.")
        }
        format => format!("{format} {limit}"),
    })
}

fn resolve_frame(
    structure: &ImportedStructure,
    ids: &StructureIds,
    frame_id: &str,
) -> Option<usize> {
    if structure.trajectory_source().is_some() {
        let frame = frame_id
            .strip_prefix("frame-")?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        return (frame < structure.frame_count() && frame_id == ids.frame_id(frame))
            .then_some(frame);
    }
    ids.frames().iter().position(|id| id == frame_id)
}
