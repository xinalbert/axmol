//! Versioned desktop session persistence.

mod container;
mod selections;
#[cfg(test)]
mod tests;
mod trajectory;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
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
    desktop_scene::ObjectWorkspace,
    jobs::Cancellation,
    measurement::{MEASUREMENT_LIMIT, Measurement, SceneEndpoint, SceneMeasurement, valid_name},
    object_tree::{NodeId, ObjectTree},
    representation::surface_fields::{SpatialField, SurfaceFieldSource},
    saved_selection::SelectionState,
    scene::{
        BackboneSampling, BondAppearance, BondDisplay, Camera, CartoonArrows, CartoonStyle,
        Molecule, ProjectionMode, Representation, RepresentationStyles, Style, SurfaceField,
        WaterDotStyle,
    },
    selection::SelStore,
    surface::{SurfaceDrawMode, SurfaceKind},
};

const SCHEMA_MAJOR: u16 = 1;
const GRO_TOPOLOGY_MINOR: u16 = 8;
const PDB_VARIANT_MINOR: u16 = 10;
const CRYSTAL_CIF_MINOR: u16 = 11;
const MD_TOPOLOGY_MINOR: u16 = 12;
const TPR_MINOR: u16 = 13;
const CML_MINOR: u16 = 14;
const MAESTRO_MINOR: u16 = 15;
const BOND_INFERENCE_EDITS_MINOR: u16 = 18;
const BOND_DISPLAY_MINOR: u16 = 19;
const REPRESENTATION_STYLES_MINOR: u16 = 27;
const BOND_APPEARANCE_MINOR: u16 = 28;
const HELIX_CYLINDER_MINOR: u16 = 29;
const HELIX_PROFILE_MINOR: u16 = 30;
const CARTOON_ARROWS_MINOR: u16 = 31;
const CARTOON_DASH_MINOR: u16 = 32;
const PUTTY_MAPPING_MINOR: u16 = 33;
const BACKBONE_SAMPLING_MINOR: u16 = 34;
const PROPERTY_COLORS_MINOR: u16 = 35;
const SURFACE_FIELDS_MINOR: u16 = 36;
const SELECTION_LIGHTING_MINOR: u16 = 37;
const STICK_COLORS_MINOR: u16 = 38;
const LARGE_SURFACE_FIELDS_MINOR: u16 = 39;
const LAYERED_COLORS_MINOR: u16 = 40;
const WATER_DOT_STYLE_MINOR: u16 = 41;
const SELECTION_SURFACES_MINOR: u16 = 42;
const LABEL_OFFSETS_MINOR: u16 = 43;
const LIGHT_RIG_MINOR: u16 = 44;
const LIGHT_RIG: &str = "light_rig";
const SOURCE_SCHEMA_MINOR: u16 = LIGHT_RIG_MINOR;
const PROPERTY_COLORS: &str = "property_colors";
const SURFACE_FIELDS: &str = "surface_fields";
const SELECTION_LIGHTING: &str = "selection_lighting";
const STICK_COLORS: &str = "stick_colors";
const LARGE_SURFACE_FIELDS: &str = "large_surface_fields";
const LAYERED_COLORS: &str = "layered_colors";
const REPRESENTATION_STYLES: &str = "representation_styles";
const BOND_APPEARANCE: &str = "bond_appearance";
const HELIX_CYLINDER: &str = "helix_cylinder";
const HELIX_PROFILE: &str = "helix_profile";
const CARTOON_ARROWS: &str = "cartoon_arrows";
const CARTOON_DASH: &str = "cartoon_dash";
const PUTTY_MAPPING: &str = "putty_mapping";
const BACKBONE_SAMPLING: &str = "backbone_sampling";
const COORDINATE_STORE: &str = "external_coordinate_edits";
const TRAJECTORY_PROJECTION: &str = "trajectory_atom_projection";
const OBJECT_TREE_MINOR: u16 = 6;
const SCENE_MEASUREMENTS_MINOR: u16 = 9;
const LABEL_STYLE_MINOR: u16 = 16;
const LABEL_CONTENT_MINOR: u16 = 17;
const DISPLAY_CONTROLS_MINOR: u16 = 20;
const LABEL_BACKGROUND_MINOR: u16 = 21;
const SELECTION_STATE_MINOR: u16 = 22;
const LABEL_TEXT_MINOR: u16 = 23;
const SURFACE_COLORS_MINOR: u16 = 24;
const SCENE_MEASUREMENTS: &str = "scene_measurements";
const LABEL_STYLE: &str = "label_style";
const LABEL_CONTENT: &str = "label_content";
const DISPLAY_CONTROLS: &str = "display_controls";
const LABEL_BACKGROUND: &str = "label_background";
const SELECTION_STATE: &str = "selection_state";
const SELECTION_SURFACES: &str = "selection_surfaces";
const LABEL_OFFSETS: &str = "label_offsets";
const LABEL_TEXT: &str = "label_text";
const SURFACE_COLORS: &str = "surface_colors";
const OBJECT_TREE: &str = "object_tree";
const NAMED_MEASUREMENTS: &str = "named_measurements";
const GRO_RECORDS: &str = "gro_records";
const EXTERNAL_XTC: &str = "external_xtc";
const ORTHOGRAPHIC_CAMERA: &str = "orthographic_camera";
const XYZ_RECORDS: &str = "xyz_records";
const SURFACE_COLOR_OVERRIDES: &str = "surface_color_overrides";
const WATER_DOTS: &str = "water_dots";
const WATER_DOT_STYLE: &str = "water_dot_style";
const GRO_TOPOLOGY_RECORDS: &str = "gro_topology_records";
const PDB_VARIANT_RECORDS: &str = "pdb_variant_records";
const CRYSTAL_CIF_RECORDS: &str = "crystal_cif_records";
const TPR_RECORDS: &str = "tpr_records";
const CML_RECORDS: &str = "cml_records";
const MAESTRO_RECORDS: &str = "maestro_records";
const BOND_INFERENCE_EDITS: &str = "bond_inference_edits";
const BOND_DISPLAY: &str = "bond_display";
const MD_TOPOLOGY_RECORDS: &str = "md_topology_records";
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

impl Version {
    fn validate_scene(&self, scene: &SceneSession) -> Result<(), String> {
        let expected = Self::for_scene(
            &scene.tree,
            !scene.scene_measurements.is_empty(),
            &scene.selection_state,
            !scene.surface_colors.is_empty(),
            &scene.sources,
        );
        if self.schema_minor != expected.schema_minor
            || self.required_features != expected.required_features
        {
            return Err("unsupported object tree session version or required features".into());
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "keep scene version feature rules together"
    )]
    fn for_scene(
        tree: &ObjectTree,
        has_measurements: bool,
        selection_state: &selections::SelectionRows,
        has_surface_colors: bool,
        sources: &[SceneSource],
    ) -> Self {
        let mut required_features = vec![OBJECT_TREE.into()];
        let mut schema_minor = OBJECT_TREE_MINOR;
        let styled = sources
            .iter()
            .any(|source| source.state.view.style.representation_styles.is_some());
        let has_bond_appearance = sources
            .iter()
            .any(|source| !source.state.view.style.base.bond_appearance.is_default());
        let has_cartoon = |enabled: fn(CartoonStyle) -> bool| {
            sources
                .iter()
                .any(|source| enabled(source.state.view.style.cartoon()))
        };
        for (enabled, feature, minor) in [
            (tree.has_label_content(), LABEL_CONTENT, LABEL_CONTENT_MINOR),
            (tree.has_label_styles(), LABEL_STYLE, LABEL_STYLE_MINOR),
            (
                has_measurements,
                SCENE_MEASUREMENTS,
                SCENE_MEASUREMENTS_MINOR,
            ),
            (
                tree.has_display_controls(),
                DISPLAY_CONTROLS,
                DISPLAY_CONTROLS_MINOR,
            ),
            (
                tree.has_label_backgrounds(),
                LABEL_BACKGROUND,
                LABEL_BACKGROUND_MINOR,
            ),
            (
                !selection_state.is_empty(),
                SELECTION_STATE,
                SELECTION_STATE_MINOR,
            ),
            (
                selection_state.has_label_text(),
                LABEL_TEXT,
                LABEL_TEXT_MINOR,
            ),
            (has_surface_colors, SURFACE_COLORS, SURFACE_COLORS_MINOR),
            (styled, REPRESENTATION_STYLES, REPRESENTATION_STYLES_MINOR),
            (has_bond_appearance, BOND_APPEARANCE, BOND_APPEARANCE_MINOR),
            (
                has_cartoon(|style| !style.helix_cylinder.is_default()),
                HELIX_CYLINDER,
                HELIX_CYLINDER_MINOR,
            ),
            (
                has_cartoon(|style| !style.helix_profile.is_default()),
                HELIX_PROFILE,
                HELIX_PROFILE_MINOR,
            ),
            (
                has_cartoon(|style| !style.arrowheads.is_default()),
                CARTOON_ARROWS,
                CARTOON_ARROWS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| !source.state.view.cartoon_dash.is_empty()),
                CARTOON_DASH,
                CARTOON_DASH_MINOR,
            ),
            (
                has_cartoon(|style| !style.putty.is_default()),
                PUTTY_MAPPING,
                PUTTY_MAPPING_MINOR,
            ),
            (
                has_cartoon(|style| !style.sampling.is_default()),
                BACKBONE_SAMPLING,
                BACKBONE_SAMPLING_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| source.state.view.has_property_colors()),
                PROPERTY_COLORS,
                PROPERTY_COLORS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| source.state.view.surface_field.is_some()),
                SURFACE_FIELDS,
                SURFACE_FIELDS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| !source.state.view.selection_lighting.is_empty()),
                SELECTION_LIGHTING,
                SELECTION_LIGHTING_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| !source.state.view.stick_colors.is_empty()),
                STICK_COLORS,
                STICK_COLORS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| source.state.view.has_large_surface_field()),
                LARGE_SURFACE_FIELDS,
                LARGE_SURFACE_FIELDS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| source.state.view.has_layered_colors()),
                LAYERED_COLORS,
                LAYERED_COLORS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|source| !source.state.view.style.base.water_dot_style.is_default()),
                WATER_DOT_STYLE,
                WATER_DOT_STYLE_MINOR,
            ),
            (
                selection_state.has_selection_surfaces(),
                SELECTION_SURFACES,
                SELECTION_SURFACES_MINOR,
            ),
            (
                selection_state.has_label_offsets(),
                LABEL_OFFSETS,
                LABEL_OFFSETS_MINOR,
            ),
            (
                sources
                    .iter()
                    .any(|s| !s.state.view.style.base.lights.is_default()),
                LIGHT_RIG,
                LIGHT_RIG_MINOR,
            ),
        ] {
            if enabled {
                required_features.push(feature.into());
                schema_minor = schema_minor.max(minor);
            }
        }
        Self {
            schema_major: SCHEMA_MAJOR,
            schema_minor,
            required_features,
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the version and required feature table keeps the source format rules together"
    )]
    fn for_view(view: &View, structures: &[ImportedStructure], has_external: bool) -> Self {
        let cartoon = view.style.cartoon();
        let has_coordinate_store = has_external
            && structures.iter().any(|structure| {
                structure.coordinate_store().is_some()
                    && structure
                        .xtc_source()
                        .is_some_and(axmol_io::XtcSource::is_indexed)
            });
        let features = [
            (
                !view.style.base.lights.is_default(),
                LIGHT_RIG_MINOR,
                LIGHT_RIG,
            ),
            (
                !view.style.base.water_dot_style.is_default(),
                WATER_DOT_STYLE_MINOR,
                WATER_DOT_STYLE,
            ),
            (
                view.has_layered_colors(),
                LAYERED_COLORS_MINOR,
                LAYERED_COLORS,
            ),
            (
                view.has_large_surface_field(),
                LARGE_SURFACE_FIELDS_MINOR,
                LARGE_SURFACE_FIELDS,
            ),
            (
                !view.stick_colors.is_empty(),
                STICK_COLORS_MINOR,
                STICK_COLORS,
            ),
            (
                !view.selection_lighting.is_empty(),
                SELECTION_LIGHTING_MINOR,
                SELECTION_LIGHTING,
            ),
            (
                view.surface_field.is_some(),
                SURFACE_FIELDS_MINOR,
                SURFACE_FIELDS,
            ),
            (
                view.has_property_colors(),
                PROPERTY_COLORS_MINOR,
                PROPERTY_COLORS,
            ),
            (
                view.style.representation_styles.is_some(),
                REPRESENTATION_STYLES_MINOR,
                REPRESENTATION_STYLES,
            ),
            (
                !view.style.base.bond_appearance.is_default(),
                BOND_APPEARANCE_MINOR,
                BOND_APPEARANCE,
            ),
            (
                !cartoon.helix_cylinder.is_default(),
                HELIX_CYLINDER_MINOR,
                HELIX_CYLINDER,
            ),
            (
                !cartoon.helix_profile.is_default(),
                HELIX_PROFILE_MINOR,
                HELIX_PROFILE,
            ),
            (
                !cartoon.arrowheads.is_default(),
                CARTOON_ARROWS_MINOR,
                CARTOON_ARROWS,
            ),
            (
                !cartoon.putty.is_default(),
                PUTTY_MAPPING_MINOR,
                PUTTY_MAPPING,
            ),
            (has_coordinate_store, 26, COORDINATE_STORE),
            (
                !cartoon.sampling.is_default(),
                BACKBONE_SAMPLING_MINOR,
                BACKBONE_SAMPLING,
            ),
            (
                !view.cartoon_dash.is_empty(),
                CARTOON_DASH_MINOR,
                CARTOON_DASH,
            ),
            (!view.named_measurements.is_empty(), 1, NAMED_MEASUREMENTS),
            (
                contains_format(structures, ImportFormat::Gro),
                2,
                GRO_RECORDS,
            ),
            (has_external, 3, EXTERNAL_XTC),
            (
                has_external
                    && structures.iter().any(|s| {
                        s.trajectory_source()
                            .is_some_and(|source| source.atom_projection().is_some())
                    }),
                25,
                TRAJECTORY_PROJECTION,
            ),
            (view.camera.projection.is_some(), 4, ORTHOGRAPHIC_CAMERA),
            (
                contains_format(structures, ImportFormat::Xyz),
                4,
                XYZ_RECORDS,
            ),
            (
                view.has_surface_color_overrides(),
                5,
                SURFACE_COLOR_OVERRIDES,
            ),
            (view.has_water_dots(), 7, WATER_DOTS),
            (
                contains_format(structures, ImportFormat::GroTopology),
                GRO_TOPOLOGY_MINOR,
                GRO_TOPOLOGY_RECORDS,
            ),
            (
                contains_pdb_variants(structures),
                PDB_VARIANT_MINOR,
                PDB_VARIANT_RECORDS,
            ),
            (
                contains_format(structures, ImportFormat::CrystalCif),
                CRYSTAL_CIF_MINOR,
                CRYSTAL_CIF_RECORDS,
            ),
            (
                contains_md_topologies(structures),
                MD_TOPOLOGY_MINOR,
                MD_TOPOLOGY_RECORDS,
            ),
            (
                contains_format(structures, ImportFormat::Tpr),
                TPR_MINOR,
                TPR_RECORDS,
            ),
            (
                contains_format(structures, ImportFormat::Cml),
                CML_MINOR,
                CML_RECORDS,
            ),
            (
                contains_format(structures, ImportFormat::Maestro),
                MAESTRO_MINOR,
                MAESTRO_RECORDS,
            ),
            (
                structures
                    .iter()
                    .any(ImportedStructure::has_bond_inference_edits),
                BOND_INFERENCE_EDITS_MINOR,
                BOND_INFERENCE_EDITS,
            ),
            (
                view.style.base.bond_display != BondDisplay::default(),
                BOND_DISPLAY_MINOR,
                BOND_DISPLAY,
            ),
        ];
        let mut version = Self {
            schema_major: SCHEMA_MAJOR,
            schema_minor: 0,
            required_features: Vec::new(),
        };
        for (enabled, minor, feature) in features {
            if enabled {
                version.schema_minor = version.schema_minor.max(minor);
                version.required_features.push(feature.to_owned());
            }
        }
        version
    }

    fn validate_major(&self) -> Result<(), String> {
        if self.schema_major != SCHEMA_MAJOR {
            return Err(format!(
                "unsupported session schema {}.{}",
                self.schema_major, self.schema_minor
            ));
        }
        Ok(())
    }

    fn validate_atom_style_features(
        &self,
        features: &HashSet<&str>,
        view: &View,
    ) -> Result<(), String> {
        for (feature, minor, present) in [
            (
                PROPERTY_COLORS,
                PROPERTY_COLORS_MINOR,
                view.has_property_colors(),
            ),
            (
                SURFACE_FIELDS,
                SURFACE_FIELDS_MINOR,
                view.surface_field.is_some(),
            ),
            (
                SELECTION_LIGHTING,
                SELECTION_LIGHTING_MINOR,
                !view.selection_lighting.is_empty(),
            ),
            (
                STICK_COLORS,
                STICK_COLORS_MINOR,
                !view.stick_colors.is_empty(),
            ),
            (
                LARGE_SURFACE_FIELDS,
                LARGE_SURFACE_FIELDS_MINOR,
                view.has_large_surface_field(),
            ),
            (
                LAYERED_COLORS,
                LAYERED_COLORS_MINOR,
                view.has_layered_colors(),
            ),
        ] {
            let required = features.contains(feature);
            if required != present || (self.schema_minor == minor && !required) {
                return Err(format!(
                    "session {feature} does not match required features"
                ));
            }
        }
        Ok(())
    }

    fn validate_style_features(
        &self,
        features: &HashSet<&str>,
        style: &SessionStyle,
    ) -> Result<(), String> {
        let cartoon = style.cartoon();
        for (feature, minor, is_default) in [
            (LIGHT_RIG, LIGHT_RIG_MINOR, style.base.lights.is_default()),
            (
                WATER_DOT_STYLE,
                WATER_DOT_STYLE_MINOR,
                style.base.water_dot_style.is_default(),
            ),
            (
                REPRESENTATION_STYLES,
                REPRESENTATION_STYLES_MINOR,
                style.representation_styles.is_none(),
            ),
            (
                BOND_APPEARANCE,
                BOND_APPEARANCE_MINOR,
                style.base.bond_appearance.is_default(),
            ),
            (
                HELIX_CYLINDER,
                HELIX_CYLINDER_MINOR,
                cartoon.helix_cylinder.is_default(),
            ),
            (
                HELIX_PROFILE,
                HELIX_PROFILE_MINOR,
                cartoon.helix_profile.is_default(),
            ),
            (
                CARTOON_ARROWS,
                CARTOON_ARROWS_MINOR,
                cartoon.arrowheads.is_default(),
            ),
            (
                PUTTY_MAPPING,
                PUTTY_MAPPING_MINOR,
                cartoon.putty.is_default(),
            ),
            (
                BACKBONE_SAMPLING,
                BACKBONE_SAMPLING_MINOR,
                cartoon.sampling.is_default(),
            ),
        ] {
            let declared = features.contains(feature);
            if declared == is_default || (self.schema_minor == minor && !declared) {
                let setting = feature.replace('_', " ");
                return Err(format!(
                    "session {setting} does not match required features"
                ));
            }
        }
        Ok(())
    }

    fn validate(
        &self,
        view: &View,
        bond_display: Option<BondDisplay>,
    ) -> Result<HashSet<&str>, String> {
        let mut features = HashSet::new();
        for feature in &self.required_features {
            let minimum = match feature.as_str() {
                NAMED_MEASUREMENTS => 1,
                GRO_RECORDS => 2,
                EXTERNAL_XTC => 3,
                TRAJECTORY_PROJECTION => 25,
                COORDINATE_STORE => 26,
                REPRESENTATION_STYLES => REPRESENTATION_STYLES_MINOR,
                BOND_APPEARANCE => BOND_APPEARANCE_MINOR,
                HELIX_CYLINDER => HELIX_CYLINDER_MINOR,
                HELIX_PROFILE => HELIX_PROFILE_MINOR,
                CARTOON_ARROWS => CARTOON_ARROWS_MINOR,
                CARTOON_DASH => CARTOON_DASH_MINOR,
                PUTTY_MAPPING => PUTTY_MAPPING_MINOR,
                BACKBONE_SAMPLING => BACKBONE_SAMPLING_MINOR,
                PROPERTY_COLORS => PROPERTY_COLORS_MINOR,
                SURFACE_FIELDS => SURFACE_FIELDS_MINOR,
                SELECTION_LIGHTING => SELECTION_LIGHTING_MINOR,
                STICK_COLORS => STICK_COLORS_MINOR,
                LARGE_SURFACE_FIELDS => LARGE_SURFACE_FIELDS_MINOR,
                LAYERED_COLORS => LAYERED_COLORS_MINOR,
                WATER_DOT_STYLE => WATER_DOT_STYLE_MINOR,
                LIGHT_RIG => LIGHT_RIG_MINOR,
                ORTHOGRAPHIC_CAMERA | XYZ_RECORDS => 4,
                SURFACE_COLOR_OVERRIDES => 5,
                WATER_DOTS => 7,
                GRO_TOPOLOGY_RECORDS => GRO_TOPOLOGY_MINOR,
                PDB_VARIANT_RECORDS => PDB_VARIANT_MINOR,
                CRYSTAL_CIF_RECORDS => CRYSTAL_CIF_MINOR,
                MD_TOPOLOGY_RECORDS => MD_TOPOLOGY_MINOR,
                TPR_RECORDS => TPR_MINOR,
                CML_RECORDS => CML_MINOR,
                MAESTRO_RECORDS => MAESTRO_MINOR,
                BOND_INFERENCE_EDITS => BOND_INFERENCE_EDITS_MINOR,
                BOND_DISPLAY => BOND_DISPLAY_MINOR,
                _ => u16::MAX,
            };
            if minimum == u16::MAX
                || self.schema_minor < minimum
                || !features.insert(feature.as_str())
            {
                return Err(format!(
                    "unsupported required session features {:?}",
                    self.required_features
                ));
            }
        }
        self.validate_style_features(&features, &view.style)?;
        self.validate_atom_style_features(&features, view)?;
        let dash = features.contains(CARTOON_DASH);
        if dash == view.cartoon_dash.is_empty()
            || (self.schema_minor == CARTOON_DASH_MINOR && !dash)
        {
            return Err("session cartoon dash does not match required features".into());
        }
        let orthographic = features.contains(ORTHOGRAPHIC_CAMERA);
        let has_surface_colors = features.contains(SURFACE_COLOR_OVERRIDES);
        let has_measurements = features.contains(NAMED_MEASUREMENTS);
        let has_water_dots = features.contains(WATER_DOTS);
        if view.camera.projection != orthographic.then_some(ProjectionMode::Orthographic) {
            return Err(
                "session camera projection does not match the schema and required features".into(),
            );
        }
        if self.schema_minor == 4 && !orthographic && !features.contains(XYZ_RECORDS) {
            return Err("session schema 1.4 requires an orthographic camera or XYZ records".into());
        }
        if has_surface_colors != view.has_surface_color_overrides()
            || (self.schema_minor == 5 && !has_surface_colors)
        {
            return Err(
                "session surface color overrides do not match the schema and required features"
                    .into(),
            );
        }
        let has_measurement_rows = !view.named_measurements.is_empty();
        if has_measurements != has_measurement_rows || (self.schema_minor == 1 && !has_measurements)
        {
            return Err(
                "session named measurements do not match the schema and required features".into(),
            );
        }
        if has_water_dots != view.has_water_dots() || (self.schema_minor == 7 && !has_water_dots) {
            return Err("session water dots do not match the schema and required features".into());
        }
        let has_bond_display = features.contains(BOND_DISPLAY);
        if has_bond_display != bond_display.is_some()
            || (self.schema_minor == BOND_DISPLAY_MINOR && !has_bond_display)
            || bond_display.is_some_and(|style| !BondDisplay::SPACING.contains(&style.spacing))
        {
            return Err("session bond display does not match the schema or valid settings".into());
        }
        Ok(features)
    }
}

fn contains_format(structures: &[ImportedStructure], format: ImportFormat) -> bool {
    structures
        .iter()
        .any(|structure| structure.provenance().format() == format)
}

fn contains_md_topologies(structures: &[ImportedStructure]) -> bool {
    structures.iter().any(|structure| {
        matches!(
            structure.provenance().format(),
            ImportFormat::AmberTopology | ImportFormat::CharmmTopology
        )
    })
}

fn contains_pdb_variants(structures: &[ImportedStructure]) -> bool {
    structures.iter().any(|structure| {
        matches!(
            structure.provenance().format(),
            ImportFormat::Pdbqt | ImportFormat::Pqr
        )
    })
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bond_display: Option<BondDisplay>,
}

#[derive(Serialize, Deserialize)]
struct SceneSession {
    #[serde(flatten)]
    version: Version,
    active_source: NodeId,
    tree: ObjectTree,
    sources: Vec<SceneSource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    scene_measurements: BTreeMap<String, Measurement<SceneEndpointRow>>,
    #[serde(flatten)]
    selection_state: selections::SelectionRows,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    surface_colors: BTreeMap<NodeId, [f32; 3]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneEndpointRow {
    source: NodeId,
    record: String,
    atom: String,
}

impl SceneEndpointRow {
    fn capture(
        endpoint: SceneEndpoint,
        file: &LoadedFile,
        state: &Session,
    ) -> Result<Self, String> {
        let record = state
            .records
            .get(endpoint.record)
            .ok_or("unknown measurement record")?;
        let slot = endpoint.slot(file)?;
        Ok(Self {
            source: endpoint.source,
            record: record.record_id().into(),
            atom: record
                .atom_id(slot)
                .ok_or("unknown measurement atom")?
                .into(),
        })
    }

    fn restore(self, file: &LoadedFile) -> Result<SceneEndpoint, String> {
        let ids = &file
            .session
            .as_ref()
            .ok_or("missing source session IDs")?
            .ids;
        let (record, ids) = ids
            .iter()
            .enumerate()
            .find(|(_, ids)| ids.record() == self.record)
            .ok_or_else(|| {
                format!(
                    "unknown measurement record {:?} on source #{}",
                    self.record, self.source
                )
            })?;
        let slot = ids
            .atoms()
            .iter()
            .position(|id| *id == self.atom)
            .ok_or_else(|| {
                format!(
                    "unknown measurement atom {:?} on source #{}",
                    self.atom, self.source
                )
            })?;
        let atom = file.result.structures()[record].topology().atoms()[slot].key();
        Ok(SceneEndpoint {
            source: self.source,
            record,
            atom,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct SceneSource {
    id: NodeId,
    state: Session,
}

impl SceneSource {
    fn capture(
        view: &SourceView<'_>,
        camera: &Camera,
        path: &Path,
        link_xtc: bool,
    ) -> Result<Self, String> {
        Ok(Self {
            id: view.file.node,
            state: capture_source(view, camera, path, link_xtc)?,
        })
    }
}

struct RestoredSource {
    object: ObjectWorkspace,
    camera: Camera,
    frame_count: usize,
    record: usize,
    frame: usize,
    record_count: usize,
    read_only: bool,
}

pub(super) struct RestoredSession {
    document: axmol_app::Document,
    tree: ObjectTree,
    active: RestoredSource,
    others: Vec<ObjectWorkspace>,
    measurements: BTreeMap<String, SceneMeasurement>,
    selection_state: SelectionState,
    message: String,
}

struct SourceView<'a> {
    file: &'a LoadedFile,
    molecule: &'a Molecule,
    style: &'a Style,
    selections: &'a SelStore,
    measure: &'a Measure,
    measurements: &'a BTreeMap<String, Measurement>,
}

#[derive(Serialize, Deserialize)]
struct View {
    camera: CameraRow,
    style: SessionStyle,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    property_colors: BTreeMap<String, PropertyColorRow>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    selection_lighting: BTreeMap<String, [Option<f32>; 5]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stick_colors: BTreeMap<String, [f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    surface_potential: Option<SurfacePotentialRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    surface_field: Option<SpatialSurfaceRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    surface_layers: Vec<SurfaceLayerRow>,
    atoms: Vec<AtomViewRow>,
    representations: BTreeMap<String, Option<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cartoon_dash: Vec<String>,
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
#[serde(deny_unknown_fields)]
struct PropertyColorRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backbone: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    all: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    surface: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "is_zero_priority")]
    priority: u16,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference"
)]
fn is_zero_priority(priority: &u16) -> bool {
    *priority == 0
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SurfaceLayerRow {
    Potential(SurfacePotentialRow),
    Spatial(SpatialSurfaceRow),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfacePotentialRow {
    charges: BTreeMap<String, f32>,
    targets: Vec<String>,
    values: [f32; 3],
    colors: [[f32; 3]; 3],
}

impl SurfacePotentialRow {
    fn capture(field: &SurfaceField, ids: &[String]) -> Option<Self> {
        let SurfaceFieldSource::Coulombic(charges) = &field.source else {
            return None;
        };
        Some(Self {
            charges: ids.iter().cloned().zip(charges.iter().copied()).collect(),
            targets: surface_field_targets(field, ids),
            values: field.values,
            colors: field.colors,
        })
    }

    fn restore(
        self,
        count: usize,
        resolve: &impl Fn(&str) -> Result<usize, String>,
        load_mask: &impl Fn(&[String]) -> Result<Vec<bool>, String>,
    ) -> Result<SurfaceField, String> {
        if self.charges.len() != count
            || !self.charges.values().all(|value| value.is_finite())
            || self.targets.is_empty()
            || !SurfaceField::valid_stops(self.values)
            || !self.colors.into_iter().all(valid_color)
        {
            return Err("invalid session Coulombic potential".into());
        }
        let mut charges = vec![0.0; count];
        for (id, value) in self.charges {
            charges[resolve(&id)?] = value;
        }
        Ok(SurfaceField {
            source: SurfaceFieldSource::Coulombic(charges),
            mask: load_mask(&self.targets)?,
            values: self.values,
            colors: self.colors,
        })
    }
}

fn surface_field_targets(field: &SurfaceField, ids: &[String]) -> Vec<String> {
    ids.iter()
        .zip(&field.mask)
        .filter(|(_, selected)| **selected)
        .map(|(id, _)| id.clone())
        .collect()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpatialSurfaceRow {
    method: SpatialField,
    targets: Vec<String>,
    values: [f32; 3],
    colors: [[f32; 3]; 3],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    areas: BTreeMap<String, f32>,
}

impl SpatialSurfaceRow {
    fn capture(field: &SurfaceField, ids: &[String]) -> Option<Self> {
        Some(Self {
            method: field.source.spatial_field()?,
            targets: surface_field_targets(field, ids),
            values: field.values,
            colors: field.colors,
            areas: match &field.source {
                SurfaceFieldSource::SurfaceSasa(samples) => samples
                    .iter()
                    .map(|&(slot, area)| (ids[slot].clone(), area))
                    .collect(),
                _ => BTreeMap::new(),
            },
        })
    }

    fn restore(
        self,
        molecule: &Molecule,
        resolve: &impl Fn(&str) -> Result<usize, String>,
        load_mask: &impl Fn(&[String]) -> Result<Vec<bool>, String>,
        cancel: &Cancellation,
    ) -> Result<SurfaceField, String> {
        if self.targets.is_empty()
            || !SurfaceField::valid_stops(self.values)
            || !self.colors.into_iter().all(valid_color)
        {
            return Err("invalid session spatial surface field".into());
        }
        let source = if matches!(self.method, SpatialField::SurfaceSasa) {
            if self.areas.is_empty()
                || !self
                    .areas
                    .values()
                    .all(|area| area.is_finite() && *area >= 0.0)
            {
                return Err("invalid session surface SASA samples".into());
            }
            let mut samples: Vec<_> = self
                .areas
                .into_iter()
                .map(|(id, area)| Ok((resolve(&id)?, area)))
                .collect::<Result<_, String>>()?;
            samples.sort_unstable_by_key(|&(slot, _)| slot);
            SurfaceFieldSource::SurfaceSasa(samples)
        } else {
            if !self.areas.is_empty() {
                return Err("unexpected session surface SASA samples".into());
            }
            self.method.prepare(molecule, cancel)?
        };
        Ok(SurfaceField {
            mask: load_mask(&self.targets)?,
            source,
            values: self.values,
            colors: self.colors,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct AtomViewRow {
    id: String,
    color: [f32; 3],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    explicit_color: bool,
    visible: bool,
    selected: bool,
}

#[derive(Serialize, Deserialize)]
struct SessionStyle {
    #[serde(flatten, with = "StyleRow")]
    base: Style,
    // Older files can explicitly store values that match today's defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    representation_styles: Option<RepresentationStyles>,
}

impl SessionStyle {
    fn capture(style: &Style) -> Self {
        let representation_styles = style.representation_styles;
        Self {
            base: style.clone(),
            representation_styles: (!representation_styles.is_default())
                .then_some(representation_styles),
        }
    }

    fn cartoon(&self) -> CartoonStyle {
        self.representation_styles.unwrap_or_default().cartoon
    }

    fn restore(self) -> Style {
        Style {
            representation_styles: self.representation_styles.unwrap_or_default(),
            ..self.base
        }
    }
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    water_dots: bool,
    #[serde(default, skip_serializing_if = "WaterDotStyle::is_default")]
    water_dot_style: WaterDotStyle,
    #[serde(default, skip_serializing_if = "crate::scene::LightRig::is_default")]
    lights: crate::scene::LightRig,
    #[serde(with = "SurfaceKindRow")]
    surface_kind: SurfaceKind,
    #[serde(with = "SurfaceDrawModeRow")]
    surface_draw_mode: SurfaceDrawMode,
    surface_spacing: f32,
    surface_dot_spacing: f32,
    gaussian_radius_scale: f32,
    gaussian_isovalue: f32,
    surface_opacity: f32,
    #[serde(skip)]
    surface_color: Option<[f32; 3]>,
    #[serde(skip)]
    bond_display: BondDisplay,
    #[serde(default, skip_serializing_if = "BondAppearance::is_default")]
    bond_appearance: BondAppearance,
    #[serde(skip)]
    representation_styles: RepresentationStyles,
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
pub(super) struct CameraRow {
    axes: [[f32; 3]; 3],
    target_angstrom: Option<[f32; 3]>,
    distance_angstrom: f32,
    zoom: f32,
    fov_degrees: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    projection: Option<ProjectionMode>,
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
            projection: (!camera.projection.is_perspective()).then_some(camera.projection),
            pan: camera.pan,
        }
    }
}

impl CameraRow {
    pub(super) fn validate(&self) -> Result<(), String> {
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

    pub(super) fn restore(self) -> Camera {
        Camera {
            axes: self.axes,
            target: self.target_angstrom,
            distance: self.distance_angstrom,
            zoom: self.zoom,
            fov_deg: self.fov_degrees,
            projection: self.projection.unwrap_or_default(),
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
    if !style.lights.valid() {
        return Err("invalid light rig".into());
    }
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
        || style.surface_color.is_some_and(|rgb| !valid_color(rgb))
        || !valid_color(style.background)
        || !valid_color(style.selection_color)
    {
        return Err("invalid session display settings".into());
    }
    let rep = style.representation_styles;
    let bonds = style.bond_appearance;
    if !BondAppearance::STICK_SCALE.contains(&bonds.stick_valence_scale)
        || !BondAppearance::LINE_SIZE.contains(&bonds.line_valence_size)
        || bonds.line_color.is_some_and(|rgb| !valid_color(rgb))
    {
        return Err("invalid session bond appearance".into());
    }
    if !WaterDotStyle::RADIUS.contains(&style.water_dot_style.radius)
        || !RepresentationStyles::STICK_BALL_RATIO.contains(&rep.stick_ball_ratio)
        || !BackboneSampling::valid_longitudinal(rep.cartoon.sampling.longitudinal)
        || !rep.cartoon.putty.valid()
        || !CartoonArrows::WIDTH.contains(&rep.cartoon.arrowheads.width)
        || !CartoonArrows::LENGTH.contains(&rep.cartoon.arrowheads.length)
        || ![
            rep.cartoon.oval_length,
            rep.cartoon.oval_width,
            rep.cartoon.rect_length,
            rep.cartoon.rect_width,
            rep.cartoon.loop_radius,
            rep.cartoon.helix_cylinder.radius,
        ]
        .into_iter()
        .all(|v| RepresentationStyles::CARTOON_SIZE.contains(&v))
        || [
            rep.cartoon_material,
            rep.stick_material,
            rep.sphere_material,
            style.water_dot_style.material,
        ]
        .into_iter()
        .any(|m| {
            !(0.0..=1.0).contains(&m.transparency) || m.color.is_some_and(|rgb| !valid_color(rgb))
        })
    {
        return Err("invalid session representation styles".into());
    }
    Ok(())
}

fn check_selection_budget(atoms: usize, masks: usize) -> Result<(), String> {
    if atoms.saturating_mul(masks) > SELECTION_SLOT_LIMIT {
        return Err("session named selections exceed the restoration budget".into());
    }
    Ok(())
}

fn restore_selection_lighting(
    molecule: &mut Molecule,
    lighting: BTreeMap<String, [Option<f32>; 5]>,
    resolve: &impl Fn(&str) -> Result<usize, String>,
) -> Result<(), String> {
    for (id, values) in lighting {
        if values.iter().all(Option::is_none)
            || values.iter().flatten().any(|value| !value.is_finite())
            || values[crate::appearance::Light::Shininess as usize].is_some_and(|value| value < 0.0)
        {
            return Err(format!("invalid selection lighting for atom {id:?}"));
        }
        molecule.lighting.insert(resolve(&id)?, values);
    }
    Ok(())
}

fn restore_stick_colors(
    rows: BTreeMap<String, [f32; 3]>,
    resolve: &impl Fn(&str) -> Result<usize, String>,
) -> Result<BTreeMap<usize, [f32; 3]>, String> {
    rows.into_iter()
        .map(|(id, rgb)| {
            if !valid_color(rgb) {
                return Err(format!("invalid stick color for atom {id:?}"));
            }
            Ok((resolve(&id)?, rgb))
        })
        .collect()
}

fn restore_surface_colors(
    molecule: &mut Molecule,
    saved: (
        Option<SurfacePotentialRow>,
        Option<SpatialSurfaceRow>,
        Vec<SurfaceLayerRow>,
    ),
    count: usize,
    resolve: &impl Fn(&str) -> Result<usize, String>,
    load_mask: &impl Fn(&[String]) -> Result<Vec<bool>, String>,
    cancel: &Cancellation,
) -> Result<(), String> {
    let layers = match saved {
        (Some(row), None, layers) if layers.is_empty() => vec![SurfaceLayerRow::Potential(row)],
        (None, Some(row), layers) if layers.is_empty() => vec![SurfaceLayerRow::Spatial(row)],
        (None, None, layers) if layers.len() != 1 => layers,
        _ => return Err("invalid legacy surface field and layer combination".into()),
    };
    let mut seen = vec![false; count];
    for layer in layers {
        let field = match layer {
            SurfaceLayerRow::Potential(row) => row.restore(count, resolve, load_mask)?,
            SurfaceLayerRow::Spatial(row) => row.restore(molecule, resolve, load_mask, cancel)?,
        };
        if field
            .mask
            .iter()
            .zip(&mut seen)
            .any(|(&selected, seen)| selected && std::mem::replace(seen, true))
        {
            return Err("overlapping saved surface color layers".into());
        }
        molecule.surface_fields.push(field);
    }
    Ok(())
}

fn restore_property_colors(
    molecule: &mut Molecule,
    rows: BTreeMap<String, PropertyColorRow>,
    resolve: &impl Fn(&str) -> Result<usize, String>,
) -> Result<(), String> {
    for (id, row) in rows {
        let slot = resolve(&id)?;
        if (row.all.is_none()
            && row.surface.is_none()
            && row.backbone.is_none()
            && row.priority == 0)
            || !crate::scene::PropertyColors::valid_priority(row.priority)
            || row
                .all
                .into_iter()
                .chain(row.surface)
                .chain(row.backbone)
                .any(|color| !valid_color(color))
        {
            return Err(format!("invalid session property colors for {id:?}"));
        }
        molecule.property_colors.insert(
            slot,
            crate::scene::PropertyColors {
                all: row.all,
                backbone: row.backbone,
                surface: row.surface,
                priority: row.priority,
            },
        );
    }
    Ok(())
}

impl View {
    fn has_layered_colors(&self) -> bool {
        !self.surface_layers.is_empty()
            || self
                .property_colors
                .values()
                .any(|color| color.priority != 0)
    }

    fn has_large_surface_field(&self) -> bool {
        const LEGACY_SURFACE_ATOMS: usize = 8192;
        self.surface_potential
            .as_ref()
            .is_some_and(|row| row.charges.len() > LEGACY_SURFACE_ATOMS)
            || self
                .surface_field
                .as_ref()
                .is_some_and(|row| row.areas.len() > LEGACY_SURFACE_ATOMS)
    }

    fn has_property_colors(&self) -> bool {
        !self.property_colors.is_empty() || self.surface_potential.is_some()
    }

    fn has_water_dots(&self) -> bool {
        self.style.base.water_dots || self.representations.contains_key(WATER_DOTS)
    }

    fn has_surface_color_overrides(&self) -> bool {
        self.atoms.iter().any(|atom| atom.explicit_color)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "capture all view state using one stable atom ID table"
    )]
    fn capture(source: &SourceView<'_>, camera: &Camera, ids: &[String]) -> Result<Self, String> {
        let camera = CameraRow::from(camera);
        camera.validate()?;
        validate_style(source.style)?;
        check_selection_budget(ids.len(), source.selections.named.len())?;
        let atoms = ids
            .iter()
            .enumerate()
            .map(|(slot, id)| AtomViewRow {
                id: id.clone(),
                color: source.molecule.color[slot],
                explicit_color: source.molecule.explicit_color[slot],
                visible: source.molecule.visible[slot],
                selected: source.molecule.selected[slot],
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
            .filter(|&kind| {
                kind != Representation::WaterDots
                    || source.style.water_dots
                    || source.molecule.representation_masks[kind as usize].is_some()
            })
            .map(|kind| {
                (
                    kind.name().to_owned(),
                    source.molecule.representation_masks[kind as usize]
                        .as_deref()
                        .map(store_mask),
                )
            })
            .collect();
        let named_selections = source
            .selections
            .named
            .iter()
            .map(|(name, mask)| (name.clone(), store_mask(mask)))
            .collect();
        let atom_id = |slot: usize| ids[slot].clone();
        let named_measurements = source
            .measurements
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
            style: SessionStyle::capture(source.style),
            atoms,
            representations,
            stick_colors: source
                .molecule
                .stick_colors
                .iter()
                .map(|(&slot, &rgb)| (ids[slot].clone(), rgb))
                .collect(),
            selection_lighting: source
                .molecule
                .lighting
                .iter()
                .map(|(&slot, &values)| (ids[slot].clone(), values))
                .collect(),
            property_colors: source
                .molecule
                .property_colors
                .iter()
                .map(|(&slot, color)| {
                    (
                        ids[slot].clone(),
                        PropertyColorRow {
                            all: color.all,
                            backbone: color.backbone,
                            surface: color.surface,
                            priority: color.priority,
                        },
                    )
                })
                .collect(),
            surface_potential: source
                .molecule
                .surface_fields
                .first()
                .filter(|_| source.molecule.surface_fields.len() == 1)
                .and_then(|field| SurfacePotentialRow::capture(field, ids)),
            surface_field: source
                .molecule
                .surface_fields
                .first()
                .filter(|_| source.molecule.surface_fields.len() == 1)
                .and_then(|field| SpatialSurfaceRow::capture(field, ids)),
            surface_layers: if source.molecule.surface_fields.len() > 1 {
                source
                    .molecule
                    .surface_fields
                    .iter()
                    .filter_map(|field| {
                        SurfacePotentialRow::capture(field, ids)
                            .map(SurfaceLayerRow::Potential)
                            .or_else(|| {
                                SpatialSurfaceRow::capture(field, ids).map(SurfaceLayerRow::Spatial)
                            })
                    })
                    .collect()
            } else {
                Vec::new()
            },
            cartoon_dash: source
                .molecule
                .cartoon_dash
                .as_deref()
                .map_or_else(Vec::new, store_mask),
            named_selections,
            measure: [source.measure.a, source.measure.b].map(|slot| slot.map(|i| ids[i].clone())),
            named_measurements,
        })
    }

    fn restore_representation_masks(
        molecule: &mut Molecule,
        representations: &BTreeMap<String, Option<Vec<String>>>,
        cartoon_dash: &[String],
        load_mask: impl Fn(&[String]) -> Result<Vec<bool>, String> + Copy,
    ) -> Result<(), String> {
        if representations.keys().any(|name| {
            !Representation::ALL
                .into_iter()
                .any(|kind| kind.name() == name)
        }) {
            return Err("invalid session representation set".into());
        }
        for kind in Representation::ALL {
            let Some(mask) = representations.get(kind.name()) else {
                if kind == Representation::WaterDots {
                    continue;
                }
                return Err(format!("missing representation {}", kind.name()));
            };
            molecule.representation_masks[kind as usize] =
                mask.as_deref().map(load_mask).transpose()?;
        }
        if !cartoon_dash.is_empty() {
            let mut mask = load_mask(cartoon_dash)?;
            if molecule.atoms.iter().zip(&mask).any(|(atom, &dashed)| {
                dashed && !crate::selection::is_protein_residue(&atom.residue_name)
            }) {
                return Err("cartoon dash requires protein residues".into());
            }
            crate::selection::expand_residues(molecule, &mut mask);
            molecule.cartoon_dash = Some(mask);
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "view restore shares one atom ID lookup and mask validator"
    )]
    fn restore(
        self,
        molecule: &mut Molecule,
        ids: &[String],
        infer_legacy_colors: bool,
        cancel: &Cancellation,
    ) -> Result<RestoredView, String> {
        self.camera.validate()?;
        let style = self.style.restore();
        validate_style(&style)?;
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
            molecule.explicit_color[slot] = row.explicit_color
                || (infer_legacy_colors
                    && row.color.map(f32::to_bits) != molecule.color[slot].map(f32::to_bits));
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
        restore_property_colors(molecule, self.property_colors, &resolve)?;
        restore_selection_lighting(molecule, self.selection_lighting, &resolve)?;
        molecule.stick_colors = restore_stick_colors(self.stick_colors, &resolve)?;
        restore_surface_colors(
            molecule,
            (
                self.surface_potential,
                self.surface_field,
                self.surface_layers,
            ),
            ids.len(),
            &resolve,
            &load_mask,
            cancel,
        )?;
        Self::restore_representation_masks(
            molecule,
            &self.representations,
            &self.cartoon_dash,
            load_mask,
        )?;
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
            style,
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
            SessionCommand::Open(path) => return self.queue_session(path),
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
        let file = self
            .loaded
            .as_ref()
            .ok_or("load a structure before saving a session")?;
        let active = SourceView {
            file,
            molecule: self.mol.as_ref().ok_or("no active molecule")?,
            style: &self.style,
            selections: &self.sel_store,
            measure: &self.measure,
            measurements: &self.named_measurements,
        };
        if self.other_objects.is_empty()
            && self.style.surface_color.is_none()
            && self.scene_measurements.is_empty()
            && self.saved_selection.is_empty()
            && self.object_tree.is_plain_source(file.node, &file.name)
        {
            let data = capture_source(&active, &self.cam, path, link_xtc)?;
            if link_xtc && data.external_xtc.is_empty() {
                return Err("attach an indexed XTC before saving a linked session".into());
            }
            container::write_session(path, &data, link_xtc)?;
        } else {
            let mut sources = Vec::with_capacity(self.other_objects.len() + 1);
            sources.push(SceneSource::capture(&active, &self.cam, path, link_xtc)?);
            for object in &self.other_objects {
                let view = SourceView {
                    file: &object.file,
                    molecule: &object.molecule,
                    style: &object.style,
                    selections: &object.selections,
                    measure: &object.measure,
                    measurements: &object.measurements,
                };
                sources.push(SceneSource::capture(&view, &self.cam, path, link_xtc)?);
            }
            if link_xtc
                && sources
                    .iter()
                    .all(|source| source.state.external_xtc.is_empty())
            {
                return Err("attach an indexed XTC before saving a linked session".into());
            }
            let files: HashMap<_, _> = self
                .displayed_objects()
                .map(|(file, _)| (file.node, file))
                .collect();
            let states: HashMap<_, _> = sources
                .iter()
                .map(|source| (source.id, &source.state))
                .collect();
            let scene_measurements = self
                .scene_measurements
                .iter()
                .map(|(name, &value)| {
                    let value = value.try_map(|endpoint| {
                        let file = files
                            .get(&endpoint.source)
                            .ok_or("unknown measurement source")?;
                        SceneEndpointRow::capture(endpoint, file, states[&endpoint.source])
                    })?;
                    Ok::<_, String>((name.clone(), value))
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            let selection_state =
                selections::SelectionRows::capture(&self.saved_selection, &files, &states)?;
            let surface_colors: BTreeMap<_, _> = self
                .displayed_objects()
                .filter_map(|(file, view)| view.style.surface_color.map(|color| (file.node, color)))
                .collect();
            let data = SceneSession {
                version: Version::for_scene(
                    &self.object_tree,
                    !scene_measurements.is_empty(),
                    &selection_state,
                    !surface_colors.is_empty(),
                    &sources,
                ),
                active_source: file.node,
                tree: self.object_tree.clone(),
                sources,
                scene_measurements,
                selection_state,
                surface_colors,
            };
            container::write_session(path, &data, link_xtc)?;
        }
        Ok(format!("saved session {}", path.display()))
    }

    #[cfg(test)]
    fn open_session(&mut self, path: &Path) -> Result<String, String> {
        let restored = Self::prepare_session(path, &Cancellation::default())?;
        Ok(self.commit_session(restored))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validates and restores each session form before publishing the document"
    )]
    pub(super) fn prepare_session(
        path: &Path,
        cancel: &Cancellation,
    ) -> Result<RestoredSession, String> {
        cancel.check()?;
        let (bytes, version) = container::read_versioned(path, cancel)?;
        cancel.check()?;
        version.validate_major()?;
        let mut document = axmol_app::Document::default();
        let (tree, active, others, measurements, selection_state) = if version
            .required_features
            .iter()
            .any(|name| name == OBJECT_TREE)
        {
            let scene: SceneSession =
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            drop(bytes);
            cancel.check()?;
            version.validate_scene(&scene)?;
            if scene.scene_measurements.len() > MEASUREMENT_LIMIT {
                return Err("too many scene measurements".into());
            }
            let ids: std::collections::HashSet<_> =
                scene.sources.iter().map(|source| source.id).collect();
            if ids.len() != scene.sources.len() || !ids.contains(&scene.active_source) {
                return Err("duplicate source or missing active source in scene session".into());
            }
            scene.tree.validate(&ids)?;
            if scene
                .surface_colors
                .iter()
                .any(|(id, rgb)| !ids.contains(id) || !valid_color(*rgb))
            {
                return Err(
                    "session surface colors contain an unknown source or invalid RGB".into(),
                );
            }
            let mut active = None;
            let mut others = Vec::new();
            for source in scene.sources {
                cancel.check()?;
                if source.state.version.schema_minor == OBJECT_TREE_MINOR
                    || matches!(
                        source.state.version.schema_minor,
                        SELECTION_SURFACES_MINOR | LABEL_OFFSETS_MINOR
                    )
                    || source.state.version.schema_minor == SCENE_MEASUREMENTS_MINOR
                    || source.state.version.schema_minor > SOURCE_SCHEMA_MINOR
                {
                    return Err("unsupported nested source session version".into());
                }
                let mut restored =
                    restore_source(path, &mut document, source.id, source.state, cancel)?;
                restored.object.style.surface_color = scene.surface_colors.get(&source.id).copied();
                if source.id == scene.active_source {
                    active = Some(restored);
                } else {
                    others.push(restored.object);
                }
            }
            let active = active.ok_or("missing active scene source")?;
            let measurements =
                restore_scene_measurements(scene.scene_measurements, &active.object, &others)?;
            let selection_state = scene
                .selection_state
                .restore(&active.object, &others, cancel)?;
            (scene.tree, active, others, measurements, selection_state)
        } else {
            if matches!(
                version.schema_minor,
                OBJECT_TREE_MINOR
                    | SCENE_MEASUREMENTS_MINOR
                    | LABEL_STYLE_MINOR
                    | LABEL_CONTENT_MINOR
                    | DISPLAY_CONTROLS_MINOR
                    | LABEL_BACKGROUND_MINOR
                    | SELECTION_STATE_MINOR
                    | LABEL_TEXT_MINOR
                    | SURFACE_COLORS_MINOR
            ) {
                return Err(format!(
                    "session schema 1.{} requires the object_tree feature",
                    version.schema_minor
                ));
            }
            let state: Session =
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            drop(bytes);
            cancel.check()?;
            let mut tree = ObjectTree::default();
            let id = tree.add_source(&state.source_name)?;
            let active = restore_source(path, &mut document, id, state, cancel)?;
            (
                tree,
                active,
                Vec::new(),
                BTreeMap::new(),
                SelectionState::default(),
            )
        };
        let message = format!(
            "opened {}session {}: record {}/{}, frame {}/{}",
            if active.read_only { "read-only " } else { "" },
            path.display(),
            active.record + 1,
            active.record_count,
            active.frame + 1,
            active.frame_count,
        );
        cancel.check()?;
        Ok(RestoredSession {
            document,
            tree,
            active,
            others,
            measurements,
            selection_state,
            message,
        })
    }

    pub(super) fn commit_session(&mut self, restored: RestoredSession) -> String {
        let RestoredSession {
            document,
            tree,
            active,
            mut others,
            measurements,
            selection_state,
            message,
        } = restored;
        if self.viewport.gpu_enabled() {
            for object in &mut others {
                object.prepare_backbone(&document);
            }
        }
        self.playback.pause();
        self.document = document;
        self.replace_object_tree(tree);
        self.saved_selection = selection_state;
        self.other_objects = others;
        self.loaded = Some(active.object.file);
        self.mol = Some(active.object.molecule);
        self.sequence_panel.show_structure();
        self.graph_view.visible = false;
        self.style = active.object.style;
        self.cam = active.camera;
        self.sel_store = active.object.selections;
        self.measure = active.object.measure;
        self.clear_measurement_workspace();
        self.named_measurements = active.object.measurements;
        self.scene_measurements = measurements;
        self.volume = None;
        self.backbone = None;
        self.viewport.clear();
        self.invalidate_geometry();
        message
    }
}

fn restore_scene_measurements(
    rows: BTreeMap<String, Measurement<SceneEndpointRow>>,
    active: &ObjectWorkspace,
    others: &[ObjectWorkspace],
) -> Result<BTreeMap<String, SceneMeasurement>, String> {
    let files: HashMap<_, _> = std::iter::once(active)
        .chain(others)
        .map(|object| (object.file.node, &object.file))
        .collect();
    rows.into_iter()
        .map(|(name, value)| {
            if !valid_name(&name) {
                return Err(format!("invalid scene measurement name {name:?}"));
            }
            let value = value.try_map(|endpoint| {
                let file = files
                    .get(&endpoint.source)
                    .ok_or_else(|| format!("unknown measurement source #{}", endpoint.source))?;
                endpoint.restore(file)
            })?;
            Ok((name, value))
        })
        .collect()
}

fn capture_source(
    source: &SourceView<'_>,
    camera: &Camera,
    path: &Path,
    link_xtc: bool,
) -> Result<Session, String> {
    let file = source.file;
    let (record, frame) = file.active.ok_or("no active record")?;
    let structures = file.result.structures();
    let is_indexed_xtc = |structure: &ImportedStructure| {
        structure
            .xtc_source()
            .is_some_and(axmol_io::XtcSource::is_indexed)
    };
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
    let view = View::capture(source, camera, ids[record].atoms())?;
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
    Ok(Session {
        version: Version::for_view(&view, structures, !external_xtc.is_empty()),
        source_name: file.name.clone(),
        display_bond_policy: DisplayBondPolicy::AxmolV1,
        records,
        external_xtc,
        active_record: ids[record].record().to_owned(),
        active_frame: ids[record].frame_id(frame).into_owned(),
        bond_display: (view.style.base.bond_display != BondDisplay::default())
            .then_some(view.style.base.bond_display),
        view,
    })
}

fn validate_record_features(
    structures: &[ImportedStructure],
    schema_minor: u16,
    features: &HashSet<&str>,
) -> Result<(), String> {
    if features.contains(GRO_RECORDS) != contains_format(structures, ImportFormat::Gro)
        || (schema_minor == 2 && !features.contains(GRO_RECORDS))
    {
        return Err("session GRO records do not match the schema and required features".into());
    }
    if features.contains(XYZ_RECORDS) != contains_format(structures, ImportFormat::Xyz) {
        return Err("session XYZ records do not match the schema and required features".into());
    }
    if features.contains(GRO_TOPOLOGY_RECORDS)
        != contains_format(structures, ImportFormat::GroTopology)
        || (schema_minor == GRO_TOPOLOGY_MINOR && !features.contains(GRO_TOPOLOGY_RECORDS))
    {
        return Err("session GROMACS topology records do not match the required features".into());
    }
    if features.contains(PDB_VARIANT_RECORDS) != contains_pdb_variants(structures)
        || (schema_minor == PDB_VARIANT_MINOR && !features.contains(PDB_VARIANT_RECORDS))
    {
        return Err("session PDBQT/PQR records do not match the required features".into());
    }
    if features.contains(CRYSTAL_CIF_RECORDS)
        != contains_format(structures, ImportFormat::CrystalCif)
        || (schema_minor == CRYSTAL_CIF_MINOR && !features.contains(CRYSTAL_CIF_RECORDS))
    {
        return Err("session crystal CIF records do not match the required features".into());
    }
    if features.contains(MD_TOPOLOGY_RECORDS) != contains_md_topologies(structures)
        || (schema_minor == MD_TOPOLOGY_MINOR && !features.contains(MD_TOPOLOGY_RECORDS))
    {
        return Err("session MD topology records do not match the required features".into());
    }
    if features.contains(TPR_RECORDS) != contains_format(structures, ImportFormat::Tpr)
        || (schema_minor == TPR_MINOR && !features.contains(TPR_RECORDS))
    {
        return Err("session TPR records do not match the required features".into());
    }
    if features.contains(CML_RECORDS) != contains_format(structures, ImportFormat::Cml)
        || (schema_minor == CML_MINOR && !features.contains(CML_RECORDS))
    {
        return Err("session CML records do not match the required features".into());
    }
    if features.contains(MAESTRO_RECORDS) != contains_format(structures, ImportFormat::Maestro)
        || (schema_minor == MAESTRO_MINOR && !features.contains(MAESTRO_RECORDS))
    {
        return Err("session Maestro records do not match the required features".into());
    }
    if features.contains(BOND_INFERENCE_EDITS)
        != structures
            .iter()
            .any(ImportedStructure::has_bond_inference_edits)
        || (schema_minor == BOND_INFERENCE_EDITS_MINOR && !features.contains(BOND_INFERENCE_EDITS))
    {
        return Err("session bond inference edits do not match the required features".into());
    }
    Ok(())
}

fn restore_source(
    path: &Path,
    document: &mut axmol_app::Document,
    node: NodeId,
    data: Session,
    cancel: &Cancellation,
) -> Result<RestoredSource, String> {
    let version = data.version;
    version.validate_major()?;
    let features = version.validate(&data.view, data.bond_display)?;
    let read_only = version.schema_minor > SOURCE_SCHEMA_MINOR
        || matches!(
            version.schema_minor,
            SELECTION_SURFACES_MINOR | LABEL_OFFSETS_MINOR
        );
    let (mut result, ids) = restore_records(data.records)?;
    validate_record_features(result.structures(), version.schema_minor, &features)?;
    let has_external_rows = !data.external_xtc.is_empty();
    if features.contains(EXTERNAL_XTC) != has_external_rows
        || (version.schema_minor == 3 && !features.contains(EXTERNAL_XTC))
    {
        return Err(
            "session external XTC references do not match the schema and required features".into(),
        );
    }
    if features.contains(TRAJECTORY_PROJECTION)
        != data.external_xtc.iter().any(ExternalXtc::has_projection)
        || (version.schema_minor == 25 && !features.contains(TRAJECTORY_PROJECTION))
    {
        return Err("session trajectory atom projections do not match required features".into());
    }
    if features.contains(COORDINATE_STORE)
        != data.external_xtc.iter().any(ExternalXtc::has_coordinates)
        || (version.schema_minor == 26 && !features.contains(COORDINATE_STORE))
    {
        return Err("session coordinate edits do not match required features".into());
    }
    for external in data.external_xtc {
        external.restore(path, &mut result, &ids, cancel)?;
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
        DisplayBondPolicy::AxmolV1 => {
            Molecule::from_record_frame(structure, frame, &frame_data, name)
                .map_err(|error| error.to_string())?
        }
    };
    let mut view = data.view.restore(
        &mut molecule,
        ids[record].atoms(),
        version.schema_minor < 5,
        cancel,
    )?;
    view.style.bond_display = data.bond_display.unwrap_or_default();
    let frame_count = structure.frame_count();
    let record_count = ids.len();
    let mut file = LoadedFile::register(document, data.source_name, result)?;
    file.node = node;
    file.active = Some((record, frame));
    let (object, _) = file.identity().ok_or("missing session object identity")?;
    document
        .set_object_frame(object, frame_data)
        .map_err(|error| error.to_string())?;
    file.session = Some(SessionState { ids, read_only });
    Ok(RestoredSource {
        object: ObjectWorkspace {
            file,
            molecule,
            style: view.style,
            backbone: None,
            measure: view.measure,
            measurements: view.named_measurements,
            history: crate::History::default(),
            selections: view.selections,
        },
        camera: view.camera,
        frame_count,
        record,
        frame,
        record_count,
        read_only,
    })
}

fn check_inline_trajectory_size(structure: &ImportedStructure) -> Result<(), String> {
    let source = structure
        .trajectory_source()
        .filter(|source| source.is_indexed());
    if source.is_none() && structure.coordinate_store().is_none() {
        return Ok(());
    }
    // Each atom needs one coordinate triplet and two null scalar entries.
    let minimum_bytes = structure
        .frame_count()
        .saturating_mul(structure.topology().atom_count())
        .saturating_mul(16);
    if u64::try_from(minimum_bytes).unwrap_or(u64::MAX) <= container::LIMIT {
        return Ok(());
    }
    let limit = "frames exceed the 128 MiB session payload limit.";
    Err(match source.map(axmol_io::TrajectorySource::format) {
        Some(axmol_io::TrajectoryFormat::Xtc) => {
            format!("XTC {limit} Use Save linked session or save_session --external-xtc.")
        }
        Some(format) => format!("{format} {limit}"),
        None => format!("Coordinate {limit}"),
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
