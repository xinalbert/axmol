use std::collections::{BTreeMap, BTreeSet};

use crate::assembly::{Assemblies, INSTANCE_LIMIT, Rule, Transform};
use crate::{ImportDiagnostic, ImportDiagnosticCode};

#[derive(Default)]
struct Block<'a> {
    ids: Vec<&'a str>,
    groups: Vec<Group>,
}

struct Group {
    line: usize,
    chains: BTreeSet<String>,
    operations: BTreeMap<String, [Option<[f64; 4]>; 3]>,
    invalid: bool,
}

pub(super) fn read(
    remarks: Vec<(usize, &str)>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Assemblies {
    let mut result = Assemblies::new();
    let mut invalid = BTreeSet::new();
    let mut block = Block::default();
    for (line, text) in remarks {
        if let Some(ids) = text.strip_prefix("BIOMOLECULE:") {
            append(block, &mut result, &mut invalid, diagnostics);
            block = Block {
                ids: ids
                    .split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .collect(),
                groups: Vec::new(),
            };
        } else if let Some(list) = text
            .strip_prefix("APPLY THE FOLLOWING TO CHAINS:")
            .or_else(|| text.strip_prefix("IN ADDITION APPLY THE FOLLOWING TO CHAINS:"))
        {
            block.groups.push(Group {
                line,
                chains: chain_names(list).collect(),
                operations: BTreeMap::new(),
                invalid: false,
            });
        } else if let Some(group) = block.groups.last_mut() {
            if let Some(list) = text.strip_prefix("AND CHAINS:") {
                group.chains.extend(chain_names(list));
            } else if text.starts_with("BIOMT") && add_row(group, text).is_none() {
                group.invalid = true;
            }
        }
    }
    append(block, &mut result, &mut invalid, diagnostics);
    result.retain(|id, rules| !rules.is_empty() && !invalid.contains(id));
    result
}

fn chain_names(list: &str) -> impl Iterator<Item = String> {
    list.split(',')
        .map(str::trim)
        .filter(|chain| !chain.is_empty())
        .map(|chain| {
            if chain.eq_ignore_ascii_case("NULL") {
                String::new()
            } else {
                chain.into()
            }
        })
}

fn add_row(group: &mut Group, text: &str) -> Option<()> {
    let mut fields = text.split_ascii_whitespace();
    let index = match fields.next()? {
        "BIOMT1" => 0,
        "BIOMT2" => 1,
        "BIOMT3" => 2,
        _ => return None,
    };
    let id = fields.next()?;
    let row = [
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    ];
    let slot = &mut group.operations.entry(id.into()).or_default()[index];
    (fields.next().is_none() && slot.replace(row).is_none()).then_some(())
}

fn append(
    block: Block<'_>,
    result: &mut Assemblies,
    invalid: &mut BTreeSet<String>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) {
    for group in block.groups {
        let rules = group
            .operations
            .into_iter()
            .map(|(id, rows)| {
                let [Some(a), Some(b), Some(c)] = rows else {
                    return None;
                };
                let transform = Transform([a, b, c]);
                if !transform.is_rigid() {
                    return None;
                }
                // BIOMT identifiers can restart in a subsequent chain group.
                let operators = std::iter::once(id)
                    .chain(transform.0.iter().flatten().map(|&value| {
                        if value == 0.0 {
                            "0".into()
                        } else {
                            value.to_bits().to_string()
                        }
                    }))
                    .collect();
                Some(Rule {
                    chains: group.chains.clone(),
                    operators,
                    transform,
                })
            })
            .collect::<Option<Vec<_>>>();
        let Some(rules) = rules.filter(|rules| {
            !group.invalid
                && !rules.is_empty()
                && !group.chains.is_empty()
                && rules.len() <= INSTANCE_LIMIT / group.chains.len()
        }) else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidOptionalField,
                group.line,
                "invalid or incomplete REMARK 350 BIOMT group",
            ));
            invalid.extend(block.ids.iter().map(|&id| id.into()));
            continue;
        };
        for id in &block.ids {
            let entry = result.entry((*id).into()).or_default();
            if entry.len() + rules.len() <= INSTANCE_LIMIT {
                entry.extend(rules.iter().cloned());
            } else {
                invalid.insert((*id).into());
            }
        }
    }
}
