use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Write,
    ops::Range,
};

use axmol_core::{
    BondKind, BondOrder, BondSource, ChainKey, CoordinateFrame, ResidueKey, UnitCell,
};

use super::{ExportAtom, Result, bond_serials, invalid};
use crate::{CoordinateRecord, ImportedStructure};

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: &Range<usize>,
    atoms: &[ExportAtom<'_>],
    mut first_serials: Vec<Option<usize>>,
) -> Result<()> {
    let multiple = frames.len() > 1;
    if multiple && frames.len() > 9_999 {
        return Err(invalid("PDB MODEL numbers cannot exceed 9999"));
    }
    if let Some(cell) = structure.load_frame(frames.start)?.unit_cell() {
        write_cell(writer, cell)?;
    }
    let mut serial = 0;
    for (model, frame_index) in frames.clone().enumerate() {
        if multiple {
            writeln!(writer, "MODEL     {:>4}", model + 1)?;
        }
        let first = (model == 0).then_some(first_serials.as_mut_slice());
        write_model(
            writer,
            structure,
            frame_index,
            atoms,
            &mut serial,
            first,
            multiple,
        )?;
        if multiple {
            writeln!(writer, "ENDMDL")?;
        }
    }
    write_connections(writer, structure, &first_serials)?;
    writeln!(writer, "END")?;
    Ok(())
}

fn write_model(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frame_index: usize,
    atoms: &[ExportAtom<'_>],
    serial: &mut usize,
    mut first_serials: Option<&mut [Option<usize>]>,
    multiple: bool,
) -> Result<()> {
    let frame = &structure.load_frame(frame_index)?;
    let terminations: HashSet<_> = structure.chain_terminations(frame_index).iter().collect();
    let mut last_in_residue = HashMap::new();
    for (slot, row) in atoms.iter().enumerate() {
        if terminations.contains(&row.atom.residue()) {
            last_in_residue.insert(row.atom.residue(), slot);
        }
    }
    let mut occupied = PdbIdentities::default();
    for (slot, row) in atoms.iter().enumerate() {
        *serial += 1;
        let label = AtomLabel::new(structure, row)?;
        occupied.insert(row, &label, multiple)?;
        let position = row.position(frame, frame_index)?;
        write_atom(writer, row, &label, frame, *serial, position)?;
        if let Some(serials) = &mut first_serials {
            serials[row.index.get()] = Some(*serial);
        }

        if last_in_residue.get(&row.atom.residue()) == Some(&slot) {
            *serial += 1;
            check_serial(*serial)?;
            writeln!(writer, "TER   {serial:>5}      {}", label.residue_columns())?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct PdbIdentities<'a> {
    chains: HashMap<&'a str, ChainKey>,
    residues: HashMap<(&'a str, &'a str, &'a str, &'a str), ResidueKey>,
    atoms: HashSet<(ResidueKey, &'a str, &'a str, &'static str)>,
}

impl<'a> PdbIdentities<'a> {
    fn insert(
        &mut self,
        row: &ExportAtom<'_>,
        label: &AtomLabel<'a>,
        multiple: bool,
    ) -> Result<()> {
        let residue = row.atom.residue();
        if self
            .chains
            .insert(label.chain, label.chain_key)
            .is_some_and(|previous| previous != label.chain_key)
        {
            return Err(invalid(format!(
                "PDB chain {:?} would merge distinct chains",
                label.chain
            )));
        }
        if self
            .residues
            .insert(
                (label.chain, label.sequence, label.insertion, label.residue),
                residue,
            )
            .is_some_and(|previous| previous != residue)
            // Single-model output assigns a fresh unique serial to every atom.
            // Multi-model serials span frames and cannot align repeated labels.
            || multiple && !self
                .atoms
                .insert((residue, label.name, label.alternate, label.record))
        {
            return Err(invalid(format!(
                "{} would duplicate a PDB identity",
                row.atom.key()
            )));
        }
        Ok(())
    }
}

pub(super) struct AtomLabel<'a> {
    pub(super) record: &'static str,
    name: &'a str,
    pub(super) alternate: &'a str,
    residue: &'a str,
    chain_key: ChainKey,
    chain: &'a str,
    sequence: &'a str,
    insertion: &'a str,
}

impl<'a> AtomLabel<'a> {
    pub(super) fn new(structure: &'a ImportedStructure, row: &ExportAtom<'a>) -> Result<Self> {
        let invalid_atom = |message: &str| {
            invalid(format!(
                "{} ({}) {message}",
                row.atom.key(),
                row.atom.name()
            ))
        };
        let record = match structure.coordinate_records.get(row.index.get()) {
            Some(CoordinateRecord::Atom) => "ATOM",
            Some(CoordinateRecord::Hetatm) => "HETATM",
            _ => {
                return Err(invalid_atom(
                    "has no source ATOM or HETATM record for PDB export",
                ));
            }
        };
        let topology = structure.topology();
        let residue = topology
            .residue(row.atom.residue())
            .ok_or_else(|| invalid_atom("has no residue"))?;
        let chain_key = residue.chain();
        let chain = topology
            .chain(chain_key)
            .ok_or_else(|| invalid_atom("has no chain"))?;
        let chain = chain.auth_asym_id().or(chain.label_asym_id()).unwrap_or("");
        let sequence = residue
            .auth_sequence()
            .or(residue.label_sequence())
            .filter(|number| number.numeric().is_some())
            .ok_or_else(|| invalid_atom("has no decimal residue number for PDB export"))?
            .raw();
        let alternate = row.atom.alternate_location().unwrap_or("");
        let insertion = residue.insertion_code().unwrap_or("");
        let name = row.atom.name();
        let residue = residue.name();

        for (field, value, width, required) in [
            ("atom name", name, 4, true),
            ("alternate location", alternate, 1, false),
            ("residue name", residue, 3, true),
            ("chain ID", chain, 1, false),
            ("residue number", sequence, 4, true),
            ("insertion code", insertion, 1, false),
        ] {
            if (required && value.is_empty())
                || value.len() > width
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() || byte == b' ')
                || value.trim() != value
            {
                return Err(invalid_atom(&format!(
                    "has a {field} outside PDB columns: {value:?}"
                )));
            }
        }
        Ok(Self {
            record,
            name,
            alternate,
            residue,
            chain_key,
            chain,
            sequence,
            insertion,
        })
    }

    pub(super) fn residue_columns(&self) -> String {
        format!(
            "{:>3} {:1}{:>4}{:1}",
            self.residue, self.chain, self.sequence, self.insertion
        )
    }
}

fn check_serial(serial: usize) -> Result<()> {
    if serial > 99_999 {
        return Err(invalid("PDB atom and TER serials cannot exceed 99999"));
    }
    Ok(())
}

fn write_atom(
    writer: &mut dyn Write,
    row: &ExportAtom<'_>,
    label: &AtomLabel<'_>,
    frame: &CoordinateFrame,
    serial: usize,
    [x, y, z]: [f64; 3],
) -> Result<()> {
    check_serial(serial)?;
    let element = row
        .atom
        .element()
        .symbol()
        .unwrap_or("")
        .to_ascii_uppercase();
    let short_name = label.name.len() < 4;
    let one_letter = element.len() == 1 && !label.name.as_bytes()[0].is_ascii_digit();
    let atom_name = if short_name && one_letter {
        format!(" {:<3}", label.name)
    } else {
        format!("{:<4}", label.name)
    };
    let atom_key = row.atom.key();
    let x = fixed(x, 8, 3, &format!("{atom_key} x coordinate"))?;
    let y = fixed(y, 8, 3, &format!("{atom_key} y coordinate"))?;
    let z = fixed(z, 8, 3, &format!("{atom_key} z coordinate"))?;
    let occupancy = optional_number(frame.occupancy(row.index), "occupancy")?;
    let b_factor = optional_number(frame.b_factor(row.index), "B-factor")?;
    let charge = match row.atom.formal_charge() {
        None => String::new(),
        Some(value @ -9..=9) => format!(
            "{}{}",
            value.unsigned_abs(),
            if value < 0 { '-' } else { '+' }
        ),
        Some(value) => {
            return Err(invalid(format!(
                "{atom_key} formal charge {value} cannot fit PDB columns"
            )));
        }
    };
    writeln!(
        writer,
        "{:6}{serial:>5} {atom_name}{:1}{}   {x}{y}{z}{occupancy}{b_factor}          {element:>2}{charge:>2}",
        label.record,
        label.alternate,
        label.residue_columns(),
    )?;
    Ok(())
}

fn write_connections(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    serials: &[Option<usize>],
) -> Result<()> {
    let topology = structure.topology();
    let mut neighbors: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for bond in topology.bonds().iter().filter(|bond| {
        bond.source() == BondSource::ExplicitFile
            || (bond.source() == BondSource::GeometryInferred
                && structure.is_hydrogen_attachment(bond))
    }) {
        let Some([first, second]) = bond_serials(topology, bond, serials) else {
            continue;
        };
        if bond.kind() != BondKind::Covalent
            || (bond.order() != BondOrder::Unknown && !structure.is_hydrogen_attachment(bond))
        {
            return Err(invalid(format!(
                "PDB CONECT cannot preserve {:?} {:?} between {} and {}",
                bond.order(),
                bond.kind(),
                bond.atom_a(),
                bond.atom_b()
            )));
        }
        neighbors.entry(first).or_default().push(second);
        neighbors.entry(second).or_default().push(first);
    }
    for (source, mut targets) in neighbors {
        targets.sort_unstable();
        for group in targets.chunks(4) {
            write!(writer, "CONECT{source:>5}")?;
            for target in group {
                write!(writer, "{target:>5}")?;
            }
            writeln!(writer)?;
        }
    }
    Ok(())
}

pub(super) fn write_cell(writer: &mut dyn Write, cell: UnitCell) -> Result<()> {
    let mut record = String::from("CRYST1");
    for value in cell.lengths_angstrom() {
        record.push_str(&fixed(value, 9, 3, "cell length")?);
    }
    for value in cell.angles_degrees() {
        record.push_str(&fixed(value, 7, 2, "cell angle")?);
    }
    let decimal = |start, end| {
        record[start..end]
            .trim()
            .parse::<f64>()
            .map_err(|error| invalid(error.to_string()))
    };
    UnitCell::new(
        [decimal(6, 15)?, decimal(15, 24)?, decimal(24, 33)?],
        [decimal(33, 40)?, decimal(40, 47)?, decimal(47, 54)?],
    )
    .map_err(|error| invalid(format!("cell is invalid at PDB precision: {error}")))?;
    writeln!(writer, "{record}")?;
    Ok(())
}

pub(super) fn fixed(value: f64, width: usize, precision: usize, field: &str) -> Result<String> {
    let formatted = format!("{value:>width$.precision$}");
    if !value.is_finite() || formatted.len() > width {
        return Err(invalid(format!("{field} {value} cannot fit PDB columns")));
    }
    Ok(formatted)
}

pub(super) fn optional_number(value: Option<f32>, field: &str) -> Result<String> {
    value.map_or_else(
        || Ok("      ".into()),
        |value| fixed(f64::from(value), 6, 2, field),
    )
}
