use std::collections::{BTreeMap, HashMap};

use axmol_core::AtomKey;
use serde::{Deserialize, Serialize};

use crate::labels::{LabelKind, LabelSite, LabelTarget, valid_offset};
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    label_offsets: Vec<LabelOffsetRow>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AtomLabelRow {
    target: SceneEndpointRow,
    label: AtomLabel,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelOffsetRow {
    source: NodeId,
    kind: LabelKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    member: Option<LabelMemberRow>,
    offset: [f32; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelMemberRow {
    record: String,
    id: String,
}

impl LabelOffsetRow {
    fn capture(target: LabelTarget, offset: [f32; 2], source: &Session) -> Result<Self, String> {
        let member = if let Some((record, _, site)) = target.member {
            let record = source
                .records
                .get(record)
                .ok_or("unknown label offset record")?;
            let slot = LabelTarget::slot(site);
            let id = match site {
                LabelSite::Atom(_) => record.atom_id(slot),
                LabelSite::Residue(_) => record.residue_id(slot),
                LabelSite::Chain(_) => record.chain_id(slot),
            }
            .ok_or("unknown label offset member")?;
            Some(LabelMemberRow {
                record: record.record_id().into(),
                id: id.into(),
            })
        } else {
            None
        };
        Ok(Self {
            source: target.source,
            kind: target.kind(),
            member,
            offset,
        })
    }

    fn restore(&self, file: &LoadedFile) -> Result<LabelTarget, String> {
        let member = if let Some(member) = &self.member {
            let records = &file
                .session
                .as_ref()
                .ok_or("missing source session IDs")?
                .ids;
            let (record, ids) = records
                .iter()
                .enumerate()
                .find(|(_, ids)| ids.record() == member.record)
                .ok_or("unknown label offset record")?;
            let ids = match self.kind {
                LabelKind::Atom | LabelKind::SelectionAtom => ids.atoms(),
                LabelKind::Residue | LabelKind::SelectionResidue => ids.residues(),
                LabelKind::Chain | LabelKind::SelectionChain => ids.chains(),
                LabelKind::Name => return Err("name label offset must have no member".into()),
            };
            let slot = ids
                .iter()
                .position(|id| *id == member.id)
                .ok_or("unknown label offset member")?;
            let (selection, site) = self
                .kind
                .resolve(file.result.structures()[record].topology(), slot)
                .ok_or("invalid label offset member")?;
            Some((record, selection, site))
        } else if self.kind == LabelKind::Name {
            None
        } else {
            return Err("molecular label offset requires a member".into());
        };
        Ok(LabelTarget {
            source: self.source,
            member,
        })
    }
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

    pub(super) fn has_label_offsets(&self) -> bool {
        !self.label_offsets.is_empty()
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
        for (&target, &offset) in &state.label_offsets {
            let source = sources
                .get(&target.source)
                .ok_or("unknown label offset source")?;
            rows.label_offsets
                .push(LabelOffsetRow::capture(target, offset, source)?);
        }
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
        for row in self.label_offsets {
            cancel.check()?;
            if !valid_offset(row.offset) || row.offset.into_iter().all(|value| value == 0.0) {
                return Err("invalid label offset in session".into());
            }
            let file = files
                .get(&row.source)
                .ok_or("unknown label offset source")?;
            if state
                .exchange_label_offset(row.restore(file)?, Some(row.offset))
                .is_some()
            {
                return Err("duplicate label offset in session".into());
            }
        }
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
