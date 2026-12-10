//! Portable session references to indexed XTC files.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

mod coordinates;
use coordinates::ExternalCoordinates;

use axmol_io::{
    ImportResult, ImportedStructure, MdcrdBox, TrajectoryFormat,
    session::{StructureIds, StructureSnapshot, restore_records},
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AtomOrder {
    SourceAtomOrderV1,
    RetainedSourceSlotsV1 {
        seed: Box<StructureSnapshot>,
        slots: Vec<usize>,
    },
}

#[derive(Serialize, Deserialize)]
pub(super) struct ExternalXtc {
    record: String,
    path: String,
    sha256: String,
    frame_count: usize,
    atom_order: AtomOrder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    coordinates: Option<ExternalCoordinates>,
}

impl ExternalXtc {
    pub(super) fn has_coordinates(&self) -> bool {
        self.coordinates.is_some()
    }

    pub(super) fn has_projection(&self) -> bool {
        matches!(self.atom_order, AtomOrder::RetainedSourceSlotsV1 { .. })
    }

    pub(super) fn capture(
        session: &Path,
        structure: &ImportedStructure,
        ids: &StructureIds,
    ) -> Result<Self, String> {
        let source = structure.xtc_source().ok_or("missing XTC source")?;
        let file = fs::canonicalize(source.path())
            .map_err(|error| format!("XTC {}: {error}", source.path().display()))?;
        let base = fs::canonicalize(session_directory(session))
            .map_err(|error| format!("session directory: {error}"))?;
        if session
            .file_name()
            .is_some_and(|name| base.join(name) == file)
        {
            return Err("session destination is the attached XTC source".into());
        }
        let path = relative_path(&base, &file)?;
        let sha256 = source
            .indexed_sha256(&file)
            .map_err(|error| format!("XTC {}: {error}", file.display()))?;
        Ok(Self {
            coordinates: ExternalCoordinates::capture(session, structure, ids.record())?,
            record: ids.record().to_owned(),
            path,
            sha256,
            frame_count: structure.frame_count(),
            atom_order: if let Some((seed, slots)) = source.atom_projection() {
                AtomOrder::RetainedSourceSlotsV1 {
                    seed: Box::new(
                        StructureSnapshot::capture_seed(seed, &StructureIds::new(0, seed))
                            .map_err(|error| error.to_string())?,
                    ),
                    slots: slots
                        .iter()
                        .copied()
                        .collect::<Option<Vec<_>>>()
                        .ok_or("missing retained atom slot")?,
                }
            } else {
                AtomOrder::SourceAtomOrderV1
            },
        })
    }

    pub(super) fn restore(
        self,
        session: &Path,
        result: &mut ImportResult,
        ids: &[StructureIds],
        cancel: &crate::jobs::Cancellation,
    ) -> Result<(), String> {
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("external XTC SHA-256 must contain 64 lowercase hexadecimal digits".into());
        }
        if !valid_path(&self.path) {
            return Err(format!("invalid relative XTC path {:?}", self.path));
        }
        let record = ids
            .iter()
            .position(|ids| ids.record() == self.record)
            .ok_or_else(|| format!("unknown external XTC record {:?}", self.record))?;
        if ids[record].frames() != ["frame-1"] || result.structures()[record].xtc_source().is_some()
        {
            return Err(format!(
                "external XTC record {:?} requires one frame-1 seed and one reference",
                self.record
            ));
        }
        let path = session_directory(session).join(self.path.split('/').collect::<PathBuf>());
        match self.atom_order {
            AtomOrder::SourceAtomOrderV1 => {
                let prepared = result
                    .trajectory_binding(record, &path, TrajectoryFormat::Xtc, MdcrdBox::Auto)
                    .and_then(|binding| binding.prepare(&|| cancel.is_cancelled()))
                    .map_err(|error| error.to_string())?;
                result
                    .install_trajectory(record, prepared)
                    .map_err(|error| error.to_string())?;
            }
            AtomOrder::RetainedSourceSlotsV1 { seed, slots } => {
                let (original, _) = restore_records(vec![*seed])?;
                let prepared = original
                    .trajectory_binding(0, &path, TrajectoryFormat::Xtc, MdcrdBox::Auto)
                    .and_then(|binding| binding.prepare(&|| cancel.is_cancelled()))
                    .map_err(|error| error.to_string())?;
                result.install_projected_trajectory(
                    record,
                    prepared,
                    &original.structures()[0],
                    &slots,
                )?;
            }
        }
        let structure = &result.structures()[record];
        let source = structure
            .xtc_source()
            .ok_or("missing restored XTC source")?;
        if structure.frame_count() != self.frame_count {
            return Err(format!(
                "XTC {}: frame count differs from session",
                path.display()
            ));
        }
        let sha256 = source
            .indexed_sha256_cancellable(&path, &|| cancel.is_cancelled())
            .map_err(|error| format!("XTC {}: {error}", path.display()))?;
        if sha256 != self.sha256 {
            return Err(format!(
                "XTC {}: SHA-256 differs from session",
                path.display()
            ));
        }
        if let Some(coordinates) = self.coordinates {
            let restored = coordinates.restore(session, &result.structures()[record], cancel)?;
            result
                .replace_record(record, restored)
                .ok_or("missing edited coordinate record")?;
        }
        Ok(())
    }
}

fn session_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn valid_path(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !part.is_empty() && part != ".")
        && path.rsplit('/').next().is_some_and(|name| name != "..")
}

fn relative_path(base: &Path, file: &Path) -> Result<String, String> {
    for (parents, ancestor) in base.ancestors().enumerate() {
        if let Ok(remainder) = file.strip_prefix(ancestor) {
            let mut parts = vec![".."; parents];
            for component in remainder.components() {
                let Component::Normal(part) = component else {
                    return Err("XTC and session must share a filesystem root".into());
                };
                parts.push(part.to_str().ok_or("XTC reference path must be UTF-8")?);
            }
            let path = parts.join("/");
            return valid_path(&path).then_some(path).ok_or_else(|| {
                "XTC path cannot be written as a portable relative reference".into()
            });
        }
    }
    Err("XTC and session must share a filesystem root".into())
}
