use std::{
    collections::{BTreeSet, HashSet},
    fmt::Display,
    io::Write,
    ops::Range,
};

use axmol_core::{BondKind, BondOrder, BondSource, UnitCell};

use super::{ExportAtom, Result, bond_serials, invalid};
use crate::{CoordinateRecord, ImportedStructure};

const ATOM_COLUMNS: &str = "loop_
_atom_site.group_PDB
_atom_site.id
_atom_site.type_symbol
_atom_site.label_atom_id
_atom_site.label_alt_id
_atom_site.label_comp_id
_atom_site.label_asym_id
_atom_site.label_seq_id
_atom_site.pdbx_PDB_ins_code
_atom_site.Cartn_x
_atom_site.Cartn_y
_atom_site.Cartn_z
_atom_site.occupancy
_atom_site.B_iso_or_equiv
_atom_site.pdbx_formal_charge
_atom_site.auth_seq_id
_atom_site.auth_comp_id
_atom_site.auth_asym_id
_atom_site.auth_atom_id
_atom_site.pdbx_PDB_model_num";

const CONNECTION_COLUMNS: &str = "loop_
_struct_conn.id
_struct_conn.conn_type_id
_struct_conn.ptnr1_label_asym_id
_struct_conn.ptnr1_label_comp_id
_struct_conn.ptnr1_label_seq_id
_struct_conn.ptnr1_label_atom_id
_struct_conn.pdbx_ptnr1_label_alt_id
_struct_conn.ptnr2_label_asym_id
_struct_conn.ptnr2_label_comp_id
_struct_conn.ptnr2_label_seq_id
_struct_conn.ptnr2_label_atom_id
_struct_conn.pdbx_ptnr2_label_alt_id
_struct_conn.pdbx_value_order";

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: &Range<usize>,
    atoms: &[ExportAtom<'_>],
    serials: &[Option<usize>],
) -> Result<()> {
    let labels = atoms
        .iter()
        .map(|row| AtomLabel::new(structure, row))
        .collect::<Result<Vec<_>>>()?;
    writeln!(writer, "data_axmol")?;
    if let Some(cell) = structure.load_frame(frames.start)?.unit_cell() {
        write_cell(writer, cell)?;
    }
    writeln!(writer, "#\n{ATOM_COLUMNS}")?;
    let mut serial = 0;
    for (model, frame_index) in frames.clone().enumerate() {
        let frame = &structure.load_frame(frame_index)?;
        for (row, label) in atoms.iter().zip(&labels) {
            serial += 1;
            let [x, y, z] = row.position(frame, frame_index)?;
            write!(writer, "{} {serial} ", label.record)?;
            write_values(
                writer,
                [
                    row.atom.element().symbol(),
                    Some(label.atom),
                    label.alternate,
                    Some(label.residue),
                    Some(&label.chain),
                    label.sequence.as_deref(),
                    label.insertion,
                ],
            )?;
            write!(
                writer,
                "{x} {y} {z} {} {} {} ",
                number(frame.occupancy(row.index)),
                number(frame.b_factor(row.index)),
                number(row.atom.formal_charge()),
            )?;
            write_values(
                writer,
                [
                    label.author_sequence,
                    Some(label.author_residue),
                    label.author_chain,
                    Some(label.author_atom),
                ],
            )?;
            writeln!(writer, "{}", model + 1)?;
        }
    }
    write_connections(writer, structure, &labels, serials)?;
    if structure.suppressed_bonds().is_empty() {
        write_component_bonds(writer, structure, &labels, serials)?;
    }
    writeln!(writer, "#")?;
    Ok(())
}

struct AtomLabel<'a> {
    record: &'static str,
    atom: &'a str,
    residue: &'a str,
    chain: String,
    sequence: Option<String>,
    author_atom: &'a str,
    author_residue: &'a str,
    author_chain: Option<&'a str>,
    author_sequence: Option<&'a str>,
    alternate: Option<&'a str>,
    insertion: Option<&'a str>,
}

impl<'a> AtomLabel<'a> {
    fn new(structure: &'a ImportedStructure, row: &ExportAtom<'a>) -> Result<Self> {
        let topology = structure.topology();
        let key = row.atom.key();
        let record = match structure.coordinate_records.get(row.index.get()) {
            Some(CoordinateRecord::Atom) => "ATOM",
            Some(CoordinateRecord::Hetatm) => "HETATM",
            _ => {
                return Err(invalid(format!(
                    "{key} has no source ATOM or HETATM record for mmCIF export"
                )));
            }
        };
        let residue = topology
            .residue(row.atom.residue())
            .ok_or_else(|| invalid(format!("{key} has no residue")))?;
        let chain = topology
            .chain(residue.chain())
            .ok_or_else(|| invalid(format!("{key} has no chain")))?;
        let source_labels = structure.cif_labels.get(row.index.get());
        let sequence = residue
            .label_sequence()
            .map(|sequence| sequence.raw().to_owned())
            .or_else(|| {
                source_labels
                    .is_none()
                    .then(|| residue.key().get().to_string())
            });
        Ok(Self {
            record,
            atom: source_labels.map_or_else(|| row.atom.name(), |source| source.atom.as_str()),
            residue: source_labels.map_or_else(|| residue.name(), |source| source.residue.as_str()),
            chain: chain
                .label_asym_id()
                .map_or_else(|| format!("AX{}", chain.key().get()), str::to_owned),
            sequence,
            author_atom: row.atom.name(),
            author_residue: residue.name(),
            author_chain: chain.auth_asym_id().filter(|value| !value.is_empty()),
            author_sequence: residue
                .auth_sequence()
                .map(axmol_core::ResidueNumber::raw)
                .filter(|value| !value.is_empty()),
            alternate: row.atom.alternate_location(),
            insertion: residue.insertion_code(),
        })
    }

    fn locator(&self) -> [Option<&str>; 5] {
        [
            Some(&self.chain),
            Some(self.residue),
            self.sequence.as_deref(),
            Some(self.atom),
            self.alternate,
        ]
    }
}

fn write_connections(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    labels: &[AtomLabel<'_>],
    serials: &[Option<usize>],
) -> Result<()> {
    let topology = structure.topology();
    let bonds = topology.bonds().iter().filter_map(|bond| {
        // A shared component template could recreate an instance-specific deletion.
        (bond.source() == BondSource::ExplicitFile
            || (bond.source() == BondSource::GeometryInferred
                && structure.is_hydrogen_attachment(bond))
            || (bond.source() == BondSource::ComponentDictionary
                && !structure.suppressed_bonds().is_empty()))
        .then(|| bond_serials(topology, bond, serials))
        .flatten()
        .map(|endpoints| (bond, endpoints))
    });
    let mut bonds = bonds.peekable();
    if bonds.peek().is_none() {
        return Ok(());
    }
    let mut seen = HashSet::new();
    let duplicates: HashSet<_> = labels
        .iter()
        .map(AtomLabel::locator)
        .filter(|locator| !seen.insert(*locator))
        .collect();
    writeln!(writer, "#\n{CONNECTION_COLUMNS}")?;
    for (index, (bond, [first, second])) in bonds.enumerate() {
        let first = labels[first - 1].locator();
        let second = labels[second - 1].locator();
        if duplicates.contains(&first) || duplicates.contains(&second) {
            return Err(invalid(format!(
                "mmCIF connection between {} and {} has an ambiguous label identity",
                bond.atom_a(),
                bond.atom_b()
            )));
        }
        let kind = match bond.kind() {
            BondKind::Covalent => "covale",
            BondKind::Coordination => "metalc",
        };
        let order = match bond.order() {
            BondOrder::Unknown => "?",
            BondOrder::Single => "sing",
            BondOrder::Double => "doub",
            BondOrder::Triple => "trip",
            BondOrder::Aromatic => "arom",
        };
        write!(writer, "conn{} {kind} ", index + 1)?;
        write_values(writer, first)?;
        write_values(writer, second)?;
        writeln!(writer, "{order}")?;
    }
    Ok(())
}

fn write_component_bonds(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    labels: &[AtomLabel<'_>],
    serials: &[Option<usize>],
) -> Result<()> {
    let topology = structure.topology();
    let mut component_bonds = BTreeSet::new();
    for bond in topology
        .bonds()
        .iter()
        .filter(|bond| bond.source() == BondSource::ComponentDictionary)
    {
        let Some([first, second]) = bond_serials(topology, bond, serials) else {
            continue;
        };
        let first_atom = topology
            .atom(bond.atom_a())
            .ok_or_else(|| invalid(format!("{} has no topology atom", bond.atom_a())))?;
        let second_atom = topology
            .atom(bond.atom_b())
            .ok_or_else(|| invalid(format!("{} has no topology atom", bond.atom_b())))?;
        if first_atom.residue() != second_atom.residue() {
            continue;
        }
        let first_label = &labels[first - 1];
        let second_label = &labels[second - 1];
        if first_label.residue != second_label.residue {
            continue;
        }
        let (first_name, second_name) = if first_label.atom <= second_label.atom {
            (first_label.atom, second_label.atom)
        } else {
            (second_label.atom, first_label.atom)
        };
        let (order, aromatic) = match bond.order() {
            BondOrder::Unknown => ("?", "N"),
            BondOrder::Single => ("sing", "N"),
            BondOrder::Double => ("doub", "N"),
            BondOrder::Triple => ("trip", "N"),
            BondOrder::Aromatic => ("arom", "Y"),
        };
        component_bonds.insert((
            first_label.residue.to_owned(),
            first_name.to_owned(),
            second_name.to_owned(),
            order,
            aromatic,
        ));
    }
    if component_bonds.is_empty() {
        return Ok(());
    }
    writeln!(
        writer,
        "#\nloop_\n_chem_comp_bond.comp_id\n_chem_comp_bond.atom_id_1\n_chem_comp_bond.atom_id_2\n_chem_comp_bond.value_order\n_chem_comp_bond.pdbx_aromatic_flag"
    )?;
    for (component, first, second, order, aromatic) in component_bonds {
        write_values(
            writer,
            [
                Some(component.as_str()),
                Some(first.as_str()),
                Some(second.as_str()),
                Some(order),
                Some(aromatic),
            ],
        )?;
        writeln!(writer)?;
    }
    Ok(())
}

fn write_cell(writer: &mut dyn Write, cell: UnitCell) -> Result<()> {
    for (tag, value) in ["length_a", "length_b", "length_c"]
        .into_iter()
        .zip(cell.lengths_angstrom())
        .chain(
            ["angle_alpha", "angle_beta", "angle_gamma"]
                .into_iter()
                .zip(cell.angles_degrees()),
        )
    {
        writeln!(writer, "_cell.{tag} {value}")?;
    }
    Ok(())
}

fn number(value: Option<impl Display>) -> String {
    value.map_or_else(|| "?".into(), |value| value.to_string())
}

fn write_values<'a>(
    writer: &mut dyn Write,
    values: impl IntoIterator<Item = Option<&'a str>>,
) -> Result<()> {
    for value in values {
        let Some(value) = value else {
            write!(writer, "? ")?;
            continue;
        };
        let lower = value.to_ascii_lowercase();
        if value
            .bytes()
            .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\t' | b'\n'))
        {
            return Err(invalid(
                "mmCIF identifier contains an unsupported control character",
            ));
        }
        let bare = !value.is_empty()
            && !value.starts_with(['_', '#', ';', '$', '[', ']', '\'', '"'])
            && !value.contains(char::is_whitespace)
            && !matches!(lower.as_str(), "." | "?" | "loop_" | "global_" | "stop_")
            && !lower.starts_with("data_")
            && !lower.starts_with("save_");
        if bare {
            write!(writer, "{value} ")?;
        } else if !value.contains(['\'', '\n']) {
            write!(writer, "'{value}' ")?;
        } else if !value.contains(['"', '\n']) {
            write!(writer, "\"{value}\" ")?;
        } else if !value.contains("\n;") {
            write!(writer, "\n;{value}\n;\n")?;
        } else {
            return Err(invalid("mmCIF identifier contains a text-field delimiter"));
        }
    }
    Ok(())
}
