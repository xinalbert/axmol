//! Optional offline CCD templates for structure file imports.

use std::{collections::BTreeMap, path::Path};

use crate::{
    ImportDiagnostic, ImportDiagnosticCode,
    file::{FileImportError, read_structure_bytes_bounded},
};

use super::{CifComponentBond, CifDocument, CifModel, parse_component_bonds, tokenize};

const CCD_FILE_LIMIT: usize = 2 * 1024 * 1024;

pub(super) struct LocalCcd<'a> {
    pub(super) directory: Option<&'a Path>,
    pub(super) cancelled: &'a dyn Fn() -> bool,
}

impl LocalCcd<'_> {
    pub(super) fn supplement(
        &self,
        models: &[CifModel<'_>],
        bonds: &mut Vec<CifComponentBond>,
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) {
        let Some(directory) = self.directory else {
            return;
        };
        if let Err(error) = std::fs::read_dir(directory) {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                0,
                format!("cannot open AXMOL_CCD_DIR {}: {error}", directory.display()),
            ));
            return;
        }
        let mut components = BTreeMap::new();
        for row in models.iter().flat_map(|model| &model.rows) {
            let id = row.identity.residue.label_name;
            if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                components.entry(id).or_insert(row.line);
            }
        }
        for bond in bonds.iter() {
            components.remove(bond.component_id.as_str());
        }
        for (id, line) in components {
            if (self.cancelled)() {
                break;
            }
            match self.read_component(directory, id) {
                Ok(template) => bonds.extend(template),
                Err(error) => diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnresolvedConnection,
                    line,
                    format!("local CCD component {id}: {error}"),
                )),
            }
        }
    }

    fn read_component(&self, directory: &Path, id: &str) -> Result<Vec<CifComponentBond>, String> {
        let path = directory.join(format!("{id}.cif"));
        let bytes = match read_structure_bytes_bounded(&path, CCD_FILE_LIMIT, &self.cancelled) {
            Ok(bytes) => bytes,
            Err(FileImportError::Read(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Vec::new());
            }
            Err(FileImportError::Cancelled) => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let text = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
        let tokens = tokenize(text.trim_start_matches('\u{feff}'), self.cancelled)
            .map_err(|error| error.to_string())?;
        let document =
            CifDocument::parse(&tokens, self.cancelled).map_err(|error| error.to_string())?;
        if document
            .item("_chem_comp.id")
            .is_none_or(|token| token.value != id)
        {
            return Err(format!("expected _chem_comp.id {id}"));
        }
        let mut diagnostics = Vec::new();
        let bonds = parse_component_bonds(&document, &mut diagnostics);
        if let Some(diagnostic) = diagnostics.first() {
            return Err(diagnostic.message().to_owned());
        }
        if bonds
            .iter()
            .any(|bond| bond.component_id != id || bond.first_atom == bond.second_atom)
        {
            return Err("invalid component ID or bond endpoints".into());
        }
        Ok(bonds)
    }
}
