//! Source-ordered AMBER and CHARMM topology imports with matching coordinates.

mod amber;
mod psf;

use std::{collections::HashMap, fmt, path::Path};

use axmol_core::{
    AtomMask, AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties, ResidueNumber,
    ResidueSpec, Topology, TopologyBuilder,
};

use crate::{
    AtomAnnotation, CoordinateDimension, ImportDiagnostic, ImportDiagnosticCode, ImportFormat,
    ImportProvenance, ImportResult, ImportedStructure, MdcrdBox, PartialChargeSource,
    RecordMetadata, TrajectoryFormat,
    file::{check_cancelled, read_structure_bytes},
    gromacs::{
        gro,
        topology::{add_bond, extension},
    },
    import_file_cancellable,
};

/// Error reading or pairing an MD topology and its coordinates.
#[derive(Debug)]
pub struct MdTopologyError(String);

impl fmt::Display for MdTopologyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for MdTopologyError {}

fn at(path: &Path, error: impl fmt::Display) -> MdTopologyError {
    MdTopologyError(format!("{}: {error}", path.display()))
}

/// Imports an AMBER PRMTOP/PARM7 with ASCII INPCRD/RST7 or a CHARMM PSF with PDB/DCD.
///
/// # Errors
/// Reports file, topology, or coordinate errors, including incompatible atom counts.
pub fn import_md_topology(
    topology: impl AsRef<Path>,
    coordinates: impl AsRef<Path>,
) -> Result<ImportResult, MdTopologyError> {
    import_md_topology_cancellable(topology, coordinates, &|| false)
}

/// Imports a paired topology and coordinates with cancellation checkpoints.
///
/// # Errors
/// Reports cancellation and the same errors as [`import_md_topology`].
pub fn import_md_topology_cancellable(
    topology: impl AsRef<Path>,
    coordinates: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, MdTopologyError> {
    let topology = topology.as_ref();
    let coordinates = coordinates.as_ref();
    let format = match extension(topology).map(str::to_ascii_lowercase).as_deref() {
        Some("prmtop" | "parm7") => ImportFormat::AmberTopology,
        Some("psf") => ImportFormat::CharmmTopology,
        _ => return Err(at(topology, "expected .prmtop, .parm7, or .psf")),
    };
    let bytes = read_structure_bytes(topology, cancelled).map_err(|error| at(topology, error))?;
    let source = std::str::from_utf8(&bytes)
        .map_err(|error| at(topology, error))?
        .trim_start_matches('\u{feff}');
    let parsed = if format == ImportFormat::AmberTopology {
        amber::parse(source, cancelled)
    } else {
        psf::parse(source, cancelled)
    }
    .map_err(|error| at(topology, error))?;
    let periodic = parsed.periodic;
    let (normalized, record, mut diagnostics) = parsed
        .normalize(format, cancelled)
        .map_err(|error| at(topology, error))?;
    let kind = extension(coordinates).map(str::to_ascii_lowercase);
    let (frames, models) = match (format, kind.as_deref()) {
        (ImportFormat::AmberTopology, Some("inpcrd" | "rst7" | "restrt")) => {
            let bytes = read_structure_bytes(coordinates, cancelled)
                .map_err(|error| at(coordinates, error))?;
            let text = std::str::from_utf8(&bytes).map_err(|error| at(coordinates, error))?;
            let (frame, has_velocities) = amber::snapshot(text, &normalized, periodic, cancelled)
                .map_err(|error| at(coordinates, error))?;
            if has_velocities {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnsupportedFeature,
                    normalized.atom_count().div_ceil(2) + 3,
                    "AMBER restart velocities validated and omitted",
                ));
            }
            (vec![frame], vec![None])
        }
        (ImportFormat::CharmmTopology, Some("pdb" | "ent")) => {
            let pdb = import_file_cancellable(coordinates, cancelled)
                .map_err(|error| at(coordinates, error))?;
            let [source] = pdb.structures() else {
                return Err(at(
                    coordinates,
                    "expected PDB models with one shared topology",
                ));
            };
            let frames = pdb_frames(&normalized, source, cancelled)
                .map_err(|error| at(coordinates, error))?;
            diagnostics.extend_from_slice(pdb.diagnostics());
            (frames, source.provenance().model_numbers().to_vec())
        }
        (ImportFormat::CharmmTopology, Some("dcd"))
            if coordinates
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dcd")) =>
        {
            let mut structure = ImportedStructure::new(
                normalized,
                Vec::new(),
                ImportProvenance::new(format, Vec::new()),
            );
            structure.record = Some(record);
            let mut result = ImportResult::new(vec![structure], diagnostics);
            result
                .bind_topology_trajectory(
                    coordinates,
                    TrajectoryFormat::Dcd,
                    MdcrdBox::Auto,
                    cancelled,
                )
                .map_err(|error| at(coordinates, error))?;
            return Ok(result);
        }
        (ImportFormat::AmberTopology, _) => {
            return Err(at(
                coordinates,
                "expected an ASCII AMBER .inpcrd or .rst7 snapshot",
            ));
        }
        _ => {
            return Err(at(
                coordinates,
                "expected .pdb, .ent, or an uncompressed .dcd",
            ));
        }
    };
    check_cancelled(cancelled).map_err(|error| at(coordinates, error))?;
    let mut structure =
        ImportedStructure::new(normalized, frames, ImportProvenance::new(format, models));
    structure.record = Some(record);
    Ok(ImportResult::new(vec![structure], diagnostics))
}

type ParseResult<T> = Result<T, String>;

struct Atom<'a> {
    name: &'a str,
    kind: &'a str,
    residue: usize,
    serial: i32,
    charge: f64,
    element: Element,
}

struct Residue<'a> {
    name: &'a str,
    segment: Option<&'a str>,
    number: ResidueNumber,
}

struct Source<'a> {
    atoms: Vec<Atom<'a>>,
    residues: Vec<Residue<'a>>,
    bonds: Vec<[usize; 2]>,
    name: &'a str,
    periodic: bool,
}

impl Source<'_> {
    fn normalize(
        self,
        format: ImportFormat,
        cancelled: &impl Fn() -> bool,
    ) -> ParseResult<(Topology, RecordMetadata, Vec<ImportDiagnostic>)> {
        let mut builder = TopologyBuilder::new();
        let mut chains = HashMap::new();
        let mut residues = Vec::with_capacity(self.residues.len());
        for row in self.residues {
            let chain = if let Some(&key) = chains.get(&row.segment) {
                key
            } else {
                let key = builder
                    .add_chain(ChainSpec {
                        auth_asym_id: row.segment.map(str::to_owned),
                        label_asym_id: None,
                    })
                    .map_err(|error| error.to_string())?;
                chains.insert(row.segment, key);
                key
            };
            residues.push(
                builder
                    .add_residue(ResidueSpec {
                        chain,
                        name: row.name.to_owned(),
                        auth_sequence: Some(row.number),
                        label_sequence: None,
                        insertion_code: None,
                    })
                    .map_err(|error| error.to_string())?,
            );
        }
        let mut keys = Vec::with_capacity(self.atoms.len());
        let mut annotations = Vec::with_capacity(self.atoms.len());
        let mut first_unknown = None;
        let charge_source = if format == ImportFormat::AmberTopology {
            PartialChargeSource::AmberTopology
        } else {
            PartialChargeSource::CharmmTopology
        };
        for (index, atom) in self.atoms.into_iter().enumerate() {
            checkpoint(index, cancelled)?;
            if atom.element == Element::UNKNOWN {
                first_unknown.get_or_insert(index + 1);
            }
            let mut spec = AtomSpec::new(atom.name, atom.element, residues[atom.residue]);
            spec.source_ids.serial = Some(atom.serial);
            keys.push(builder.add_atom(spec).map_err(|error| error.to_string())?);
            annotations.push(AtomAnnotation {
                source_type: Some(atom.kind.to_owned()),
                partial_charge_source: Some(charge_source),
                partial_charge: Some(atom.charge),
                ..AtomAnnotation::default()
            });
        }
        for (index, [a, b]) in self.bonds.into_iter().enumerate() {
            checkpoint(index, cancelled)?;
            add_bond(&mut builder, keys[a], keys[b])
                .map_err(|error| format!("bond {}: {error}", index + 1))?;
        }
        let diagnostics = first_unknown
            .map(|row| {
                ImportDiagnostic::warning(
                    ImportDiagnosticCode::MissingElement,
                    1,
                    format!("some topology atoms have unknown elements (first at atom row {row})"),
                )
            })
            .into_iter()
            .collect();
        let topology = builder.build().map_err(|error| error.to_string())?;
        let record = RecordMetadata {
            name: self.name.to_owned(),
            dimension: Some(CoordinateDimension::Three),
            properties: Vec::new(),
            atoms: annotations,
            bonds: Vec::new(),
        };
        Ok((topology, record, diagnostics))
    }
}

fn pdb_frames(
    topology: &Topology,
    pdb: &ImportedStructure,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<CoordinateFrame>> {
    let count = topology.atom_count();
    let pdb_topology = pdb.topology();
    if count != pdb_topology.atom_count() {
        return Err(count_mismatch(count, pdb_topology.atom_count()));
    }
    let mut residues = HashMap::new();
    let mut reverse = HashMap::new();
    for (index, (atom, other)) in topology
        .atoms()
        .iter()
        .zip(pdb_topology.atoms())
        .enumerate()
    {
        checkpoint(index, cancelled)?;
        let res = topology
            .residue(atom.residue())
            .ok_or("missing PSF residue")?;
        let pdb_res = pdb_topology
            .residue(other.residue())
            .ok_or("missing PDB residue")?;
        if atom.name() != other.name()
            || res.name() != pdb_res.name()
            || *residues.entry(res.key()).or_insert(pdb_res.key()) != pdb_res.key()
            || *reverse.entry(pdb_res.key()).or_insert(res.key()) != res.key()
        {
            return Err(format!(
                "atom row {}: PSF/PDB atom order or residue mismatch ({} {} vs {} {})",
                index + 1,
                res.name(),
                atom.name(),
                pdb_res.name(),
                other.name()
            ));
        }
    }
    pdb.frames()
        .iter()
        .map(|source| {
            let mut positions = Vec::with_capacity(count);
            if source.present().count_present() != count {
                return Err("PDB model does not have coordinates for every PSF atom".into());
            }
            for (index, position) in source.present_positions() {
                checkpoint(index.get(), cancelled)?;
                positions.push(position);
            }
            let mut frame = CoordinateFrame::new(
                topology,
                positions,
                AtomMask::all(count),
                FrameProperties::default(),
            )
            .map_err(|error| error.to_string())?;
            if let Some(cell) = source.unit_cell() {
                frame = frame.with_unit_cell(cell);
            }
            Ok(frame)
        })
        .collect()
}

fn count_mismatch(topology: usize, coordinates: usize) -> String {
    format!("atom count mismatch: topology has {topology}, coordinates have {coordinates}")
}

fn checkpoint(index: usize, cancelled: &impl Fn() -> bool) -> ParseResult<()> {
    if index.is_multiple_of(4096) {
        check_cancelled(cancelled).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn finite(field: &str) -> ParseResult<f64> {
    let field = field.trim();
    let value: f64 = if field.contains(['D', 'd']) {
        field.replace(['D', 'd'], "E").parse()
    } else {
        field.parse()
    }
    .map_err(|_| format!("invalid number {field:?}"))?;
    if !value.is_finite() {
        return Err(format!("nonfinite number {field:?}"));
    }
    Ok(value)
}

fn infer_element(residue: &str, name: &str, mass: f64) -> Element {
    const COMMON_ELEMENTS: &[(f64, &str)] = &[
        (1.008, "H"),
        (12.011, "C"),
        (14.007, "N"),
        (15.999, "O"),
        (18.998, "F"),
        (22.990, "Na"),
        (24.305, "Mg"),
        (30.974, "P"),
        (32.060, "S"),
        (35.450, "Cl"),
        (39.098, "K"),
        (40.078, "Ca"),
        (55.845, "Fe"),
        (65.380, "Zn"),
        (79.904, "Br"),
        (126.904, "I"),
    ];
    if mass == 0.0 {
        return Element::UNKNOWN;
    }
    let inferred = gro::infer_element(residue, name);
    if inferred != Element::UNKNOWN {
        return inferred;
    }
    // Allow small isotope and rounding offsets; use the atom name to disambiguate.
    let name = name.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let name = name.to_ascii_uppercase();
    COMMON_ELEMENTS
        .iter()
        .find(|&&(expected, symbol)| {
            (mass - expected).abs() <= 0.55 && name.starts_with(&symbol.to_ascii_uppercase())
        })
        .and_then(|&(_, symbol)| Element::from_symbol(symbol))
        .unwrap_or(Element::UNKNOWN)
}
