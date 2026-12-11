use std::{fmt::Write as _, io::Write, ops::Range};

use axmol_core::{BondKind, BondOrder, BondSource, CoordinateFrame};

use super::{ExportAtom, Result, invalid};
use crate::{CoordinateDimension, ImportedStructure, RecordMetadata, ligand::mdl::MdlVersion};

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: Range<usize>,
    atoms: &[ExportAtom<'_>],
    serials: &[Option<usize>],
    sdf: bool,
) -> Result<()> {
    let metadata = structure
        .mdl
        .ok_or_else(|| invalid("MDL export requires a source SDF or MOL record"))?;
    if let Some(line) = metadata.first_unsupported_line {
        return Err(invalid(format!(
            "unsupported MDL feature at source line {line}; see import diagnostics"
        )));
    }
    let record = structure.record();
    let source = record.filter(|_| {
        matches!(
            structure.provenance().format(),
            crate::ImportFormat::Mol | crate::ImportFormat::Sdf
        )
    });
    let bonds = selected_bonds(structure, source, serials, metadata.version)?;
    let atoms = atoms
        .iter()
        .map(|row| MdlAtom::new(row, record, source.is_some()))
        .collect::<Result<Vec<_>>>()?;
    let dimension = match record.and_then(|record| record.dimension) {
        Some(CoordinateDimension::Two) => "2D",
        Some(CoordinateDimension::Three) => "3D",
        None => "",
    };
    let name = record.map_or("AXMol", |record| record.name.as_str());
    if name.contains(['\r', '\n']) || name.trim() == "$$$$" {
        return Err(invalid("invalid MDL record name"));
    }
    for frame_index in frames {
        writeln!(writer, "{name}\n  AXMol             {dimension}\n")?;
        let frame = &structure.load_frame(frame_index)?;
        match metadata.version {
            MdlVersion::V2000 => {
                write_v2000(writer, &atoms, &bonds, frame, frame_index, metadata.chiral)?;
            }
            MdlVersion::V3000 => {
                write_v3000(
                    writer,
                    &atoms,
                    &bonds,
                    frame,
                    frame_index,
                    (metadata.chiral, source.is_some()),
                )?;
            }
        }
        writeln!(writer, "M  END")?;
        if sdf {
            if let Some(record) = record {
                write_properties(writer, record)?;
            }
            writeln!(writer, "$$$$")?;
        }
    }
    Ok(())
}

struct MdlAtom<'a> {
    row: &'a ExportAtom<'a>,
    symbol: &'a str,
    charge: Option<i8>,
    isotope: Option<u16>,
    stereo: Option<u8>,
}

impl<'a> MdlAtom<'a> {
    fn new(row: &'a ExportAtom<'a>, record: Option<&RecordMetadata>, source: bool) -> Result<Self> {
        let atom = row.atom;
        let annotation = record.and_then(|record| record.atoms.get(row.index.get()));
        let isotope = annotation.and_then(|atom| atom.isotope);
        let stereo = annotation
            .filter(|_| source)
            .and_then(|atom| atom.stereo_code);
        let charge = atom.formal_charge();
        let symbol = atom
            .element()
            .symbol()
            .ok_or_else(|| invalid(format!("unsupported MDL atom symbol {:?}", atom.name())))?;
        if stereo.is_some_and(|code| code > 3) {
            return Err(invalid(format!(
                "invalid MDL atom parity at {}",
                atom.key()
            )));
        }
        if charge.is_some_and(|value| !(-15..=15).contains(&value)) {
            return Err(invalid(format!(
                "MDL formal charge out of range at {}",
                atom.key()
            )));
        }
        if isotope == Some(0) {
            return Err(invalid(format!(
                "invalid MDL isotope mass at {}",
                atom.key()
            )));
        }
        Ok(Self {
            row,
            symbol: match (atom.name(), isotope) {
                ("D", Some(2)) => "D",
                ("T", Some(3)) => "T",
                _ => symbol,
            },
            charge,
            isotope,
            stereo,
        })
    }
}

struct MdlBond {
    endpoints: [usize; 2],
    order: u8,
    stereo: Option<u8>,
}

fn selected_bonds(
    structure: &ImportedStructure,
    record: Option<&RecordMetadata>,
    serials: &[Option<usize>],
    version: MdlVersion,
) -> Result<Vec<MdlBond>> {
    let topology = structure.topology();
    let mut stereo_atoms: Vec<_> = (0..topology.atoms().len())
        .map(|index| {
            record
                .and_then(|record| record.atoms.get(index))
                .and_then(|atom| atom.stereo_code)
                .is_some_and(|code| code != 0)
        })
        .collect();
    let mut cut_links = Vec::new();
    let mut bonds = Vec::new();
    for (index, bond) in topology.bonds().iter().enumerate() {
        let annotation = record.and_then(|record| record.bonds.get(index));
        let [Some(first), Some(second)] =
            [bond.atom_a(), bond.atom_b()].map(|key| topology.atom_index(key))
        else {
            return Err(invalid("missing MDL bond endpoint"));
        };
        let endpoints = [first.get(), second.get()];
        let stereo = annotation.and_then(|annotation| annotation.stereo_code);
        if stereo.is_some_and(|code| code != 0) {
            for index in endpoints {
                stereo_atoms[index] = true;
            }
        }
        let ids = endpoints.map(|index| serials[index]);
        let [Some(first), Some(second)] = ids else {
            cut_links.extend(
                endpoints
                    .into_iter()
                    .filter(|&index| serials[index].is_some()),
            );
            continue;
        };
        if record.is_some() && bond.source() != BondSource::ExplicitFile {
            return Err(invalid(format!(
                "unsupported MDL bond source at atoms {first}-{second}"
            )));
        }
        let order = match (bond.kind(), bond.order()) {
            (BondKind::Covalent, BondOrder::Single) => 1,
            (BondKind::Covalent, BondOrder::Double) => 2,
            (BondKind::Covalent, BondOrder::Triple) => 3,
            (BondKind::Covalent, BondOrder::Aromatic) => 4,
            _ => {
                return Err(invalid(format!(
                    "unsupported MDL bond type at atoms {first}-{second}{}",
                    annotation.map_or(String::new(), |value| format!(" ({})", value.source_type))
                )));
            }
        };
        match (version, order, stereo.unwrap_or_default()) {
            (_, _, 0)
            | (MdlVersion::V2000, 1, 1 | 4 | 6)
            | (MdlVersion::V2000, 2, 3)
            | (MdlVersion::V3000, 1, 1..=3)
            | (MdlVersion::V3000, 2, 2) => {}
            _ => {
                return Err(invalid(format!(
                    "invalid MDL stereo on bond {first}-{second}"
                )));
            }
        }
        bonds.push(MdlBond {
            endpoints: [first, second],
            order,
            stereo,
        });
    }
    if cut_links.into_iter().any(|index| stereo_atoms[index]) {
        return Err(invalid(
            "selection removes a bond at an explicitly marked MDL stereocenter",
        ));
    }
    Ok(bonds)
}

fn write_v2000(
    writer: &mut dyn Write,
    atoms: &[MdlAtom<'_>],
    bonds: &[MdlBond],
    frame: &CoordinateFrame,
    frame_index: usize,
    chiral: u8,
) -> Result<()> {
    if atoms.len() > 999 || bonds.len() > 999 {
        return Err(invalid(
            "V2000 atom and bond counts must each fit three columns",
        ));
    }
    writeln!(
        writer,
        "{:>3}{:>3}  0  0{chiral:>3}  0            999 V2000",
        atoms.len(),
        bonds.len()
    )?;
    for atom in atoms {
        let coordinates = atom
            .row
            .position(frame, frame_index)?
            .map(|value| format!("{value:>10.4}"));
        if coordinates.iter().any(|value| value.len() > 10) {
            return Err(invalid(format!(
                "{} has a coordinate outside V2000 columns",
                atom.row.atom.key()
            )));
        }
        let [x, y, z] = coordinates;
        let stereo = atom.stereo.unwrap_or_default();
        writeln!(
            writer,
            "{x}{y}{z} {:<3} 0  0{stereo:>3}  0  0  0  0  0  0  0  0  0",
            atom.symbol
        )?;
    }
    for bond in bonds {
        let [first, second] = bond.endpoints;
        let stereo = bond.stereo.unwrap_or_default();
        writeln!(
            writer,
            "{first:>3}{second:>3}{:>3}{stereo:>3}  0  0  0",
            bond.order
        )?;
    }
    write_v2000_property(writer, "CHG", atoms, |atom| atom.charge.map(i32::from))?;
    write_v2000_property(writer, "ISO", atoms, |atom| atom.isotope.map(i32::from))
}

fn write_v2000_property(
    writer: &mut dyn Write,
    tag: &str,
    atoms: &[MdlAtom<'_>],
    property: impl Fn(&MdlAtom<'_>) -> Option<i32>,
) -> Result<()> {
    let values: Vec<_> = atoms
        .iter()
        .enumerate()
        .filter_map(|(index, atom)| Some((index + 1, property(atom)?)))
        .collect();
    for chunk in values.chunks(8) {
        write!(writer, "M  {tag}{:>3}", chunk.len())?;
        for (id, value) in chunk {
            if *value > 999 {
                return Err(invalid(format!(
                    "V2000 {tag} value exceeds three columns at atom {id}"
                )));
            }
            write!(writer, " {id:>3} {value:>3}")?;
        }
        writeln!(writer)?;
    }
    Ok(())
}

fn write_v3000(
    writer: &mut dyn Write,
    atoms: &[MdlAtom<'_>],
    bonds: &[MdlBond],
    frame: &CoordinateFrame,
    frame_index: usize,
    (chiral, original_ids): (u8, bool),
) -> Result<()> {
    let ids = atoms
        .iter()
        .enumerate()
        .map(|(index, atom)| {
            if !original_ids {
                return Ok(std::borrow::Cow::Owned((index + 1).to_string()));
            }
            atom.row
                .atom
                .source_ids()
                .file_atom_id
                .as_deref()
                .filter(|id| *id != "0")
                .map(std::borrow::Cow::Borrowed)
                .ok_or_else(|| invalid("V3000 atom requires a positive source ID"))
        })
        .collect::<Result<Vec<_>>>()?;
    writeln!(
        writer,
        "  0  0  0  0  0  0            999 V3000\nM  V30 BEGIN CTAB"
    )?;
    writeln!(
        writer,
        "M  V30 COUNTS {} {} 0 0 {chiral}",
        atoms.len(),
        bonds.len()
    )?;
    writeln!(writer, "M  V30 BEGIN ATOM")?;
    for (atom, id) in atoms.iter().zip(&ids) {
        let [x, y, z] = atom.row.position(frame, frame_index)?.map(|value| {
            let text = value.to_string();
            if text.len() > 24 {
                format!("{value:e}")
            } else {
                text
            }
        });
        let mut line = format!("{id} {} {x} {y} {z} 0", atom.symbol);
        for (tag, value) in [
            ("CHG", atom.charge.map(i32::from)),
            ("MASS", atom.isotope.map(i32::from)),
            ("CFG", atom.stereo.map(i32::from)),
        ] {
            if let Some(value) = value {
                write!(line, " {tag}={value}").expect("writing to String");
            }
        }
        write_v30_line(writer, &line)?;
    }
    writeln!(writer, "M  V30 END ATOM")?;
    if !bonds.is_empty() {
        writeln!(writer, "M  V30 BEGIN BOND")?;
        for (index, bond) in bonds.iter().enumerate() {
            let [first, second] = bond.endpoints.map(|id| ids[id - 1].as_ref());
            write!(
                writer,
                "M  V30 {} {} {first} {second}",
                index + 1,
                bond.order
            )?;
            if let Some(stereo) = bond.stereo {
                write!(writer, " CFG={stereo}")?;
            }
            writeln!(writer)?;
        }
        writeln!(writer, "M  V30 END BOND")?;
    }
    writeln!(writer, "M  V30 END CTAB")?;
    Ok(())
}

fn write_v30_line(writer: &mut dyn Write, mut line: &str) -> Result<()> {
    const PAYLOAD: usize = 80 - "M  V30 ".len();
    while line.len() > PAYLOAD {
        let end = line[..PAYLOAD]
            .rfind(' ')
            .ok_or_else(|| invalid("V3000 field is too long"))?
            + 1;
        writeln!(writer, "M  V30 {}-", &line[..end])?;
        line = &line[end..];
    }
    writeln!(writer, "M  V30 {line}")?;
    Ok(())
}

fn write_properties(writer: &mut dyn Write, record: &RecordMetadata) -> Result<()> {
    for (name, value) in &record.properties {
        if name.is_empty()
            || name.contains(['>', '\r', '\n'])
            || value
                .split('\n')
                .any(|line| line.trim() == "$$$$" || line.contains('\r'))
            || (!value.is_empty() && value.split('\n').any(str::is_empty))
        {
            return Err(invalid(format!("unrepresentable SDF data field {name:?}")));
        }
        writeln!(writer, ">  <{name}>")?;
        if !value.is_empty() {
            writeln!(writer, "{value}")?;
        }
        writeln!(writer)?;
    }
    Ok(())
}
