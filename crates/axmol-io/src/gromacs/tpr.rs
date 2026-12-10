//! GROMACS 2025.2 TPX v137, generation 28. The header is XDR, while
//! the body uses tightly packed big-endian fields (tpxio.cpp and
//! inmemoryserializer.cpp at the upstream v2025.2 tag).

use std::collections::HashSet;

use axmol_core::{
    AtomKey, AtomMask, AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties,
    ResidueNumber, ResidueSpec, Topology, TopologyBuilder,
};

use crate::{
    AtomAnnotation, CoordinateDimension, FileImportError, ImportDiagnostic, ImportDiagnosticCode,
    ImportError, ImportFormat, ImportProvenance, ImportResult, ImportedStructure,
    PartialChargeSource, RecordMetadata,
    file::check_cancelled,
    gromacs::topology::add_bond,
    gromacs::{ANGSTROM_PER_NM, unit_cell_nm},
};

const ATOM_LIMIT: usize = 2_000_000;
// Counts from SimulationAtomGroupType and the ordered interaction enum in ifunc.h.
const GROUP_TYPES: usize = 10;
const INTERACTION_TYPES: usize = 95;
const CONNECTING_CONSTRAINT: usize = 62;
const SETTLE: usize = 64;

type ParseResult<T> = Result<T, FileImportError>;

fn invalid(reason: impl Into<String>) -> FileImportError {
    FileImportError::Parse(ImportError::Tpr(reason.into()))
}

struct Reader<'a> {
    rest: &'a [u8],
    precision: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> ParseResult<&'a [u8]> {
        let (value, rest) = self
            .rest
            .split_at_checked(n)
            .ok_or_else(|| invalid("truncated file"))?;
        self.rest = rest;
        Ok(value)
    }

    fn array<const N: usize>(&mut self) -> ParseResult<[u8; N]> {
        let mut value = [0; N];
        value.copy_from_slice(self.take(N)?);
        Ok(value)
    }

    fn int(&mut self) -> ParseResult<i32> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    fn size(&mut self, label: &str) -> ParseResult<usize> {
        usize::try_from(u64::from_be_bytes(self.array()?))
            .map_err(|_| invalid(format!("invalid {label}")))
    }

    fn count(&mut self, limit: usize, label: &str) -> ParseResult<usize> {
        index_at_most(self.int()?, limit, label)
    }

    fn rows(&mut self, width: usize, label: &str) -> ParseResult<usize> {
        self.count(self.rest.len() / width, label)
    }

    fn skip(&mut self, count: usize, width: usize) -> ParseResult<()> {
        let n = count
            .checked_mul(width)
            .ok_or_else(|| invalid("section size overflow"))?;
        self.take(n)?;
        Ok(())
    }

    fn real(&mut self) -> ParseResult<f64> {
        let value = if self.precision == 4 {
            f64::from(f32::from_be_bytes(self.array()?))
        } else {
            f64::from_be_bytes(self.array()?)
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err(invalid("non-finite real"))
        }
    }

    fn vector(&mut self) -> ParseResult<[f64; 3]> {
        Ok([self.real()?, self.real()?, self.real()?])
    }

    fn xdr_string(&mut self) -> ParseResult<&'a str> {
        let capacity = self.count(4096, "XDR string capacity")?;
        let len = self.count(4095, "XDR string length")?;
        if capacity != len + 1 {
            return Err(invalid("inconsistent XDR string length"));
        }
        let value = self.take(len)?;
        self.skip(len.next_multiple_of(4) - len, 1)?;
        std::str::from_utf8(value).map_err(|_| invalid("non-UTF-8 header"))
    }

    fn symbol(&mut self, symbols: &[&'a str]) -> ParseResult<&'a str> {
        let index = self.int()?;
        lookup(symbols, index, "symbol index").copied()
    }

    fn flag(&mut self, width: usize) -> ParseResult<bool> {
        let value = if width == 1 {
            i32::from(self.array::<1>()?[0])
        } else {
            self.int()?
        };
        match value {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("invalid boolean flag")),
        }
    }
}

fn index_at_most(value: i32, limit: usize, label: &str) -> ParseResult<usize> {
    usize::try_from(value)
        .ok()
        .filter(|&index| index <= limit)
        .ok_or_else(|| invalid(format!("invalid {label}: {value} (maximum {limit})")))
}

fn lookup<'a, T>(items: &'a [T], value: i32, label: &str) -> ParseResult<&'a T> {
    usize::try_from(value)
        .ok()
        .and_then(|index| items.get(index))
        .ok_or_else(|| invalid(format!("invalid {label}: {value}")))
}

struct Header {
    natoms: usize,
    temperature_groups: usize,
    has_box: bool,
    extra_coordinate_arrays: usize,
    has_parameters: bool,
}

fn header(bytes: &[u8]) -> ParseResult<(Header, Reader<'_>)> {
    let mut input = Reader {
        rest: bytes,
        precision: 0,
    };
    if !input.xdr_string()?.starts_with("VERSION ") {
        return Err(invalid("missing GROMACS version signature"));
    }
    input.precision = match input.int()? {
        4 => 4,
        8 => 8,
        size => return Err(invalid(format!("unsupported real width {size}"))),
    };
    let version = input.int()?;
    let generation = input.int()?;
    if (version, generation) != (137, 28) {
        return Err(invalid(format!(
            "unsupported TPX version {version}, generation {generation}; expected 137/28 (GROMACS 2025.2)"
        )));
    }
    if input.xdr_string()? != "release" {
        return Err(invalid("unsupported non-release TPX tag"));
    }
    let natoms = input.count(ATOM_LIMIT, "atom count")?;
    if natoms == 0 {
        return Err(invalid("empty topology"));
    }
    let temperature_groups = input.count(ATOM_LIMIT, "temperature group count")?;
    input.skip(1, 4 + input.precision)?;
    let has_parameters = input.flag(4)?;
    let has_topology = input.flag(4)?;
    let has_positions = input.flag(4)?;
    let has_velocities = input.flag(4)?;
    let has_forces = input.flag(4)?;
    let has_box = input.flag(4)?;
    let extra_coordinate_arrays = usize::from(has_velocities) + usize::from(has_forces);
    if !has_topology || !has_positions {
        return Err(invalid("the file must contain both topology and positions"));
    }
    let body_len = input.size("body size")?;
    if body_len.checked_add((4 - body_len % 4) % 4) != Some(input.rest.len()) {
        return Err(invalid("declared body size differs from the file size"));
    }
    input.rest = input.take(body_len)?;
    Ok((
        Header {
            natoms,
            temperature_groups,
            has_box,
            extra_coordinate_arrays,
            has_parameters,
        },
        input,
    ))
}

// Serialized real/integer widths of do_iparams for TPX v137. Types absent
// from this switch cannot appear in the force-field parameter table.
fn parameter_width(kind: i32, real: usize) -> ParseResult<usize> {
    let (reals, ints) = match kind {
        4 | 28..=30 | 65 => (0, 0), // Connect bonds, obsolete GB, virtual site 1
        48 | 66 | 67 => (1, 0),
        6 | 37 | 62..=64 | 68..=70 => (2, 0),
        3 | 14 | 38 | 50 | 51 | 71..=73 => (3, 0),
        0 | 1 | 5 | 10..=13 | 15 | 21 | 24 | 33 | 36 => (4, 0),
        35 => (5, 0),
        2 | 17 | 49 | 60 => (6, 0),
        9 | 16 => (8, 0),
        20 | 22 | 23 | 52 => (12, 0),
        74 => (1, 1),              // Virtual site N
        7 | 8 | 18 | 26 => (2, 1), // Tabulated interactions
        19 | 25 | 58 | 59 => (4, 1),
        53 => (5, 1),
        54 => (4, 2),
        56 => (3, 3),
        27 => (0, 2), // CMAP
        _ => return Err(invalid(format!("unsupported force-field function {kind}"))),
    };
    Ok(reals * real + ints * 4)
}

fn force_field(input: &mut Reader<'_>, cancelled: &impl Fn() -> bool) -> ParseResult<Vec<i32>> {
    input.skip(1, 4)?; // Number of atom types.
    let count = input.rows(4, "force-field parameter count")?;
    let mut kinds = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        kinds.push(input.int()?);
    }
    input.skip(1, 8 + input.precision)?; // Repulsion exponent and Coulomb scale.
    for (i, &kind) in kinds.iter().enumerate() {
        checkpoint(i, cancelled)?;
        input.skip(1, parameter_width(kind, input.precision)?)?;
    }
    Ok(kinds)
}

fn checkpoint(i: usize, cancelled: &impl Fn() -> bool) -> ParseResult<()> {
    if i.is_multiple_of(4096) {
        check_cancelled(cancelled)?;
    }
    Ok(())
}

fn links(
    input: &mut Reader<'_>,
    kinds: &[i32],
    atom_count: usize,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<[usize; 2]>> {
    let mut bonds = Vec::new();
    for kind in 0..INTERACTION_TYPES {
        let n = input.rows(4, "interaction list length")?;
        // Only GROMACS chemical-connection functions and SETTLE produce bonds.
        let arity = match kind {
            0..=4 | 6 | 7 | 48 | 51 | CONNECTING_CONSTRAINT => 2,
            SETTLE => 3,
            _ => {
                input.skip(n, 4)?;
                continue;
            }
        };
        if n % (arity + 1) != 0 || (n != 0 && atom_count == 0) {
            return Err(invalid("inconsistent bonded interaction length"));
        }
        for i in 0..n / (arity + 1) {
            checkpoint(i, cancelled)?;
            let param = lookup(kinds, input.int()?, "interaction parameter index")?;
            if usize::try_from(*param).ok() != Some(kind) {
                return Err(invalid("bond lists and parameter kinds disagree"));
            }
            let a = input.count(atom_count - 1, "bond endpoint")?;
            let b = input.count(atom_count - 1, "bond endpoint")?;
            bonds.push([a, b]);
            if arity == 3 {
                bonds.push([a, input.count(atom_count - 1, "SETTLE endpoint")?]);
            }
        }
    }
    Ok(bonds)
}

struct Atom<'a> {
    name: &'a str,
    kind: &'a str,
    element: Element,
    charge: f64,
    residue: usize,
}

struct Residue<'a> {
    name: &'a str,
    number: ResidueNumber,
    insertion: Option<char>,
}

struct Template<'a> {
    atoms: Vec<Atom<'a>>,
    residues: Vec<Residue<'a>>,
    bonds: Vec<[usize; 2]>,
}

fn template<'a>(
    input: &mut Reader<'a>,
    symbols: &[&'a str],
    kinds: &[i32],
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Template<'a>> {
    input.symbol(symbols)?; // Molecule type name.
    let n = input.rows(4 * input.precision + 28, "template atom count")?;
    let nr = input.rows(9, "template residue count")?;
    if n == 0 || n > ATOM_LIMIT || nr == 0 || nr > n {
        return Err(invalid("invalid molecule template dimensions"));
    }
    let mut atoms = Vec::with_capacity(n);
    for i in 0..n {
        checkpoint(i, cancelled)?;
        input.skip(1, input.precision)?; // A-state mass.
        let charge = input.real()?;
        input.skip(1, 2 * input.precision + 4)?; // B-state reals and two u16 types.
        input.count(4, "particle type")?;
        let residue = input.count(nr - 1, "template residue index")?;
        let element = u8::try_from(input.int()?)
            .ok()
            .and_then(|n| Element::from_atomic_number(n).ok())
            .unwrap_or(Element::UNKNOWN);
        atoms.push(Atom {
            name: "",
            kind: "",
            element,
            charge,
            residue,
        });
    }
    for (i, atom) in atoms.iter_mut().enumerate() {
        checkpoint(i, cancelled)?;
        atom.name = input.symbol(symbols)?;
    }
    for (i, atom) in atoms.iter_mut().enumerate() {
        checkpoint(i, cancelled)?;
        atom.kind = input.symbol(symbols)?;
        if atom.kind.is_empty() {
            return Err(invalid("missing A-state atom type"));
        }
    }
    input.skip(n, 4)?; // B-state type names.
    let mut residues = Vec::with_capacity(nr);
    for i in 0..nr {
        checkpoint(i, cancelled)?;
        let name = input.symbol(symbols)?;
        let number = ResidueNumber::new(input.int()?.to_string());
        let [insertion] = input.array()?;
        let insertion = match insertion {
            0 | b' ' => None,
            b'!'..=b'~' => Some(char::from(insertion)),
            _ => return Err(invalid("invalid residue insertion code")),
        };
        residues.push(Residue {
            name,
            number,
            insertion,
        });
    }
    let bonds = links(input, kinds, n, cancelled)?;
    let groups = input.rows(4, "charge group count")?;
    input.skip(groups + 1, 4)?;
    let lists = input.rows(4, "exclusion list count")?;
    let elements = input.rows(4, "exclusion index count")?;
    input.skip(lists + 1, 4)?;
    input.skip(elements, 4)?;
    Ok(Template {
        atoms,
        residues,
        bonds,
    })
}

fn skip_topology_metadata(input: &mut Reader<'_>) -> ParseResult<()> {
    let grids = input.rows(4, "CMAP grid count")?;
    let spacing = input.rows(4, "CMAP grid spacing")?;
    let values = spacing
        .checked_mul(spacing)
        .and_then(|n| n.checked_mul(grids))
        .ok_or_else(|| invalid("CMAP size overflow"))?;
    input.skip(values, 4 * input.precision)?;
    for _ in 0..=GROUP_TYPES {
        let n = input.rows(4, "group index count")?;
        input.skip(n, 4)?;
    }
    for _ in 0..GROUP_TYPES {
        let n = input.rows(1, "atom group number count")?;
        input.skip(n, 1)?;
    }
    let excluded = input.size("intermolecular exclusion count")?;
    input.skip(excluded, 4)
}

struct System<'a> {
    name: &'a str,
    templates: Vec<Template<'a>>,
    blocks: Vec<(usize, usize)>,
    cross_links: Vec<[usize; 2]>,
}

fn system<'a>(
    input: &mut Reader<'a>,
    natoms: usize,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<System<'a>> {
    let n = input.rows(8, "symbol count")?;
    let mut symbols = Vec::with_capacity(n.min(1024));
    for i in 0..n {
        checkpoint(i, cancelled)?;
        let len = input.size("symbol length")?;
        let symbol =
            std::str::from_utf8(input.take(len)?).map_err(|_| invalid("non-UTF-8 symbol"))?;
        symbols.push(symbol);
    }
    let name = input.symbol(&symbols)?;
    let kinds = force_field(input, cancelled)?;
    let n = input.rows(12, "molecule type count")?;
    let mut templates = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        templates.push(template(input, &symbols, &kinds, cancelled)?);
    }
    let n = input.rows(20, "molecule block count")?;
    let mut blocks = Vec::with_capacity(n.min(1024));
    let mut total = 0usize;
    for i in 0..n {
        checkpoint(i, cancelled)?;
        let kind = input.count(templates.len(), "molecule type index")?;
        let template = templates
            .get(kind)
            .ok_or_else(|| invalid("unknown molecule type index"))?;
        let copies = input.count(natoms, "molecule count")?;
        let count = input.count(natoms, "atoms per molecule")?;
        if count != template.atoms.len() || copies > (natoms - total) / count {
            return Err(invalid(
                "molecule blocks exceed or disagree with the declared topology",
            ));
        }
        total += copies * count;
        for _ in 0..2 {
            let positions = input.rows(3 * input.precision, "position restraint count")?;
            input.skip(positions, 3 * input.precision)?;
        }
        blocks.push((kind, copies));
    }
    if input.count(natoms, "topology atom count")? != natoms || total != natoms {
        return Err(invalid(
            "header, topology and expanded molecule counts differ",
        ));
    }
    let cross_links = if input.flag(1)? {
        links(input, &kinds, natoms, cancelled)?
    } else {
        Vec::new()
    };
    skip_topology_metadata(input)?;
    Ok(System {
        name,
        templates,
        blocks,
        cross_links,
    })
}

struct TopologyAssembly {
    builder: TopologyBuilder,
    keys: Vec<AtomKey>,
    annotations: Vec<AtomAnnotation>,
    missing_elements: bool,
    links: HashSet<[usize; 2]>,
}

impl TopologyAssembly {
    fn molecule(
        &mut self,
        template: &Template<'_>,
        cancelled: &impl Fn() -> bool,
    ) -> ParseResult<()> {
        let offset = self.keys.len();
        let chain = self
            .builder
            .add_chain(ChainSpec {
                auth_asym_id: None,
                label_asym_id: None,
            })
            .map_err(|error| invalid(error.to_string()))?;
        let mut residues = Vec::with_capacity(template.residues.len());
        for (i, residue) in template.residues.iter().enumerate() {
            checkpoint(i, cancelled)?;
            residues.push(
                self.builder
                    .add_residue(ResidueSpec {
                        chain,
                        name: residue.name.to_owned(),
                        auth_sequence: Some(residue.number.clone()),
                        label_sequence: None,
                        insertion_code: residue.insertion.map(|code| code.to_string()),
                    })
                    .map_err(|error| invalid(error.to_string()))?,
            );
        }
        for (i, atom) in template.atoms.iter().enumerate() {
            checkpoint(i, cancelled)?;
            self.missing_elements |= atom.element == Element::UNKNOWN;
            let mut spec = AtomSpec::new(atom.name, atom.element, residues[atom.residue]);
            spec.source_ids.serial = i32::try_from(offset + i + 1).ok();
            self.keys.push(
                self.builder
                    .add_atom(spec)
                    .map_err(|error| invalid(error.to_string()))?,
            );
            self.annotations.push(AtomAnnotation {
                source_type: Some(atom.kind.to_owned()),
                partial_charge: Some(atom.charge),
                partial_charge_source: Some(PartialChargeSource::Tpr),
                ..AtomAnnotation::default()
            });
        }
        for (i, &[a, b]) in template.bonds.iter().enumerate() {
            checkpoint(i, cancelled)?;
            self.bond(a + offset, b + offset)?;
        }
        Ok(())
    }

    fn bond(&mut self, a: usize, b: usize) -> ParseResult<()> {
        if self.links.insert([a.min(b), a.max(b)]) {
            add_bond(&mut self.builder, self.keys[a], self.keys[b]).map_err(invalid)?;
        }
        Ok(())
    }
}

impl System<'_> {
    fn assemble(
        self,
        capacity: usize,
        cancelled: &impl Fn() -> bool,
    ) -> ParseResult<(Topology, RecordMetadata, Vec<ImportDiagnostic>)> {
        let mut output = TopologyAssembly {
            builder: TopologyBuilder::new(),
            keys: Vec::with_capacity(capacity),
            annotations: Vec::with_capacity(capacity),
            missing_elements: false,
            links: HashSet::new(),
        };
        for (kind, copies) in self.blocks {
            for _ in 0..copies {
                output.molecule(&self.templates[kind], cancelled)?;
            }
        }
        for (i, [a, b]) in self.cross_links.into_iter().enumerate() {
            checkpoint(i, cancelled)?;
            output.bond(a, b)?;
        }
        let topology = output
            .builder
            .build()
            .map_err(|error| invalid(error.to_string()))?;
        let record = RecordMetadata {
            name: self.name.to_owned(),
            dimension: Some(CoordinateDimension::Three),
            properties: Vec::new(),
            atoms: output.annotations,
            bonds: Vec::new(),
        };
        let diagnostics = output.missing_elements.then(|| ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement, 1,
            "some TPR atoms lack an atomic number, including any virtual sites without an element",
        )).into_iter().collect();
        Ok((topology, record, diagnostics))
    }
}

pub(crate) fn import(bytes: &[u8], cancelled: &impl Fn() -> bool) -> ParseResult<ImportResult> {
    check_cancelled(cancelled)?;
    let (header, mut input) = header(bytes)?;
    let box_vectors = if header.has_box {
        let vectors = [input.vector()?, input.vector()?, input.vector()?];
        input.skip(18, input.precision)?; // Relative box and box velocity.
        Some(vectors)
    } else {
        None
    };
    input.skip(header.temperature_groups, input.precision)?;
    let system = system(&mut input, header.natoms, cancelled)?;
    let mut positions = Vec::with_capacity(header.natoms);
    for i in 0..header.natoms {
        checkpoint(i, cancelled)?;
        positions.push(input.vector()?.map(|x| x * ANGSTROM_PER_NM));
    }
    input.skip(
        header.extra_coordinate_arrays * header.natoms,
        3 * input.precision,
    )?;
    // A 3D UnitCell would give the wrong distances for a slab or screw box.
    let pbc = if header.has_parameters {
        let pbc = input.count(4, "periodicity type")?;
        input.flag(1)?;
        if input.rest.is_empty() {
            return Err(invalid("missing simulation parameters"));
        }
        Some(pbc)
    } else {
        if !input.rest.is_empty() {
            return Err(invalid("unexpected data after coordinate sections"));
        }
        None
    };
    let cell = match (box_vectors, pbc) {
        (Some(vectors), Some(0)) => unit_cell_nm(vectors).map_err(invalid)?,
        (None, Some(0)) => return Err(invalid("3D-periodic file has no box")),
        _ => None,
    };
    let (topology, record, diagnostics) = system.assemble(header.natoms, cancelled)?;
    let mut frame = CoordinateFrame::new(
        &topology,
        positions,
        AtomMask::all(header.natoms),
        FrameProperties::empty(),
    )
    .map_err(|error| invalid(error.to_string()))?;
    if let Some(cell) = cell {
        frame = frame.with_unit_cell(cell);
    }
    let mut structure = ImportedStructure::new(
        topology,
        vec![frame],
        ImportProvenance::new(ImportFormat::Tpr, vec![None]),
    );
    structure.record = Some(record);
    check_cancelled(cancelled)?;
    Ok(ImportResult::new(vec![structure], diagnostics))
}
