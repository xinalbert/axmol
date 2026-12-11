use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use crate::{ChainSequence, ImportDiagnostic, ImportDiagnosticCode};

use super::{CifDocument, CifToken};

type Positions = BTreeMap<usize, BTreeSet<String>>;

pub(super) fn read(
    document: &CifDocument,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Arc<[ChainSequence]> {
    let mut entities = HashMap::<_, Positions>::new();
    let mut invalid = HashSet::new();
    for [entity, number, monomer] in document.category_rows([
        "_entity_poly_seq.entity_id",
        "_entity_poly_seq.num",
        "_entity_poly_seq.mon_id",
    ]) {
        let Some(id) = value(entity) else {
            warn(diagnostics, entity, "polymer sequence row lacks entity ID");
            continue;
        };
        let number = value(number).and_then(|text| text.parse::<usize>().ok());
        if let (Some(number), Some(monomer)) = (number.filter(|&n| n > 0), value(monomer)) {
            entities
                .entry(id)
                .or_default()
                .entry(number)
                .or_default()
                .insert(monomer.into());
        } else {
            invalid.insert(id);
            warn(
                diagnostics,
                entity,
                format!("invalid polymer sequence row for entity {id:?}"),
            );
        }
    }
    let mut sequences = HashMap::<_, Arc<[Vec<String>]>>::new();
    for (id, positions) in entities {
        if !invalid.contains(id) {
            let monomers = positions
                .into_values()
                .map(|names| names.into_iter().collect())
                .collect();
            sequences.insert(id, monomers);
        }
    }
    if sequences.is_empty() {
        return Arc::default();
    }

    let mut chains = BTreeMap::<_, BTreeSet<_>>::new();
    let mut authors = HashMap::<_, BTreeSet<_>>::new();
    for [label, entity] in document.category_rows(["_struct_asym.id", "_struct_asym.entity_id"]) {
        if let (Some(label), Some(entity)) = (value(label), value(entity)) {
            chains.entry(label).or_default().insert(entity);
        }
    }
    for [label, entity, author] in document.category_rows([
        "_atom_site.label_asym_id",
        "_atom_site.label_entity_id",
        "_atom_site.auth_asym_id",
    ]) {
        if let Some(label) = value(label) {
            if let Some(entity) = value(entity) {
                chains.entry(label).or_default().insert(entity);
            }
            if let Some(author) = value(author) {
                authors.entry(label).or_default().insert(author);
            }
        }
    }
    for [label, entity, author] in document.category_rows([
        "_pdbx_poly_seq_scheme.asym_id",
        "_pdbx_poly_seq_scheme.entity_id",
        "_pdbx_poly_seq_scheme.pdb_strand_id",
    ]) {
        if let Some(label) = value(label) {
            if let Some(entity) = value(entity) {
                chains.entry(label).or_default().insert(entity);
            }
            if let Some(author) = value(author) {
                authors.entry(label).or_default().insert(author);
            }
        }
    }
    chains
        .into_iter()
        .filter_map(|(label, entities)| {
            if entities.len() != 1 {
                warn(
                    diagnostics,
                    None,
                    format!("conflicting entity IDs for polymer chain {label:?}"),
                );
                return None;
            }
            let monomers = sequences.get(entities.first()?)?.clone();
            let author_chain = authors
                .get(label)
                .filter(|ids| ids.len() == 1)
                .and_then(BTreeSet::first)
                .map(ToString::to_string);
            Some(ChainSequence {
                author_chain,
                label_chain: Some(label.into()),
                monomers,
            })
        })
        .collect()
}

pub(super) fn value(token: Option<&CifToken>) -> Option<&str> {
    token.and_then(|token| {
        (!token.value.is_empty() && (token.quoted || !matches!(token.value.as_str(), "." | "?")))
            .then_some(token.value.as_str())
    })
}

fn warn(
    diagnostics: &mut Vec<ImportDiagnostic>,
    token: Option<&CifToken>,
    message: impl Into<String>,
) {
    diagnostics.push(ImportDiagnostic::warning(
        ImportDiagnosticCode::InvalidOptionalField,
        token.map_or(1, |token| token.line),
        message,
    ));
}
