//! Processed GROMACS topology bound to a single GRO snapshot in source atom order.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::Path,
};

use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, Element,
    ResidueNumber, ResidueSpec, TopologyBuilder,
};

use crate::{
    AtomAnnotation, CoordinateDimension, ImportDiagnostic, ImportDiagnosticCode, ImportFormat,
    ImportProvenance, ImportResult, ImportedStructure, RecordMetadata,
    file::{check_cancelled, read_structure_bytes},
};

use super::gro;

/// Failure to read, interpret, or bind a GROMACS topology and snapshot.
#[derive(Debug)]
pub struct GromacsTopologyError(String);

impl fmt::Display for GromacsTopologyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for GromacsTopologyError {}

fn at(path: impl fmt::Display, error: impl fmt::Display) -> GromacsTopologyError {
    GromacsTopologyError(format!("{path}: {error}"))
}

/// Opens a processed TOP or a self-contained ITP with a matching GRO snapshot.
///
/// Atoms and covalent connections follow the topology, and coordinates, box and
/// time come from GRO. Force-field interaction parameters are outside this import.
///
/// # Errors
///
/// Returns a file or line-specific error for malformed input, preprocessing
/// directives, missing templates, or inconsistent topology and coordinate rows.
pub fn import_gromacs_topology(
    topology: impl AsRef<Path>,
    coordinates: impl AsRef<Path>,
) -> Result<ImportResult, GromacsTopologyError> {
    import_gromacs_topology_cancellable(topology, coordinates, &|| false)
}

/// Loads the paired files, checking for cancellation while reading and between parser phases.
///
/// # Errors
/// Returns a source diagnostic on cancellation or any failure of [`import_gromacs_topology`].
pub fn import_gromacs_topology_cancellable(
    topology: impl AsRef<Path>,
    coordinates: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, GromacsTopologyError> {
    let topology = topology.as_ref();
    let coordinates = coordinates.as_ref();
    let single_template = match extension(topology).map(str::to_ascii_lowercase).as_deref() {
        Some("top") => false,
        Some("itp") => true,
        _ => return Err(at(topology.display(), "expected a .top or .itp topology")),
    };
    if !extension(coordinates).is_some_and(|ext| ext.eq_ignore_ascii_case("gro")) {
        return Err(at(
            coordinates.display(),
            "expected a .gro coordinate snapshot",
        ));
    }
    let top =
        read_structure_bytes(topology, cancelled).map_err(|error| at(topology.display(), error))?;
    let top = std::str::from_utf8(&top)
        .map_err(|error| at(topology.display(), error))?
        .trim_start_matches('\u{feff}');
    let topology = parse_topology(top, single_template, cancelled)
        .map_err(|error| at(topology.display(), error))?;
    let gro = read_structure_bytes(coordinates, cancelled)
        .map_err(|error| at(coordinates.display(), error))?;
    let gro = std::str::from_utf8(&gro).map_err(|error| at(coordinates.display(), error))?;
    let snapshot =
        gro::parse_snapshot(gro, cancelled).map_err(|error| at(coordinates.display(), error))?;
    check_cancelled(cancelled).map_err(|error| at(coordinates.display(), error))?;
    let result = bind(topology, &snapshot, cancelled);
    check_cancelled(cancelled).map_err(|error| at(coordinates.display(), error))?;
    result.map_err(|error| at(coordinates.display(), error))
}

pub(crate) fn extension(path: &Path) -> Option<&str> {
    if path.extension()?.eq_ignore_ascii_case("gz") {
        Path::new(path.file_stem()?).extension()?.to_str()
    } else {
        path.extension()?.to_str()
    }
}

#[derive(Clone, Copy, Default)]
enum Section {
    #[default]
    Start,
    Other,
    AtomTypes,
    MoleculeType,
    Atoms,
    Bonds,
    Constraints,
    Settles,
    Molecules,
}

impl Section {
    fn parse(name: &str) -> Result<Self, String> {
        Ok(match name {
            "atomtypes" => Self::AtomTypes,
            "moleculetype" => Self::MoleculeType,
            "atoms" => Self::Atoms,
            "bonds" => Self::Bonds,
            "constraints" => Self::Constraints,
            "settles" => Self::Settles,
            "molecules" => Self::Molecules,
            "defaults"
            | "bondtypes"
            | "constrainttypes"
            | "pairtypes"
            | "angletypes"
            | "dihedraltypes"
            | "nonbond_params"
            | "cmaptypes"
            | "system"
            | "pairs"
            | "pairs_nb"
            | "angles"
            | "dihedrals"
            | "exclusions"
            | "position_restraints"
            | "distance_restraints"
            | "dihedral_restraints"
            | "orientation_restraints"
            | "angle_restraints"
            | "angle_restraints_z"
            | "cmap"
            | "polarization"
            | "thole_polarization"
            | "water_polarization"
            | "virtual_sites1"
            | "virtual_sites2"
            | "virtual_sites3"
            | "virtual_sites4"
            | "virtual_sitesn" => Self::Other,
            _ => return Err(format!("unsupported [{name}] section")),
        })
    }
}

struct AtomType {
    element: Option<Element>,
    charge: f64,
}

struct Atom<'a> {
    kind: &'a str,
    residue_number: &'a str,
    residue: &'a str,
    name: &'a str,
    charge: Option<f64>,
}

#[derive(Default)]
struct Template<'a> {
    atoms: Vec<Atom<'a>>,
    links: Vec<([usize; 2], usize, bool)>,
}

#[derive(Default)]
struct TopologySource<'a> {
    templates: HashMap<&'a str, Template<'a>>,
    composition: Vec<(&'a str, usize, usize)>,
    types: HashMap<&'a str, AtomType>,
}

fn parse_topology<'a>(
    text: &'a str,
    itp: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<TopologySource<'a>, String> {
    let mut source = TopologySource::default();
    let mut template = None;
    let mut section = Section::Start;
    let mut has_composition = false;
    for (index, line) in text.lines().enumerate() {
        if index % 1024 == 0 {
            check_cancelled(cancelled).map_err(|error| error.to_string())?;
        }
        let number = index + 1;
        let content = line.split(';').next().unwrap_or_default().trim();
        if content.is_empty() {
            continue;
        }
        let result = if content.starts_with('#') {
            Err("preprocessor directive requires a topology expanded with gmx grompp -pp".into())
        } else if let Some(name) = content.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            Section::parse(name.trim()).map(|next| {
                section = next;
                if matches!(next, Section::MoleculeType | Section::Molecules)
                    || name.trim() == "system"
                {
                    template = None;
                }
                has_composition |= matches!(next, Section::Molecules);
            })
        } else if content.starts_with('[') {
            Err("expected a closing `]` on the topology section header".into())
        } else {
            source.row(section, &mut template, number, content)
        };
        result.map_err(|message| format!("line {number}: {message}"))?;
    }
    if !has_composition && itp && source.templates.len() == 1 {
        source
            .composition
            .extend(source.templates.keys().map(|&name| (name, 1, 1)));
    }
    if source.composition.is_empty() {
        return Err(
            "expected [ molecules ] or a self-contained ITP with one [ moleculetype ]".into(),
        );
    }
    for (&name, template) in &source.templates {
        if template.atoms.is_empty() {
            return Err(format!("molecule type {name} has no [ atoms ] rows"));
        }
        for (index, &([a, b], line, _)) in template.links.iter().enumerate() {
            if index % 1024 == 0 {
                check_cancelled(cancelled).map_err(|error| error.to_string())?;
            }
            if a == b || a >= template.atoms.len() || b >= template.atoms.len() {
                return Err(format!(
                    "line {line}: invalid atom endpoints in molecule type {name}"
                ));
            }
        }
    }
    Ok(source)
}

impl<'a> TopologySource<'a> {
    fn row(
        &mut self,
        section: Section,
        active: &mut Option<&'a str>,
        line: usize,
        text: &'a str,
    ) -> Result<(), String> {
        let mut fields = text.split_whitespace();
        match section {
            // grompp -pp preserves preamble text from force-field includes.
            Section::Start | Section::Other => Ok(()),
            Section::AtomTypes => {
                let fields: Vec<_> = fields.collect();
                let (name, atom_type) = atom_type(&fields)?;
                self.types.insert(name, atom_type);
                Ok(())
            }
            Section::MoleculeType => {
                let name = fields.next().ok_or("missing molecule type name")?;
                let _: usize = number(fields.next(), "nrexcl")?;
                if active.is_some() || fields.next().is_some() || self.templates.contains_key(name)
                {
                    return Err(format!("unexpected or duplicate molecule type {name}"));
                }
                self.templates.insert(name, Template::default());
                *active = Some(name);
                Ok(())
            }
            Section::Molecules => {
                let name = fields.next().ok_or("missing molecule type name")?;
                let count = number(fields.next(), "molecule count")?;
                if fields.next().is_some() {
                    return Err("expected molecule type and count".into());
                }
                self.composition.push((name, count, line));
                Ok(())
            }
            _ => {
                let template = active
                    .and_then(|name| self.templates.get_mut(name))
                    .ok_or("molecule data requires a preceding [ moleculetype ]")?;
                if matches!(section, Section::Atoms) {
                    template.add_atom(fields)
                } else {
                    template.add_links(section, line, fields)
                }
            }
        }
    }
}

impl<'a> Template<'a> {
    fn add_atom(&mut self, mut fields: std::str::SplitWhitespace<'a>) -> Result<(), String> {
        let index: usize = number(fields.next(), "atom number")?;
        if index != self.atoms.len() + 1 {
            return Err("atom numbers within a molecule type must be consecutive from 1".into());
        }
        let kind = fields.next().ok_or("missing atom type")?;
        let residue_number = fields.next().ok_or("missing residue number")?;
        let _: i32 = number(Some(residue_number), "residue number")?;
        let residue = fields.next().ok_or("missing residue name")?;
        let name = fields.next().ok_or("missing atom name")?;
        let _: usize = number(fields.next(), "charge group number")?;
        let charge = fields
            .next()
            .map(|value| finite(value, "charge"))
            .transpose()?;
        if let Some(mass) = fields.next() {
            finite(mass, "mass")?;
        }
        if let Some(_type_b) = fields.next() {
            finite(
                fields.next().ok_or("missing B-state charge")?,
                "B-state charge",
            )?;
            finite(fields.next().ok_or("missing B-state mass")?, "B-state mass")?;
        }
        if fields.next().is_some() {
            return Err("unexpected [ atoms ] fields".into());
        }
        self.atoms.push(Atom {
            kind,
            residue_number,
            residue,
            name,
            charge,
        });
        Ok(())
    }

    fn add_links(
        &mut self,
        section: Section,
        line: usize,
        mut fields: std::str::SplitWhitespace<'_>,
    ) -> Result<(), String> {
        let a = atom_index(fields.next())?;
        if matches!(section, Section::Settles) {
            let function: u8 = number(fields.next(), "SETTLE function")?;
            if function != 1 {
                return Err(format!("unsupported SETTLE function {function}"));
            }
            let last = a.checked_add(2).ok_or("invalid SETTLE atom endpoint")?;
            let Some([oxygen, hydrogen_a, hydrogen_b]) = self.atoms.get(a..=last) else {
                return Err("SETTLE requires an oxygen followed by its two hydrogens".into());
            };
            if [hydrogen_a, hydrogen_b].iter().any(|hydrogen| {
                hydrogen.residue_number != oxygen.residue_number
                    || hydrogen.residue != oxygen.residue
            }) {
                return Err("SETTLE atoms must belong to the same residue".into());
            }
            self.links
                .extend([([a, a + 1], line, true), ([a, last], line, true)]);
        } else {
            let b = atom_index(fields.next())?;
            let function: u8 = number(fields.next(), "interaction function")?;
            let chemical = match (section, function) {
                (Section::Bonds, 1..=5 | 7 | 8) | (Section::Constraints, 1) => true,
                (Section::Bonds, 6 | 9 | 10) | (Section::Constraints, 2) => false,
                _ => {
                    return Err(format!(
                        "unsupported bond or constraint function {function}"
                    ));
                }
            };
            self.links.push(([a, b], line, chemical));
        }
        Ok(())
    }
}

fn atom_type<'a>(fields: &[&'a str]) -> Result<(&'a str, AtomType), String> {
    if !(6..=8).contains(&fields.len()) {
        return Err("expected a GROMACS [ atomtypes ] row".into());
    }
    let start = fields.len() - 5;
    let atomic_number = match &fields[1..start] {
        [field] if field.bytes().all(|byte| byte.is_ascii_digit()) => Some(*field),
        [_, field] => Some(*field),
        _ => None,
    };
    let element = atomic_number
        .map(|field| {
            let atomic_number: u8 = number(Some(field), "atomic number")?;
            if atomic_number == 0 {
                Ok(Element::UNKNOWN)
            } else {
                Element::from_atomic_number(atomic_number).map_err(|error| error.to_string())
            }
        })
        .transpose()?;
    let charge = finite(fields[start + 1], "atom type charge")?;
    Ok((fields[0], AtomType { element, charge }))
}

fn number<T: std::str::FromStr>(field: Option<&str>, label: &str) -> Result<T, String> {
    field
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid {label}"))
}

fn finite(value: &str, label: &str) -> Result<f64, String> {
    let value: f64 = number(Some(value), label)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("invalid {label}"))
    }
}

fn atom_index(field: Option<&str>) -> Result<usize, String> {
    let id: u32 = number(field, "atom endpoint")?;
    id.checked_sub(1)
        .map(|index| index as usize)
        .ok_or_else(|| "atom endpoints are one-based".into())
}

fn bind(
    topology: TopologySource<'_>,
    snapshot: &gro::Snapshot<'_>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, String> {
    let mut composition = Vec::new();
    let mut count = 0usize;
    for (index, (name, copies, line)) in topology.composition.into_iter().enumerate() {
        if index % 1024 == 0 {
            check_cancelled(cancelled).map_err(|error| error.to_string())?;
        }
        let template = topology
            .templates
            .get(name)
            .ok_or_else(|| format!("topology line {line}: undefined molecule type {name}"))?;
        count = template
            .atoms
            .len()
            .checked_mul(copies)
            .and_then(|atoms| count.checked_add(atoms))
            .ok_or("expanded topology atom count overflow")?;
        composition.push((template, copies));
    }
    if count != snapshot.rows.len() {
        return Err(format!(
            "atom count mismatch: topology has {count}, GRO has {}",
            snapshot.rows.len()
        ));
    }
    let mut builder = TopologyBuilder::new();
    let mut annotations = Vec::with_capacity(count);
    let mut first_unknown = None;
    for (template, copies) in composition {
        let mut seen = HashSet::new();
        let mut bonds = Vec::new();
        for (index, &([a, b], _, chemical)) in template.links.iter().enumerate() {
            if index % 1024 == 0 {
                check_cancelled(cancelled).map_err(|error| error.to_string())?;
            }
            if chemical && seen.insert((a.min(b), a.max(b))) {
                bonds.push([a, b]);
            }
        }
        let mut keys = Vec::with_capacity(template.atoms.len());
        for _ in 0..copies {
            let start = annotations.len();
            let rows = &snapshot.rows[start..start + template.atoms.len()];
            keys.clear();
            add_molecule(
                &mut builder,
                &mut keys,
                &mut annotations,
                rows,
                &template.atoms,
                &topology.types,
                &mut first_unknown,
                cancelled,
            )?;
            for (index, &[a, b]) in bonds.iter().enumerate() {
                if index % 1024 == 0 {
                    check_cancelled(cancelled).map_err(|error| error.to_string())?;
                }
                add_bond(&mut builder, keys[a], keys[b])?;
            }
        }
    }
    let normalized = builder.build().map_err(|err| err.to_string())?;
    let (frame, mut diagnostics) = snapshot.frame(&normalized).map_err(|err| err.to_string())?;
    if let Some(line) = first_unknown {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement, line,
            "some GROMACS atoms have unknown elements, including any virtual sites without an element",
        ));
    }
    let mut structure = ImportedStructure::new(
        normalized,
        vec![frame],
        ImportProvenance::new(ImportFormat::GroTopology, vec![None]),
    );
    structure.record = Some(RecordMetadata {
        name: snapshot.title.to_owned(),
        dimension: Some(CoordinateDimension::Three),
        properties: Vec::new(),
        atoms: annotations,
        bonds: Vec::new(),
    });
    Ok(ImportResult::new(vec![structure], diagnostics))
}

#[expect(
    clippy::too_many_arguments,
    reason = "append one molecule to the shared topology"
)]
fn add_molecule(
    builder: &mut TopologyBuilder,
    keys: &mut Vec<AtomKey>,
    annotations: &mut Vec<AtomAnnotation>,
    rows: &[gro::AtomRow<'_>],
    atoms: &[Atom<'_>],
    types: &HashMap<&str, AtomType>,
    first_unknown: &mut Option<usize>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let chain = builder
        .add_chain(ChainSpec {
            auth_asym_id: None,
            label_asym_id: None,
        })
        .map_err(|err| err.to_string())?;
    let mut previous = None;
    for (index, (row, atom)) in rows.iter().zip(atoms).enumerate() {
        if index % 1024 == 0 {
            check_cancelled(cancelled).map_err(|error| error.to_string())?;
        }
        let line = annotations.len() + 3;
        if !same_gro_name(atom.name, row.atom_name)
            || !same_gro_name(atom.residue, row.residue_name)
        {
            return Err(format!(
                "GRO line {line}: atom order or name mismatch: expected {} {}, found {} {}",
                atom.residue, atom.name, row.residue_name, row.atom_name
            ));
        }
        let identity = (atom.residue_number, atom.residue);
        let residue = if let Some((last, number, key)) = previous
            && last == identity
        {
            if row.residue_number != number {
                return Err(format!(
                    "GRO line {line}: residue boundary differs from the topology"
                ));
            }
            key
        } else {
            let key = builder
                .add_residue(ResidueSpec {
                    chain,
                    name: atom.residue.to_owned(),
                    auth_sequence: Some(ResidueNumber::new(row.residue_number)),
                    label_sequence: Some(ResidueNumber::new(atom.residue_number)),
                    insertion_code: None,
                })
                .map_err(|err| err.to_string())?;
            previous = Some((identity, row.residue_number, key));
            key
        };
        let atom_type = types.get(atom.kind);
        let element = atom_type
            .and_then(|kind| kind.element)
            .unwrap_or_else(|| gro::infer_element(atom.residue, atom.name));
        if element == Element::UNKNOWN {
            first_unknown.get_or_insert(line);
        }
        let mut spec = AtomSpec::new(atom.name, element, residue);
        spec.source_ids.serial = Some(row.serial);
        keys.push(builder.add_atom(spec).map_err(|err| err.to_string())?);
        annotations.push(AtomAnnotation {
            source_type: Some(atom.kind.to_owned()),
            partial_charge: atom.charge.or_else(|| atom_type.map(|kind| kind.charge)),
            ..AtomAnnotation::default()
        });
    }
    Ok(())
}

pub(crate) fn add_bond(
    builder: &mut TopologyBuilder,
    atom_a: AtomKey,
    atom_b: AtomKey,
) -> Result<(), String> {
    builder
        .add_bond(BondSpec {
            atom_a,
            atom_b,
            order: BondOrder::Unknown,
            kind: BondKind::Covalent,
            source: BondSource::ExplicitFile,
        })
        .map_err(|err| err.to_string())
}

fn same_gro_name(full: &str, short: &str) -> bool {
    full == short || (short.len() == 5 && full.starts_with(short))
}
