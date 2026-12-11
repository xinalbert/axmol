//! Normalized structures embedded in `AXMol` session schema 1.0.

use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    fmt::Display,
    hash::Hash,
    io,
};

use axmol_core::{
    Atom, AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, Chain, ChainSpec,
    CoordinateFrame, Element, FrameProperties, PositionAngstrom, Residue, ResidueNumber,
    ResidueSpec, SourceAtomIdentifiers, TopologyBuilder, UnitCell,
};
use serde::{Deserialize, Serialize};

use crate::{
    CifLabels, CoordinateRecord, ImportFormat, ImportLocation, ImportProvenance, ImportResult,
    ImportedStructure, PartialChargeSource, PdbqtTorsionTree, RecordMetadata,
    SecondaryStructureKind, SecondaryStructureSegment,
    ligand::mdl::{MdlMetadata, MdlVersion},
    structure_edit::ordered_endpoints,
};

macro_rules! wire_enum {
    ($wire:ident, $runtime:ident, $($variant:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum $wire { $($variant),+ }

        impl From<$runtime> for $wire {
            fn from(value: $runtime) -> Self {
                match value { $($runtime::$variant => Self::$variant),+ }
            }
        }

        impl From<$wire> for $runtime {
            fn from(value: $wire) -> Self {
                match value { $($wire::$variant => Self::$variant),+ }
            }
        }
    };
}

wire_enum!(
    Format,
    ImportFormat,
    Pdb,
    Pdbqt,
    Pqr,
    Mmcif,
    CrystalCif,
    Mol,
    Sdf,
    Mol2,
    Gro,
    Xyz,
    GroTopology,
    AmberTopology,
    CharmmTopology,
    Tpr,
    Cml,
    Maestro
);
wire_enum!(Order, BondOrder, Unknown, Single, Double, Triple, Aromatic);
wire_enum!(Kind, BondKind, Covalent, Coordination);
wire_enum!(
    Source,
    BondSource,
    ExplicitFile,
    ComponentDictionary,
    GeometryInferred
);
wire_enum!(SecondaryKind, SecondaryStructureKind, Helix, Strand);
wire_enum!(RecordKind, CoordinateRecord, Atom, Hetatm, Other);
wire_enum!(Dimension, CoordinateDimension, Two, Three);
wire_enum!(MdlFormat, MdlVersion, V2000, V3000);
wire_enum!(
    ChargeSource,
    PartialChargeSource,
    Pdbqt,
    Pqr,
    AmberTopology,
    CharmmTopology,
    Tpr,
    Maestro
);

use crate::{AtomAnnotation, BondAnnotation, CoordinateDimension};

/// Persistent identifiers in the order of the reconstructed structure.
pub struct StructureIds {
    record: String,
    chains: Vec<String>,
    residues: Vec<String>,
    atoms: Vec<String>,
    frames: Vec<String>,
}

impl StructureIds {
    /// Allocate the initial IDs for an imported record.
    pub fn new(record_index: usize, structure: &ImportedStructure) -> Self {
        let topology = structure.topology();
        let ids = |prefix: &str, len| (1..=len).map(|n| format!("{prefix}-{n}")).collect();
        Self {
            record: format!("record-{}", record_index + 1),
            chains: ids("chain", topology.chains().len()),
            residues: ids("residue", topology.residues().len()),
            atoms: ids("atom", topology.atoms().len()),
            frames: ids(
                "frame",
                if structure
                    .trajectory_source()
                    .is_some_and(crate::TrajectorySource::is_indexed)
                {
                    1
                } else {
                    structure.frame_count()
                },
            ),
        }
    }

    /// File-local record ID.
    pub fn record(&self) -> &str {
        &self.record
    }

    /// File-local IDs in topology atom order.
    pub fn atoms(&self) -> &[String] {
        &self.atoms
    }

    /// File-local IDs in topology residue order.
    pub fn residues(&self) -> &[String] {
        &self.residues
    }

    /// File-local IDs in topology chain order.
    pub fn chains(&self) -> &[String] {
        &self.chains
    }

    /// Explicit file-local IDs in frame order. An indexed record stores its seed ID.
    pub fn frames(&self) -> &[String] {
        &self.frames
    }

    /// File-local ID for a valid frame index. Indexed frames use their ordinal.
    #[must_use]
    pub fn frame_id(&self, index: usize) -> std::borrow::Cow<'_, str> {
        self.frames.get(index).map_or_else(
            || format!("frame-{}", index + 1).into(),
            |id| id.as_str().into(),
        )
    }
}

/// One persistent record and its ordered frames.
#[derive(Serialize, Deserialize)]
pub struct StructureSnapshot {
    id: String,
    format: Format,
    chains: Vec<ChainRow>,
    residues: Vec<ResidueRow>,
    atoms: Vec<AtomRow>,
    bonds: Vec<BondRow>,
    frames: Vec<FrameRow>,
    secondary_structure: Vec<SecondaryRow>,
    ligand: Option<LigandRow>,
    mdl: Option<MdlRow>,
    mol2_molecule_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pdbqt_torsion_trees: Vec<PdbqtTorsionTree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bond_inference_override: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    suppressed_bonds: Vec<[String; 2]>,
}

#[derive(Serialize, Deserialize)]
struct ChainRow {
    id: String,
    auth_asym_id: Option<String>,
    label_asym_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SequenceNumber {
    raw: String,
    numeric: Option<i32>,
}

impl From<&ResidueNumber> for SequenceNumber {
    fn from(number: &ResidueNumber) -> Self {
        Self {
            raw: number.raw().to_owned(),
            numeric: number.numeric(),
        }
    }
}

impl From<SequenceNumber> for ResidueNumber {
    fn from(number: SequenceNumber) -> Self {
        Self::with_numeric(number.raw, number.numeric)
    }
}

#[derive(Serialize, Deserialize)]
struct ResidueRow {
    id: String,
    chain: String,
    name: String,
    auth_sequence: Option<SequenceNumber>,
    label_sequence: Option<SequenceNumber>,
    insertion_code: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct AtomRow {
    id: String,
    residue: String,
    name: String,
    atomic_number: Option<u8>,
    alternate_location: Option<String>,
    formal_charge: Option<i8>,
    serial: Option<i32>,
    file_atom_id: Option<String>,
    coordinate_record: Option<RecordKind>,
    cif_labels: Option<CifRow>,
    ligand: Option<LigandAtomRow>,
}

#[derive(Serialize, Deserialize)]
struct CifRow {
    atom: String,
    residue: String,
}

#[derive(Serialize, Deserialize)]
struct LigandAtomRow {
    partial_charge: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    partial_charge_source: Option<ChargeSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius_angstrom: Option<f64>,
    source_type: Option<String>,
    stereo_code: Option<u8>,
    isotope: Option<u16>,
}

#[derive(Serialize, Deserialize)]
struct BondRow {
    atoms: [String; 2],
    order: Order,
    kind: Kind,
    source: Source,
    ligand: Option<LigandBondRow>,
}

#[derive(Serialize, Deserialize)]
struct LigandBondRow {
    source_type: String,
    stereo_code: Option<u8>,
}

#[derive(Serialize, Deserialize)]
struct FrameRow {
    id: String,
    model_number: Option<i32>,
    positions_angstrom: Vec<Option<PositionAngstrom>>,
    occupancy: Vec<Option<f32>>,
    b_factor: Vec<Option<f32>>,
    unit_cell: Option<CellRow>,
    time_ps: Option<f64>,
    chain_terminations: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct CellRow {
    lengths_angstrom: [f64; 3],
    angles_degrees: [f64; 3],
}

#[derive(Serialize, Deserialize)]
struct SecondaryRow {
    kind: SecondaryKind,
    residues: Vec<String>,
    source_line: usize,
}

#[derive(Serialize, Deserialize)]
struct LigandRow {
    name: String,
    dimension: Option<Dimension>,
    properties: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
struct MdlRow {
    version: MdlFormat,
    chiral: u8,
    first_unsupported_line: Option<usize>,
}

impl StructureSnapshot {
    /// File-local ID of this record.
    pub fn record_id(&self) -> &str {
        &self.id
    }

    /// File-local atom ID at a zero-based topology index.
    pub fn atom_id(&self, index: usize) -> Option<&str> {
        self.atoms.get(index).map(|atom| atom.id.as_str())
    }

    /// File-local residue ID at a zero-based topology index.
    pub fn residue_id(&self, index: usize) -> Option<&str> {
        self.residues.get(index).map(|residue| residue.id.as_str())
    }

    /// File-local chain ID at a zero-based topology index.
    pub fn chain_id(&self, index: usize) -> Option<&str> {
        self.chains.get(index).map(|chain| chain.id.as_str())
    }

    /// Capture one immutable structure using its assigned persistent IDs.
    ///
    /// # Errors
    /// Returns an error when a frame cannot be loaded.
    pub fn capture(structure: &ImportedStructure, ids: &StructureIds) -> io::Result<Self> {
        Self::capture_frames(structure, ids, structure.frame_count())
    }

    /// Capture the topology and its first frame to seed an external attachment.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the seed frame cannot be read.
    pub fn capture_seed(structure: &ImportedStructure, ids: &StructureIds) -> io::Result<Self> {
        Self::capture_frames(structure, ids, 1)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "keep the wire table and source fields visible together"
    )]
    fn capture_frames(
        structure: &ImportedStructure,
        ids: &StructureIds,
        frame_count: usize,
    ) -> io::Result<Self> {
        let topology = structure.topology();
        let chain_ids = by_key(topology.chains().iter().map(Chain::key), &ids.chains);
        let residue_ids = by_key(topology.residues().iter().map(Residue::key), &ids.residues);
        let atom_ids = by_key(topology.atoms().iter().map(Atom::key), &ids.atoms);
        let record = structure.record();
        Ok(Self {
            id: ids.record.clone(),
            format: structure.provenance.format().into(),
            chains: topology
                .chains()
                .iter()
                .map(|chain| ChainRow {
                    id: chain_ids[&chain.key()].to_owned(),
                    auth_asym_id: chain.auth_asym_id().map(str::to_owned),
                    label_asym_id: chain.label_asym_id().map(str::to_owned),
                })
                .collect(),
            residues: topology
                .residues()
                .iter()
                .map(|residue| ResidueRow {
                    id: residue_ids[&residue.key()].to_owned(),
                    chain: chain_ids[&residue.chain()].to_owned(),
                    name: residue.name().to_owned(),
                    auth_sequence: residue.auth_sequence().map(Into::into),
                    label_sequence: residue.label_sequence().map(Into::into),
                    insertion_code: residue.insertion_code().map(str::to_owned),
                })
                .collect(),
            atoms: topology
                .atoms()
                .iter()
                .enumerate()
                .map(|(i, atom)| AtomRow {
                    id: ids.atoms[i].clone(),
                    residue: residue_ids[&atom.residue()].to_owned(),
                    name: atom.name().to_owned(),
                    atomic_number: atom.element().atomic_number(),
                    alternate_location: atom.alternate_location().map(str::to_owned),
                    formal_charge: atom.formal_charge(),
                    serial: atom.source_ids().serial,
                    file_atom_id: atom.source_ids().file_atom_id.clone(),
                    coordinate_record: structure.coordinate_records.get(i).copied().map(Into::into),
                    cif_labels: structure.cif_labels.get(i).map(|labels| CifRow {
                        atom: labels.atom.clone(),
                        residue: labels.residue.clone(),
                    }),
                    ligand: record.and_then(|record| record.atoms.get(i)).map(|atom| {
                        LigandAtomRow {
                            partial_charge: atom.partial_charge,
                            partial_charge_source: atom.partial_charge_source.map(Into::into),
                            radius_angstrom: atom.radius_angstrom,
                            source_type: atom.source_type.clone(),
                            stereo_code: atom.stereo_code,
                            isotope: atom.isotope,
                        }
                    }),
                })
                .collect(),
            bonds: topology
                .bonds()
                .iter()
                .enumerate()
                .map(|(i, bond)| BondRow {
                    atoms: [
                        atom_ids[&bond.atom_a()].to_owned(),
                        atom_ids[&bond.atom_b()].to_owned(),
                    ],
                    order: bond.order().into(),
                    kind: bond.kind().into(),
                    source: bond.source().into(),
                    ligand: record.and_then(|record| record.bonds.get(i)).map(|bond| {
                        LigandBondRow {
                            source_type: bond.source_type.clone(),
                            stereo_code: bond.stereo_code,
                        }
                    }),
                })
                .collect(),
            frames: (0..frame_count)
                .map(|i| {
                    let frame = structure.load_frame(i)?;
                    let indices = topology
                        .atoms()
                        .iter()
                        .filter_map(|atom| topology.atom_index(atom.key()));
                    Ok(FrameRow {
                        id: ids.frame_id(i).into_owned(),
                        model_number: structure.provenance.model_numbers()[i],
                        positions_angstrom: indices
                            .clone()
                            .map(|index| frame.position(index))
                            .collect(),
                        occupancy: indices
                            .clone()
                            .map(|index| frame.occupancy(index))
                            .collect(),
                        b_factor: indices.map(|index| frame.b_factor(index)).collect(),
                        unit_cell: frame.unit_cell().map(|cell| CellRow {
                            lengths_angstrom: cell.lengths_angstrom(),
                            angles_degrees: cell.angles_degrees(),
                        }),
                        time_ps: frame.time_ps(),
                        chain_terminations: structure
                            .chain_terminations(i)
                            .iter()
                            .map(|key| residue_ids[key].to_owned())
                            .collect(),
                    })
                })
                .collect::<io::Result<_>>()?,
            secondary_structure: structure
                .secondary_structure
                .iter()
                .map(|segment| SecondaryRow {
                    kind: segment.kind.into(),
                    residues: segment
                        .residues
                        .iter()
                        .map(|key| residue_ids[key].to_owned())
                        .collect(),
                    source_line: segment.location.line(),
                })
                .collect(),
            ligand: record.map(|record| LigandRow {
                name: record.name.clone(),
                dimension: record.dimension.map(Into::into),
                properties: record.properties.clone(),
            }),
            mdl: structure.mdl.map(|mdl| MdlRow {
                version: mdl.version.into(),
                chiral: mdl.chiral,
                first_unsupported_line: mdl.first_unsupported_line,
            }),
            mol2_molecule_type: structure.mol2_molecule_type.clone(),
            pdbqt_torsion_trees: structure.pdbqt_torsion_trees.clone(),
            bond_inference_override: structure.bond_inference_override,
            suppressed_bonds: structure
                .suppressed_bonds()
                .iter()
                .map(|&[a, b]| [atom_ids[&a].to_owned(), atom_ids[&b].to_owned()])
                .collect(),
        })
    }

    fn ids(&self) -> StructureIds {
        StructureIds {
            record: self.id.clone(),
            chains: self.chains.iter().map(|row| row.id.clone()).collect(),
            residues: self.residues.iter().map(|row| row.id.clone()).collect(),
            atoms: self.atoms.iter().map(|row| row.id.clone()).collect(),
            frames: self.frames.iter().map(|row| row.id.clone()).collect(),
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "reconstruct the dependent topology and frame tables in order"
    )]
    fn restore(self) -> Result<ImportedStructure, String> {
        let format = self.format.into();
        let mut builder = TopologyBuilder::new();
        let mut chains = HashMap::new();
        let mut residues = HashMap::new();
        let mut atoms = HashMap::new();
        for row in self.chains {
            let key = checked(builder.add_chain(ChainSpec {
                auth_asym_id: row.auth_asym_id,
                label_asym_id: row.label_asym_id,
            }))?;
            insert_id(&mut chains, row.id, key, "chain")?;
        }
        for row in self.residues {
            let key = checked(builder.add_residue(ResidueSpec {
                chain: lookup(&chains, &row.chain, "chain")?,
                name: row.name,
                auth_sequence: row.auth_sequence.map(Into::into),
                label_sequence: row.label_sequence.map(Into::into),
                insertion_code: row.insertion_code,
            }))?;
            insert_id(&mut residues, row.id, key, "residue")?;
        }
        let mut atom_annotations = Vec::new();
        let mut coordinate_records = Vec::new();
        let mut cif_labels = Vec::new();
        for row in self.atoms {
            let element = row
                .atomic_number
                .map(Element::from_atomic_number)
                .transpose()
                .map_err(|error| error.to_string())?
                .unwrap_or(Element::UNKNOWN);
            let key = checked(builder.add_atom(AtomSpec {
                residue: lookup(&residues, &row.residue, "residue")?,
                name: row.name,
                element,
                alternate_location: row.alternate_location,
                formal_charge: row.formal_charge,
                source_ids: SourceAtomIdentifiers {
                    serial: row.serial,
                    file_atom_id: row.file_atom_id,
                },
            }))?;
            insert_id(&mut atoms, row.id, key, "atom")?;
            coordinate_records.extend(row.coordinate_record.map(CoordinateRecord::from));
            cif_labels.extend(row.cif_labels.map(|row| CifLabels {
                atom: row.atom,
                residue: row.residue,
            }));
            atom_annotations.extend(row.ligand.map(|row| AtomAnnotation {
                partial_charge: row.partial_charge,
                partial_charge_source: row.partial_charge_source.map(Into::into),
                radius_angstrom: row.radius_angstrom,
                source_type: row.source_type,
                stereo_code: row.stereo_code,
                isotope: row.isotope,
            }));
        }
        if atoms.is_empty() || self.frames.is_empty() {
            return Err("record must contain atoms and frames".into());
        }
        for (field, len) in [
            ("coordinate_record", coordinate_records.len()),
            ("cif_labels", cif_labels.len()),
        ] {
            if len != 0 && len != atoms.len() {
                return Err(format!("incomplete {field} atom column"));
            }
        }
        let mut bond_annotations = Vec::new();
        let bond_count = self.bonds.len();
        for row in self.bonds {
            checked(builder.add_bond(BondSpec {
                atom_a: lookup(&atoms, &row.atoms[0], "atom")?,
                atom_b: lookup(&atoms, &row.atoms[1], "atom")?,
                order: row.order.into(),
                kind: row.kind.into(),
                source: row.source.into(),
            }))?;
            bond_annotations.extend(row.ligand.map(|row| BondAnnotation {
                source_type: row.source_type,
                stereo_code: row.stereo_code,
            }));
        }
        let topology = checked(builder.build())?;
        let suppressed_bonds = restore_suppressed_bonds(self.suppressed_bonds, &atoms, &topology)?;
        validate_ids(self.frames.iter().map(|row| row.id.as_str()), "frame")?;
        let mut frames = Vec::new();
        let mut model_numbers = Vec::new();
        let mut chain_terminations = Vec::new();
        let resolve_residues = |ids: Vec<String>| {
            ids.iter()
                .map(|id| lookup(&residues, id, "residue"))
                .collect::<Result<Vec<_>, _>>()
        };
        for row in self.frames {
            if row.occupancy.len() != atoms.len() || row.b_factor.len() != atoms.len() {
                return Err("frame properties must match the atom table".into());
            }
            let properties = FrameProperties::empty()
                .with_occupancy(row.occupancy)
                .with_b_factor(row.b_factor);
            let mut frame = checked(CoordinateFrame::from_optional_positions(
                &topology,
                row.positions_angstrom,
                properties,
            ))?;
            if let Some(cell) = row.unit_cell {
                frame = frame.with_unit_cell(checked(UnitCell::new(
                    cell.lengths_angstrom,
                    cell.angles_degrees,
                ))?);
            }
            if let Some(time_ps) = row.time_ps {
                frame = checked(frame.with_time_ps(time_ps))?;
            }
            frames.push(frame);
            model_numbers.push(row.model_number);
            chain_terminations.push(resolve_residues(row.chain_terminations)?);
        }
        let mut structure = ImportedStructure::new(
            topology,
            frames,
            ImportProvenance::new(format, model_numbers),
        );
        structure.chain_terminations = chain_terminations;
        structure.coordinate_records = coordinate_records;
        structure.cif_labels = cif_labels;
        structure.bond_inference_override = self.bond_inference_override;
        structure.suppressed_bonds = suppressed_bonds;
        if (structure.has_explicit_bond_table() || format == ImportFormat::CrystalCif)
            && structure.has_bond_inference_edits()
        {
            return Err("bond inference edits require a format with distance bonding".into());
        }
        structure.secondary_structure = self
            .secondary_structure
            .into_iter()
            .map(|row| {
                if row.residues.is_empty() || row.source_line == 0 {
                    return Err("secondary structure needs residues and a source line".into());
                }
                Ok(SecondaryStructureSegment {
                    kind: row.kind.into(),
                    residues: resolve_residues(row.residues)?,
                    location: ImportLocation::new(row.source_line),
                })
            })
            .collect::<Result<_, String>>()?;
        let expected = if self.ligand.is_some() {
            let annotated_bonds = if matches!(
                format,
                ImportFormat::GroTopology
                    | ImportFormat::Tpr
                    | ImportFormat::Pdbqt
                    | ImportFormat::Pqr
                    | ImportFormat::AmberTopology
                    | ImportFormat::CharmmTopology
            ) {
                0
            } else {
                bond_count
            };
            (atoms.len(), annotated_bonds)
        } else {
            (0, 0)
        };
        if (atom_annotations.len(), bond_annotations.len()) != expected {
            return Err("ligand annotations must match the topology tables".into());
        }
        validate_source_fields(
            format,
            structure.topology(),
            &atom_annotations,
            &self.pdbqt_torsion_trees,
        )?;
        structure.record = self.ligand.map(|ligand| RecordMetadata {
            name: ligand.name,
            dimension: ligand.dimension.map(Into::into),
            properties: ligand.properties,
            atoms: atom_annotations,
            bonds: bond_annotations,
        });
        structure.mdl = self.mdl.map(|mdl| MdlMetadata {
            version: mdl.version.into(),
            chiral: mdl.chiral,
            first_unsupported_line: mdl.first_unsupported_line,
        });
        structure.mol2_molecule_type = self.mol2_molecule_type;
        structure.pdbqt_torsion_trees = self.pdbqt_torsion_trees;
        Ok(structure)
    }
}

fn restore_suppressed_bonds(
    rows: Vec<[String; 2]>,
    atoms: &HashMap<String, AtomKey>,
    topology: &axmol_core::Topology,
) -> Result<Vec<[AtomKey; 2]>, String> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut occupied: HashSet<_> = topology
        .bonds()
        .iter()
        .map(|bond| ordered_endpoints([bond.atom_a(), bond.atom_b()]))
        .collect();
    rows.into_iter()
        .map(|[a, b]| {
            let pair = ordered_endpoints([lookup(atoms, &a, "atom")?, lookup(atoms, &b, "atom")?]);
            if pair[0] == pair[1] || !occupied.insert(pair) {
                return Err("suppressed bond repeats an atom or another bond pair".into());
            }
            Ok(pair)
        })
        .collect()
}

fn validate_source_fields(
    format: ImportFormat,
    topology: &axmol_core::Topology,
    atoms: &[AtomAnnotation],
    trees: &[PdbqtTorsionTree],
) -> Result<(), String> {
    let expected_source = match format {
        ImportFormat::Pdbqt => Some(PartialChargeSource::Pdbqt),
        ImportFormat::Pqr => Some(PartialChargeSource::Pqr),
        ImportFormat::Tpr => Some(PartialChargeSource::Tpr),
        ImportFormat::AmberTopology => Some(PartialChargeSource::AmberTopology),
        ImportFormat::CharmmTopology => Some(PartialChargeSource::CharmmTopology),
        _ => None,
    };
    if format == ImportFormat::Maestro
        && (atoms.len() != topology.atoms().len()
            || atoms.iter().any(|atom| {
                atom.partial_charge_source
                    != atom.partial_charge.map(|_| PartialChargeSource::Maestro)
                    || atom
                        .partial_charge
                        .is_some_and(|charge| !charge.is_finite())
            }))
    {
        return Err("invalid Maestro charge fields".into());
    }
    if (expected_source.is_some() && atoms.len() != topology.atoms().len())
        || atoms.iter().any(|atom| {
            (format != ImportFormat::Maestro && atom.partial_charge_source != expected_source)
                || (expected_source.is_some() && !atom.partial_charge.is_some_and(f64::is_finite))
                || match format {
                    ImportFormat::Pqr => !atom
                        .radius_angstrom
                        .is_some_and(|radius| radius.is_finite() && radius >= 0.0),
                    ImportFormat::Pdbqt
                    | ImportFormat::Tpr
                    | ImportFormat::AmberTopology
                    | ImportFormat::CharmmTopology => {
                        atom.radius_angstrom.is_some()
                            || atom.source_type.as_deref().is_none_or(str::is_empty)
                    }
                    _ => atom.radius_angstrom.is_some(),
                }
        })
    {
        return Err("invalid source atom charge, type, or radius fields".into());
    }
    match format {
        ImportFormat::Pdbqt => validate_pdbqt_trees(topology, trees),
        _ if trees.is_empty() => Ok(()),
        _ => Err("torsion trees require a PDBQT record".into()),
    }
}

fn validate_pdbqt_trees(
    topology: &axmol_core::Topology,
    trees: &[PdbqtTorsionTree],
) -> Result<(), String> {
    let mut serials = HashMap::new();
    for atom in topology.atoms() {
        let serial = atom
            .source_ids()
            .serial
            .ok_or("PDBQT atom is missing its serial")?;
        if serials.insert(serial, atom.key()).is_some() {
            return Err("PDBQT atom serials must be unique within a pose".into());
        }
    }
    let ordered_pair = |a, b| if a < b { (a, b) } else { (b, a) };
    let explicit_bonds = topology
        .bonds()
        .iter()
        .filter(|bond| {
            bond.source() == BondSource::ExplicitFile
                && bond.kind() == BondKind::Covalent
                && bond.order() == BondOrder::Unknown
        })
        .map(|bond| ordered_pair(bond.atom_a(), bond.atom_b()))
        .collect::<HashSet<_>>();
    let mut used = HashSet::new();
    for tree in trees {
        if tree.root_atoms.is_empty()
            && (tree.flexible_residue.is_some()
                || !tree.branches.is_empty()
                || tree.torsional_degrees.is_none())
        {
            return Err("PDBQT torsion tree is missing its root atoms".into());
        }
        let mut tree_atoms = HashSet::new();
        let mut register_atoms =
            |group: &[i32], tree_atoms: &mut HashSet<i32>| -> Result<(), String> {
                for &serial in group {
                    if !serials.contains_key(&serial) || !used.insert(serial) {
                        return Err(format!(
                            "invalid or repeated PDBQT torsion atom serial {serial}"
                        ));
                    }
                    tree_atoms.insert(serial);
                }
                Ok(())
            };
        register_atoms(&tree.root_atoms, &mut tree_atoms)?;
        for branch in &tree.branches {
            let [parent, child] = branch.axis;
            if !tree_atoms.contains(&parent) || !branch.atoms.contains(&child) {
                return Err("invalid PDBQT branch axis".into());
            }
            register_atoms(&branch.atoms, &mut tree_atoms)?;
            if !explicit_bonds.contains(&ordered_pair(serials[&parent], serials[&child])) {
                return Err("PDBQT branch axis is missing its explicit bond".into());
            }
        }
    }
    Ok(())
}

/// Reconstruct an import batch and its ordered persistent identities.
///
/// # Errors
///
/// Returns an error for invalid identities, dangling references, or invalid structural fields.
pub fn restore_records(
    rows: Vec<StructureSnapshot>,
) -> Result<(ImportResult, Vec<StructureIds>), String> {
    validate_ids(rows.iter().map(|row| row.id.as_str()), "record")?;
    let mut ids = Vec::with_capacity(rows.len());
    let mut structures = Vec::with_capacity(rows.len());
    for row in rows {
        let record_ids = row.ids();
        structures.push(
            row.restore()
                .map_err(|error| format!("{}: {error}", record_ids.record))?,
        );
        ids.push(record_ids);
    }
    Ok((ImportResult::new(structures, Vec::new()), ids))
}

fn validate_ids<'a>(ids: impl Iterator<Item = &'a str>, kind: &str) -> Result<(), String> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.is_empty() {
            return Err(format!("empty {kind} ID"));
        }
        if !seen.insert(id) {
            return Err(format!("duplicate {kind} ID {id:?}"));
        }
    }
    Ok(())
}

fn by_key<K: Hash + Eq>(keys: impl Iterator<Item = K>, ids: &[String]) -> HashMap<K, &str> {
    keys.zip(ids.iter().map(String::as_str)).collect()
}

fn insert_id<T>(
    map: &mut HashMap<String, T>,
    id: String,
    value: T,
    kind: &str,
) -> Result<(), String> {
    if id.is_empty() {
        return Err(format!("empty {kind} ID"));
    }
    match map.entry(id) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(entry) => Err(format!("duplicate {kind} ID {:?}", entry.key())),
    }
}

fn lookup<T: Copy>(map: &HashMap<String, T>, id: &str, kind: &str) -> Result<T, String> {
    map.get(id)
        .copied()
        .ok_or_else(|| format!("unknown {kind} ID {id:?}"))
}

fn checked<T>(result: Result<T, impl Display>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}
