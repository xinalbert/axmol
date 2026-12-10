//! Lossless coordinate sidecars for edited, linked trajectories.

use std::{fs::File, path::Path};

use axmol_io::{CoordinateStore, ImportedStructure};
use serde::{Deserialize, Serialize};

use crate::jobs::Cancellation;

use super::{relative_path, session_directory, valid_path};

#[derive(Serialize, Deserialize)]
pub(super) struct ExternalCoordinates {
    path: String,
    sha256: String,
}

impl ExternalCoordinates {
    pub(super) fn capture(
        session: &Path,
        structure: &ImportedStructure,
        record: &str,
    ) -> Result<Option<Self>, String> {
        let Some(store) = structure.coordinate_store() else {
            return Ok(None);
        };
        let directory = session_directory(session);
        let mut scratch = tempfile::Builder::new()
            .prefix(".axmol-coordinates-")
            .tempfile_in(directory)
            .map_err(|e| e.to_string())?;
        store
            .write_to(structure, scratch.as_file_mut())
            .map_err(|e| format!("coordinate sidecar: {e}"))?;
        let sha256 = CoordinateStore::file_sha256(scratch.as_file_mut(), &|| false)
            .map_err(|e| e.to_string())?;
        // Digest names preserve previous saves and never overwrite an existing source.
        let name = format!("axmol-{record}-{sha256}.axcoords");
        let destination = directory.join(name);
        if destination.exists() {
            let mut existing = File::open(&destination).map_err(|e| e.to_string())?;
            if CoordinateStore::file_sha256(&mut existing, &|| false).map_err(|e| e.to_string())?
                != sha256
            {
                return Err("existing coordinate sidecar has changed".into());
            }
        } else {
            scratch
                .persist_noclobber(&destination)
                .map_err(|e| e.to_string())?;
        }
        let base = std::fs::canonicalize(directory).map_err(|e| e.to_string())?;
        let file = std::fs::canonicalize(destination).map_err(|e| e.to_string())?;
        Ok(Some(Self {
            path: relative_path(&base, &file)?,
            sha256,
        }))
    }

    pub(super) fn restore(
        self,
        session: &Path,
        structure: &ImportedStructure,
        cancel: &Cancellation,
    ) -> Result<ImportedStructure, String> {
        if !valid_path(&self.path)
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid coordinate sidecar path or SHA-256".into());
        }
        let path = session_directory(session).join(self.path);
        let mut file =
            File::open(&path).map_err(|e| format!("coordinates {}: {e}", path.display()))?;
        let cancelled = || cancel.is_cancelled();
        if CoordinateStore::file_sha256(&mut file, &cancelled).map_err(|e| e.to_string())?
            != self.sha256
        {
            return Err(format!(
                "coordinates {}: SHA-256 differs from session",
                path.display()
            ));
        }
        let store = CoordinateStore::read_from(
            &mut file,
            structure.shared_topology(),
            structure.frame_count(),
            &cancelled,
        )
        .map_err(|e| e.to_string())?;
        structure
            .with_coordinate_store(store)
            .map_err(|e| e.to_string())
    }
}
