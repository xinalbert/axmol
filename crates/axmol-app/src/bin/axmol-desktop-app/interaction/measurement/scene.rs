//! Scene measurements bind to a source, its record, and a stable atom key.

use axmol_core::{AtomKey, PositionAngstrom};

use super::{Kind, Measurement};
use crate::{AxmolApp, LoadedFile, object_tree::NodeId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SceneEndpoint {
    pub source: NodeId,
    pub record: usize,
    pub atom: AtomKey,
}

pub(crate) type SceneMeasurement = Measurement<SceneEndpoint>;

impl SceneEndpoint {
    pub(crate) fn slot(self, file: &LoadedFile) -> Result<usize, String> {
        file.result
            .structures()
            .get(self.record)
            .and_then(|structure| structure.topology().atom_index(self.atom))
            .map(axmol_core::AtomIndex::get)
            .ok_or_else(|| format!("atom no longer belongs to source #{}", self.source))
    }

    pub(crate) fn active_slot(self, file: &LoadedFile) -> Result<usize, String> {
        if file.active.is_none_or(|(record, _)| record != self.record) {
            return Err(format!(
                "source #{} must display record {}",
                self.source,
                self.record + 1
            ));
        }
        self.slot(file)
    }
}

impl AxmolApp {
    pub(super) fn measurement_endpoint(
        &self,
        reference: &str,
    ) -> Result<(SceneEndpoint, String), String> {
        let (source, index) = if let Some((source, index)) = reference.split_once(':') {
            let source = source
                .strip_prefix('#')
                .and_then(|id| id.parse::<NodeId>().ok())
                .ok_or_else(|| format!("invalid source in {reference}; use #SOURCE:ATOM"))?;
            (source, index)
        } else {
            (
                self.loaded.as_ref().ok_or("load a molecule first")?.node,
                reference,
            )
        };
        let slot = index
            .parse::<usize>()
            .map_err(|_| format!("invalid zero-based atom index {index}"))?;
        let (file, view) = self
            .displayed_objects()
            .find(|(file, _)| file.node == source)
            .ok_or_else(|| format!("no displayed source #{source}"))?;
        let (record, _) = file.active.ok_or("no active record")?;
        let atom = file.result.structures()[record]
            .topology()
            .atoms()
            .get(slot)
            .ok_or_else(|| format!("atom index {slot} out of range in source #{source}"))?;
        Ok((
            SceneEndpoint {
                source,
                record,
                atom: atom.key(),
            },
            format!(
                "#{source}:{slot} {}",
                crate::raster::describe_atom(view.molecule, slot)
            ),
        ))
    }

    pub(super) fn bind_scene_measurement(
        &self,
        kind: Kind,
        points: &[&str],
    ) -> Result<SceneMeasurement, String> {
        let points = points
            .iter()
            .map(|point| {
                self.measurement_endpoint(point)
                    .map(|(endpoint, _)| endpoint)
            })
            .collect::<Result<Vec<_>, _>>()?;
        kind.bind(&points)
    }

    pub(crate) fn scene_measurement_value(
        &self,
        measurement: SceneMeasurement,
    ) -> Result<f64, String> {
        measurement.evaluate_positions(|endpoint| self.scene_measurement_position(endpoint))
    }

    fn scene_measurement_position(
        &self,
        endpoint: SceneEndpoint,
    ) -> Result<PositionAngstrom, String> {
        let (file, _) = self
            .displayed_objects()
            .find(|(file, _)| file.node == endpoint.source)
            .ok_or_else(|| format!("missing source #{}", endpoint.source))?;
        let slot = endpoint.active_slot(file)?;
        let (object, _) = file.identity().ok_or("no active object")?;
        let object = self
            .document
            .object(object)
            .map_err(|error| error.to_string())?;
        let index = object
            .topology()
            .atom_index(endpoint.atom)
            .ok_or("invalid atom identity")?;
        object.frame().position(index).ok_or_else(|| {
            format!(
                "coordinates missing for #{}:{slot} in this frame",
                endpoint.source
            )
        })
    }

    pub(crate) fn scene_measurement_display_position(
        &self,
        endpoint: SceneEndpoint,
    ) -> Option<[f32; 3]> {
        if !self.object_tree.visible(endpoint.source) {
            return None;
        }
        let (file, view) = self
            .displayed_objects()
            .find(|(file, _)| file.node == endpoint.source)?;
        let atom = view.molecule.atoms.get(endpoint.active_slot(file).ok()?)?;
        atom.present.then_some(atom.pos)
    }

    pub(super) fn scene_measurement_text(&self, measurement: SceneMeasurement) -> String {
        match self.scene_measurement_value(measurement) {
            Ok(value) => measurement.format(value),
            Err(error) => format!("unavailable ({error})"),
        }
    }

    pub(super) fn scene_measurement_references(&self, measurement: SceneMeasurement) -> String {
        let points = measurement
            .slots()
            .iter()
            .map(|&endpoint| {
                let slot = self
                    .displayed_objects()
                    .find(|(file, _)| file.node == endpoint.source)
                    .and_then(|(file, _)| endpoint.slot(file).ok())
                    .map_or_else(|| "?".into(), |slot| slot.to_string());
                format!(
                    "#{}:{slot} (record {})",
                    endpoint.source,
                    endpoint.record + 1
                )
            })
            .collect::<Vec<_>>();
        format!("{} {}", measurement.kind().label(), points.join(", "))
    }
}
