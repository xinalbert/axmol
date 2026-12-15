use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use crate::assembly::{Assemblies, INSTANCE_LIMIT, Rule, Transform};
use crate::{ImportDiagnostic, ImportDiagnosticCode};

use super::{CifDocument, polymer::value};

pub(super) fn read(
    document: &CifDocument<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Arc<Assemblies> {
    let declarations = document.category_rows([
        "_pdbx_struct_assembly_gen.assembly_id",
        "_pdbx_struct_assembly_gen.oper_expression",
        "_pdbx_struct_assembly_gen.asym_id_list",
    ]);
    if declarations.is_empty() {
        return Arc::default();
    }
    let operators = read_operators(document);
    let mut assemblies = Assemblies::new();
    let mut invalid = HashSet::new();
    for [id, expression, chains] in declarations {
        let (Some(name), Some(expression), Some(chains)) =
            (value(id), value(expression), value(chains))
        else {
            if let Some(name) = value(id) {
                invalid.insert(name);
            }
            diagnostic(
                diagnostics,
                id.map_or(1, |token| token.line),
                "incomplete assembly generation row",
            );
            continue;
        };
        let entry = assemblies.entry(name.to_owned()).or_default();
        if let Some(rules) =
            generation_rules(expression, chains, &operators, INSTANCE_LIMIT - entry.len())
        {
            entry.extend(rules);
        } else {
            invalid.insert(name);
            diagnostic(
                diagnostics,
                id.map_or(1, |token| token.line),
                &format!("invalid or unsupported operators or chains for assembly {name:?}"),
            );
        }
    }
    assemblies.retain(|name, _| !invalid.contains(name.as_str()));
    Arc::new(assemblies)
}

fn read_operators<'a>(document: &'a CifDocument<'_>) -> HashMap<&'a str, Option<Transform>> {
    let mut operators = HashMap::new();
    for [id, m11, m12, m13, v1, m21, m22, m23, v2, m31, m32, m33, v3] in document.category_rows([
        "_pdbx_struct_oper_list.id",
        "_pdbx_struct_oper_list.matrix[1][1]",
        "_pdbx_struct_oper_list.matrix[1][2]",
        "_pdbx_struct_oper_list.matrix[1][3]",
        "_pdbx_struct_oper_list.vector[1]",
        "_pdbx_struct_oper_list.matrix[2][1]",
        "_pdbx_struct_oper_list.matrix[2][2]",
        "_pdbx_struct_oper_list.matrix[2][3]",
        "_pdbx_struct_oper_list.vector[2]",
        "_pdbx_struct_oper_list.matrix[3][1]",
        "_pdbx_struct_oper_list.matrix[3][2]",
        "_pdbx_struct_oper_list.matrix[3][3]",
        "_pdbx_struct_oper_list.vector[3]",
    ]) {
        let Some(id) = value(id) else { continue };
        let rows = [
            [m11, m12, m13, v1],
            [m21, m22, m23, v2],
            [m31, m32, m33, v3],
        ];
        let transform = Transform(rows.map(|row| {
            row.map(|token| {
                value(token)
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(f64::NAN)
            })
        }));
        operators
            .entry(id)
            .and_modify(|existing| *existing = None)
            .or_insert_with(|| transform.is_rigid().then_some(transform));
    }
    operators
}

fn generation_rules(
    expression: &str,
    chains: &str,
    operators: &HashMap<&str, Option<Transform>>,
    remaining: usize,
) -> Option<Vec<Rule>> {
    let chains: BTreeSet<_> = chains
        .split(',')
        .map(str::trim)
        .map(str::to_owned)
        .collect();
    if chains.contains("") || chains.len() > INSTANCE_LIMIT {
        return None;
    }
    let expression = expression.trim();
    let groups = if expression.starts_with('(') {
        let mut groups = Vec::new();
        let mut tail = expression;
        while !tail.is_empty() {
            let (group, rest) = tail.strip_prefix('(')?.split_once(')')?;
            groups.push(group);
            if groups.len() > 16 {
                return None;
            }
            tail = rest.trim_start();
        }
        groups
    } else {
        vec![expression]
    };
    let limit = remaining.min(INSTANCE_LIMIT / chains.len());
    let mut products = vec![(Vec::new(), Transform::IDENTITY)];
    for group in groups {
        let ids = operation_ids(group, operators, limit)?;
        if products.len().checked_mul(ids.len())? > limit {
            return None;
        }
        let mut next = Vec::new();
        for (prefix, lhs) in products {
            for id in &ids {
                let rhs = operators.get(id.as_str()).copied().flatten()?;
                let mut path = prefix.clone();
                path.push(id.clone());
                next.push((path, lhs.compose(rhs)));
            }
        }
        products = next;
    }
    Some(
        products
            .into_iter()
            .map(|(operators, transform)| Rule {
                chains: chains.clone(),
                operators,
                transform,
            })
            .collect(),
    )
}

fn operation_ids(
    group: &str,
    operators: &HashMap<&str, Option<Transform>>,
    limit: usize,
) -> Option<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    for part in group.split(',').map(str::trim) {
        if operators.contains_key(part) {
            ids.insert(part.to_owned());
        } else {
            let (start, end) = part.split_once('-')?;
            let start = start.trim().parse::<usize>().ok()?;
            let end = end.trim().parse::<usize>().ok()?;
            if start > end || end - start >= limit {
                return None;
            }
            ids.extend((start..=end).map(|id| id.to_string()));
        }
        if ids.len() > limit {
            return None;
        }
    }
    Some(ids)
}

fn diagnostic(diagnostics: &mut Vec<ImportDiagnostic>, line: usize, message: &str) {
    diagnostics.push(ImportDiagnostic::warning(
        ImportDiagnosticCode::InvalidOptionalField,
        line,
        message,
    ));
}
