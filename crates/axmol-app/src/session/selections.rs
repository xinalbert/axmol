use std::collections::{BTreeMap, HashMap};

use axmol_core::AtomKey;
use serde::{Deserialize, Serialize};

use crate::saved_selection::{AtomLabel, AtomLabelContent, MAX_LABEL_TEXT_CHARS};

use super::{
    Cancellation, LoadedFile, NodeId, ObjectWorkspace, SceneEndpoint, SceneEndpointRow,
    SelectionState, Session,
};

#[derive(Serialize, Deserialize, Default)]
pub(super) struct SelectionRows {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    atom_labels: Vec<AtomLabelRow>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    saved_selections: BTreeMap<String, Vec<SceneEndpointRow>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    selection_surfaces: BTreeMap<String, bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AtomLabelRow {
    target: SceneEndpointRow,
    label: AtomLabel,
}

impl SelectionRows {
    pub(super) fn is_empty(&self) -> bool {
        self.atom_labels.is_empty() && self.saved_selections.is_empty()
    }

    pub(super) fn has_label_text(&self) -> bool {
        self.atom_labels
            .iter()
            .any(|row| matches!(row.label.content, AtomLabelContent::Text { .. }))
    }

    pub(super) fn has_selection_surfaces(&self) -> bool {
        !self.selection_surfaces.is_empty()
    }

    pub(super) fn capture(
        state: &SelectionState,
        files: &HashMap<NodeId, &LoadedFile>,
        sources: &HashMap<NodeId, &Session>,
    ) -> Result<Self, String> {
        let capture = |atom: SceneEndpoint| {
            let file = files.get(&atom.source).ok_or("unknown selection source")?;
            let source = sources
                .get(&atom.source)
                .ok_or("unknown selection source")?;
            SceneEndpointRow::capture(atom, file, source)
        };
        let mut rows = Self::default();
        for (&(source, record), labels) in &state.labels {
            for (&atom, label) in labels {
                rows.atom_labels.push(AtomLabelRow {
                    target: capture(SceneEndpoint {
                        source,
                        record,
                        atom,
                    })?,
                    label: label.clone(),
                });
            }
        }
        for (name, atoms) in &state.saved {
            // A script may use a zero-match selection during the current run.
            // The session schema stores only selections with stable atom members.
            if atoms.is_empty() {
                continue;
            }
            rows.saved_selections.insert(
                name.clone(),
                atoms
                    .iter()
                    .copied()
                    .map(capture)
                    .collect::<Result<_, _>>()?,
            );
        }
        rows.selection_surfaces = state
            .surfaces
            .iter()
            .map(|(name, surface)| (name.clone(), surface.shown))
            .collect();
        Ok(rows)
    }

    pub(super) fn restore(
        self,
        active: &ObjectWorkspace,
        others: &[ObjectWorkspace],
        cancel: &Cancellation,
    ) -> Result<SelectionState, String> {
        let files: HashMap<_, _> = std::iter::once(active)
            .chain(others)
            .map(|object| (object.file.node, &object.file))
            .collect();
        let mut lookups = HashMap::new();
        let mut resolve = |row: &SceneEndpointRow| {
            cancel.check()?;
            let file = files.get(&row.source).ok_or("unknown selection source")?;
            let records = lookups.entry(row.source).or_insert_with(HashMap::new);
            restore_atom(file, records, row)
        };
        let mut state = SelectionState::default();
        for row in self.atom_labels {
            if let AtomLabelContent::Text { text } = &row.label.content
                && (text.is_empty() || text.chars().count() > MAX_LABEL_TEXT_CHARS)
            {
                return Err("invalid atom label text length in session".into());
            }
            let atom = resolve(&row.target)?;
            if state.exchange_label(atom, Some(row.label)).is_some() {
                return Err("duplicate atom label in session".into());
            }
        }
        for (name, rows) in self.saved_selections {
            axmol_app::commands::validate_selection_name(&name)
                .map_err(|error| error.to_string())?;
            let name = name.to_ascii_lowercase();
            let mut atoms = rows
                .iter()
                .map(&mut resolve)
                .collect::<Result<Vec<_>, _>>()?;
            atoms.sort_unstable();
            if atoms.is_empty() || atoms.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(format!(
                    "invalid atom membership for saved selection {name:?}"
                ));
            }
            if state.saved.insert(name, atoms).is_some() {
                return Err("duplicate saved selection name".into());
            }
        }
        for (name, shown) in self.selection_surfaces {
            if !state.saved.contains_key(&name) {
                return Err(format!("unknown saved selection for surface {name:?}"));
            }
            state.set_surface(&name, shown)?;
        }
        Ok(state)
    }
}

type RecordLookup<'a> = HashMap<&'a str, (usize, HashMap<&'a str, AtomKey>)>;

fn restore_atom<'a>(
    file: &'a LoadedFile,
    records: &mut RecordLookup<'a>,
    row: &SceneEndpointRow,
) -> Result<SceneEndpoint, String> {
    if !records.contains_key(row.record.as_str()) {
        let ids = &file
            .session
            .as_ref()
            .ok_or("missing source session IDs")?
            .ids;
        let (record, ids) = ids
            .iter()
            .enumerate()
            .find(|(_, ids)| ids.record() == row.record)
            .ok_or("unknown selection record")?;
        let atoms = ids
            .atoms()
            .iter()
            .map(String::as_str)
            .zip(
                file.result.structures()[record]
                    .topology()
                    .atoms()
                    .iter()
                    .map(axmol_core::Atom::key),
            )
            .collect();
        records.insert(ids.record(), (record, atoms));
    }
    let (record, atoms) = &records[row.record.as_str()];
    let atom = *atoms
        .get(row.atom.as_str())
        .ok_or("unknown selection atom")?;
    Ok(SceneEndpoint {
        source: row.source,
        record: *record,
        atom,
    })
}
