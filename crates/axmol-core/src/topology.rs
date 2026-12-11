use std::{
    collections::HashSet,
    error::Error,
    fmt,
    num::NonZeroU32,
    sync::{Arc, OnceLock},
};

use crate::{
    AtomIndex, AtomKey, ChainKey, ResidueKey, TopologyId, TopologyRevision,
    identity::allocate_topology_id,
};

/// Chemical element represented by atomic number, with zero reserved for unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Element(u8);

impl Element {
    const SYMBOLS: [&str; 118] = [
        "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S",
        "Cl", "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga",
        "Ge", "As", "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd",
        "Ag", "Cd", "In", "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd", "Pm",
        "Sm", "Eu", "Gd", "Tb", "Dy", "Ho", "Er", "Tm", "Yb", "Lu", "Hf", "Ta", "W", "Re", "Os",
        "Ir", "Pt", "Au", "Hg", "Tl", "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th", "Pa",
        "U", "Np", "Pu", "Am", "Cm", "Bk", "Cf", "Es", "Fm", "Md", "No", "Lr", "Rf", "Db", "Sg",
        "Bh", "Hs", "Mt", "Ds", "Rg", "Cn", "Nh", "Fl", "Mc", "Lv", "Ts", "Og",
    ];

    /// A source did not provide an element, or it could not be normalized safely.
    pub const UNKNOWN: Self = Self(0);

    /// Creates an element from an IUPAC atomic number in the inclusive range 1..=118.
    ///
    /// # Errors
    ///
    /// Returns [`ElementError::InvalidAtomicNumber`] outside that range.
    pub fn from_atomic_number(atomic_number: u8) -> Result<Self, ElementError> {
        if (1..=118).contains(&atomic_number) {
            Ok(Self(atomic_number))
        } else {
            Err(ElementError::InvalidAtomicNumber(atomic_number))
        }
    }

    /// Resolves an IUPAC element symbol without depending on a source format.
    #[must_use]
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        let index = Self::SYMBOLS
            .iter()
            .position(|candidate| candidate.eq_ignore_ascii_case(symbol.trim()))?;
        Self::from_atomic_number(u8::try_from(index + 1).ok()?).ok()
    }

    /// Returns the canonical IUPAC symbol, if the element is known.
    #[must_use]
    pub fn symbol(self) -> Option<&'static str> {
        self.atomic_number()
            .map(|number| Self::SYMBOLS[usize::from(number) - 1])
    }

    /// Returns `None` when this value is [`Element::UNKNOWN`].
    #[must_use]
    pub const fn atomic_number(self) -> Option<u8> {
        match self.0 {
            0 => None,
            number => Some(number),
        }
    }
}

impl Default for Element {
    fn default() -> Self {
        Self::UNKNOWN
    }
}

/// Failure while constructing an [`Element`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementError {
    /// Atomic numbers are defined only for values 1 through 118.
    InvalidAtomicNumber(u8),
}

impl fmt::Display for ElementError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAtomicNumber(number) => {
                write!(formatter, "atomic number {number} is outside 1..=118")
            }
        }
    }
}

impl Error for ElementError {}

/// File-level atom identifiers retained separately from `AXMol`'s stable [`AtomKey`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceAtomIdentifiers {
    /// PDB-style numeric serial, if the source has one.
    pub serial: Option<i32>,
    /// Format-specific atom identifier, which can be non-numeric in mmCIF and other formats.
    pub file_atom_id: Option<String>,
}

/// A residue sequence identifier with its original spelling and optional numeric projection.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResidueNumber {
    raw: String,
    numeric: Option<i32>,
}

impl ResidueNumber {
    /// Stores `raw` and derives a numeric projection only when the complete trimmed value is an i32.
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        let numeric = raw.trim().parse::<i32>().ok();
        Self { raw, numeric }
    }

    /// Stores an importer-provided numeric projection for source formats with separate typed fields.
    #[must_use]
    pub fn with_numeric(raw: impl Into<String>, numeric: Option<i32>) -> Self {
        Self {
            raw: raw.into(),
            numeric,
        }
    }

    /// Returns the source spelling, including non-numeric identifiers.
    #[must_use]
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// Returns a numeric projection suitable for range queries when available.
    #[must_use]
    pub const fn numeric(&self) -> Option<i32> {
        self.numeric
    }
}

/// A chain's author and standardized identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain {
    key: ChainKey,
    auth_asym_id: Option<String>,
    label_asym_id: Option<String>,
}

impl Chain {
    /// Returns `AXMol`'s stable chain identity.
    #[must_use]
    pub const fn key(&self) -> ChainKey {
        self.key
    }

    /// Returns the author-provided chain identifier when present.
    #[must_use]
    pub fn auth_asym_id(&self) -> Option<&str> {
        self.auth_asym_id.as_deref()
    }

    /// Returns the standardized label chain identifier when present.
    #[must_use]
    pub fn label_asym_id(&self) -> Option<&str> {
        self.label_asym_id.as_deref()
    }
}

/// Input for adding a chain to [`TopologyBuilder`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChainSpec {
    /// The author-provided chain identifier, such as mmCIF `auth_asym_id`.
    pub auth_asym_id: Option<String>,
    /// The standardized label identifier, such as mmCIF `label_asym_id`.
    pub label_asym_id: Option<String>,
}

/// A residue with independent author and standardized sequence identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Residue {
    key: ResidueKey,
    chain: ChainKey,
    name: String,
    auth_sequence: Option<ResidueNumber>,
    label_sequence: Option<ResidueNumber>,
    insertion_code: Option<String>,
}

impl Residue {
    /// Returns `AXMol`'s stable residue identity.
    #[must_use]
    pub const fn key(&self) -> ResidueKey {
        self.key
    }

    /// Returns the owning chain.
    #[must_use]
    pub const fn chain(&self) -> ChainKey {
        self.chain
    }

    /// Returns the source residue name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the author residue number, if available.
    #[must_use]
    pub const fn auth_sequence(&self) -> Option<&ResidueNumber> {
        self.auth_sequence.as_ref()
    }

    /// Returns the standardized residue number, if available.
    #[must_use]
    pub const fn label_sequence(&self) -> Option<&ResidueNumber> {
        self.label_sequence.as_ref()
    }

    /// Returns the source insertion code, if available.
    #[must_use]
    pub fn insertion_code(&self) -> Option<&str> {
        self.insertion_code.as_deref()
    }
}

/// Input for adding a residue to [`TopologyBuilder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResidueSpec {
    /// Chain that owns this residue.
    pub chain: ChainKey,
    /// Source residue name.
    pub name: String,
    /// Author residue identifier.
    pub auth_sequence: Option<ResidueNumber>,
    /// Standardized label residue identifier.
    pub label_sequence: Option<ResidueNumber>,
    /// Source insertion code.
    pub insertion_code: Option<String>,
}

/// Atom metadata that does not vary per coordinate frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    key: AtomKey,
    residue: ResidueKey,
    name: String,
    element: Element,
    alternate_location: Option<String>,
    formal_charge: Option<i8>,
    source_ids: SourceAtomIdentifiers,
}

impl Atom {
    /// Returns `AXMol`'s stable atom identity.
    #[must_use]
    pub const fn key(&self) -> AtomKey {
        self.key
    }

    /// Returns the owning residue.
    #[must_use]
    pub const fn residue(&self) -> ResidueKey {
        self.residue
    }

    /// Returns the source atom name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the normalized element, or [`Element::UNKNOWN`] when unavailable.
    #[must_use]
    pub const fn element(&self) -> Element {
        self.element
    }

    /// Returns the alternate location label, if this atom belongs to one.
    #[must_use]
    pub fn alternate_location(&self) -> Option<&str> {
        self.alternate_location.as_deref()
    }

    /// Returns the formal charge when a source supplied one.
    #[must_use]
    pub const fn formal_charge(&self) -> Option<i8> {
        self.formal_charge
    }

    /// Returns file-level identifiers separate from the stable [`AtomKey`].
    #[must_use]
    pub const fn source_ids(&self) -> &SourceAtomIdentifiers {
        &self.source_ids
    }
}

/// Input for adding an atom to [`TopologyBuilder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomSpec {
    /// Owning residue.
    pub residue: ResidueKey,
    /// Source atom name.
    pub name: String,
    /// Element derived from source data.
    pub element: Element,
    /// Alternate-location label, if present.
    pub alternate_location: Option<String>,
    /// Formal charge, if present.
    pub formal_charge: Option<i8>,
    /// Original file-level identifiers.
    pub source_ids: SourceAtomIdentifiers,
}

impl AtomSpec {
    /// Creates a spec with no alternate location, charge, or source identifiers.
    #[must_use]
    pub fn new(name: impl Into<String>, element: Element, residue: ResidueKey) -> Self {
        Self {
            residue,
            name: name.into(),
            element,
            alternate_location: None,
            formal_charge: None,
            source_ids: SourceAtomIdentifiers::default(),
        }
    }
}

/// Chemical order for a bond, preserving unknown source order explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BondOrder {
    /// No reliable order was available.
    Unknown,
    /// A single covalent bond.
    Single,
    /// A double covalent bond.
    Double,
    /// A triple covalent bond.
    Triple,
    /// An aromatic bond.
    Aromatic,
}

/// Chemical interpretation of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BondKind {
    /// A conventional covalent connection.
    Covalent,
    /// A coordination connection, often involving a metal.
    Coordination,
}

/// Provenance for a connection retained by the normalized topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BondSource {
    /// An explicit source record, such as PDB CONECT or mmCIF `struct_conn`.
    ExplicitFile,
    /// A connection supplied by a chemical-component dictionary.
    ComponentDictionary,
    /// A connection inferred from geometry under an importer policy.
    GeometryInferred,
}

/// A normalized connection between two stable atom identities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bond {
    atom_a: AtomKey,
    atom_b: AtomKey,
    order: BondOrder,
    kind: BondKind,
    source: BondSource,
}

impl Bond {
    /// Returns the first endpoint in source order.
    #[must_use]
    pub const fn atom_a(&self) -> AtomKey {
        self.atom_a
    }

    /// Returns the second endpoint in source order.
    #[must_use]
    pub const fn atom_b(&self) -> AtomKey {
        self.atom_b
    }

    /// Returns the normalized bond order.
    #[must_use]
    pub const fn order(&self) -> BondOrder {
        self.order
    }

    /// Returns the connection's chemical kind.
    #[must_use]
    pub const fn kind(&self) -> BondKind {
        self.kind
    }

    /// Returns the source of this connection.
    #[must_use]
    pub const fn source(&self) -> BondSource {
        self.source
    }
}

/// Input for adding a bond to [`TopologyBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BondSpec {
    /// First endpoint.
    pub atom_a: AtomKey,
    /// Second endpoint.
    pub atom_b: AtomKey,
    /// Bond order.
    pub order: BondOrder,
    /// Chemical interpretation.
    pub kind: BondKind,
    /// Connection provenance.
    pub source: BondSource,
}

/// Immutable normalized molecular topology.
#[derive(Debug, Clone)]
pub struct Topology {
    identity: TopologyId,
    revision: TopologyRevision,
    chains: Vec<Chain>,
    residues: Vec<Residue>,
    atoms: Vec<Atom>,
    bonds: Vec<Bond>,
    hierarchy: OnceLock<Arc<Hierarchy>>,
}

#[derive(Debug)]
struct Hierarchy {
    chain_residues: Vec<Vec<usize>>,
    residue_atoms: Vec<Vec<usize>>,
}

impl Topology {
    /// Returns this immutable topology's process-local identity.
    #[must_use]
    pub const fn identity(&self) -> TopologyId {
        self.identity
    }

    /// Returns the revision needed to match frames and derived caches to this topology.
    #[must_use]
    pub const fn revision(&self) -> TopologyRevision {
        self.revision
    }

    /// Returns all chains in stable insertion order.
    #[must_use]
    pub fn chains(&self) -> &[Chain] {
        &self.chains
    }

    /// Returns all residues in stable insertion order.
    #[must_use]
    pub fn residues(&self) -> &[Residue] {
        &self.residues
    }

    /// Returns all atoms in compact frame-storage order.
    #[must_use]
    pub fn atoms(&self) -> &[Atom] {
        &self.atoms
    }

    /// Iterates the chain's residues in topology order, or returns `None` for an unknown key.
    pub fn residues_in_chain(
        &self,
        chain: ChainKey,
    ) -> Option<impl ExactSizeIterator<Item = &Residue>> {
        let slot = chain.local_index(Some(self.identity))?;
        self.chains.get(slot)?;
        Some(
            self.hierarchy().chain_residues[slot]
                .iter()
                .map(|&slot| &self.residues[slot]),
        )
    }

    /// Finds all residues in a chain with the exact author number and insertion code.
    ///
    /// `None` for the insertion code matches residues without an insertion code.
    /// The iterator keeps distinct residues with the same source identifiers.
    pub fn residues_by_author_id<'a>(
        &'a self,
        chain: ChainKey,
        number: &'a str,
        insertion_code: Option<&'a str>,
    ) -> Option<impl Iterator<Item = &'a Residue>> {
        Some(self.residues_in_chain(chain)?.filter(move |residue| {
            residue
                .auth_sequence()
                .is_some_and(|seq| seq.raw() == number)
                && residue.insertion_code() == insertion_code
        }))
    }

    /// Iterates the residue's atoms in topology order, or returns `None` for an unknown key.
    pub fn atoms_in_residue(
        &self,
        residue: ResidueKey,
    ) -> Option<impl ExactSizeIterator<Item = &Atom>> {
        let slot = residue.local_index(Some(self.identity))?;
        self.residues.get(slot)?;
        Some(
            self.hierarchy().residue_atoms[slot]
                .iter()
                .map(|&slot| &self.atoms[slot]),
        )
    }

    /// Iterates shared atoms and atoms with the given alternate-location label.
    ///
    /// Passing `None` returns only shared atoms. Labels are matched exactly.
    pub fn atoms_in_conformer<'a>(
        &'a self,
        residue: ResidueKey,
        altloc: Option<&'a str>,
    ) -> Option<impl Iterator<Item = &'a Atom>> {
        Some(self.atoms_in_residue(residue)?.filter(move |atom| {
            atom.alternate_location()
                .is_none_or(|label| Some(label) == altloc)
        }))
    }

    fn hierarchy(&self) -> &Hierarchy {
        self.hierarchy.get_or_init(|| {
            let mut chain_residues = vec![Vec::new(); self.chains.len()];
            for (slot, residue) in self.residues.iter().enumerate() {
                chain_residues[residue.chain.get() as usize - 1].push(slot);
            }
            let mut residue_atoms = vec![Vec::new(); self.residues.len()];
            for (slot, atom) in self.atoms.iter().enumerate() {
                residue_atoms[atom.residue.get() as usize - 1].push(slot);
            }
            Arc::new(Hierarchy {
                chain_residues,
                residue_atoms,
            })
        })
    }

    /// Returns all bonds in stable insertion order.
    #[must_use]
    pub fn bonds(&self) -> &[Bond] {
        &self.bonds
    }

    /// Finds a stored bond between two stable atom keys in either endpoint order.
    ///
    /// Returns `None` for an unconnected pair or keys from another topology.
    /// This scans the stored bonds and accepts every recorded kind and order.
    #[must_use]
    pub fn bond_between(&self, first: AtomKey, second: AtomKey) -> Option<&Bond> {
        self.bonds.iter().find(|bond| {
            (bond.atom_a == first && bond.atom_b == second)
                || (bond.atom_a == second && bond.atom_b == first)
        })
    }

    /// Returns the number of atoms expected by every compatible coordinate frame.
    #[must_use]
    pub const fn atom_count(&self) -> usize {
        self.atoms.len()
    }

    /// Looks up a chain by its stable key.
    #[must_use]
    pub fn chain(&self, key: ChainKey) -> Option<&Chain> {
        self.chains.get(key.local_index(Some(self.identity))?)
    }

    /// Looks up a residue by its stable key.
    #[must_use]
    pub fn residue(&self, key: ResidueKey) -> Option<&Residue> {
        self.residues.get(key.local_index(Some(self.identity))?)
    }

    /// Looks up an atom by its stable key.
    #[must_use]
    pub fn atom(&self, key: AtomKey) -> Option<&Atom> {
        self.atoms.get(key.local_index(Some(self.identity))?)
    }

    /// Converts a stable key to its compact coordinate-frame index.
    #[must_use]
    pub fn atom_index(&self, key: AtomKey) -> Option<AtomIndex> {
        let index = key.local_index(Some(self.identity))?;
        (index < self.atoms.len()).then(|| AtomIndex::from_usize(index))
    }

    /// Looks up an atom by its compact coordinate-frame index.
    #[must_use]
    pub fn atom_by_index(&self, index: AtomIndex) -> Option<&Atom> {
        self.atoms.get(index.get())
    }
}

/// Builder for an immutable [`Topology`].
#[derive(Debug, Default)]
pub struct TopologyBuilder {
    identity: Option<TopologyId>,
    chains: Vec<Chain>,
    residues: Vec<Residue>,
    atoms: Vec<Atom>,
    bonds: Vec<Bond>,
    bond_pairs: HashSet<(AtomKey, AtomKey)>,
}

impl TopologyBuilder {
    /// Creates an empty topology builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a chain and returns its stable identity.
    ///
    /// # Errors
    ///
    /// Returns an exhaustion error if no topology identity or chain ordinal is available.
    pub fn add_chain(&mut self, spec: ChainSpec) -> Result<ChainKey, TopologyBuildError> {
        let key = ChainKey::new(self.identity()?, next_key(self.chains.len(), "chain")?);
        self.chains.push(Chain {
            key,
            auth_asym_id: spec.auth_asym_id,
            label_asym_id: spec.label_asym_id,
        });
        Ok(key)
    }

    /// Adds a residue to an existing chain and returns its stable identity.
    ///
    /// # Errors
    ///
    /// Returns [`TopologyBuildError::UnknownChain`] when `spec.chain` is not owned by this builder,
    /// or [`TopologyBuildError::IdentifierExhausted`] when the residue key space is full.
    pub fn add_residue(&mut self, spec: ResidueSpec) -> Result<ResidueKey, TopologyBuildError> {
        if spec.chain.local_index(self.identity).is_none() {
            return Err(TopologyBuildError::UnknownChain { chain: spec.chain });
        }

        let key = ResidueKey::new(self.identity()?, next_key(self.residues.len(), "residue")?);
        self.residues.push(Residue {
            key,
            chain: spec.chain,
            name: spec.name,
            auth_sequence: spec.auth_sequence,
            label_sequence: spec.label_sequence,
            insertion_code: spec.insertion_code,
        });
        Ok(key)
    }

    /// Adds an atom to an existing residue and returns its stable identity.
    ///
    /// # Errors
    ///
    /// Returns [`TopologyBuildError::UnknownResidue`] when `spec.residue` is not owned by this
    /// builder, or [`TopologyBuildError::IdentifierExhausted`] when the atom key space is full.
    pub fn add_atom(&mut self, spec: AtomSpec) -> Result<AtomKey, TopologyBuildError> {
        if spec.residue.local_index(self.identity).is_none() {
            return Err(TopologyBuildError::UnknownResidue {
                residue: spec.residue,
            });
        }

        let key = AtomKey::new(self.identity()?, next_key(self.atoms.len(), "atom")?);
        self.atoms.push(Atom {
            key,
            residue: spec.residue,
            name: spec.name,
            element: spec.element,
            alternate_location: spec.alternate_location,
            formal_charge: spec.formal_charge,
            source_ids: spec.source_ids,
        });
        Ok(key)
    }

    /// Adds a unique connection between two existing atoms.
    ///
    /// # Errors
    ///
    /// Returns a referential-integrity error for unknown endpoints, a self-bond, or a bond that
    /// already exists regardless of endpoint order.
    pub fn add_bond(&mut self, spec: BondSpec) -> Result<(), TopologyBuildError> {
        if spec.atom_a.local_index(self.identity).is_none() {
            return Err(TopologyBuildError::UnknownAtom { atom: spec.atom_a });
        }
        if spec.atom_b.local_index(self.identity).is_none() {
            return Err(TopologyBuildError::UnknownAtom { atom: spec.atom_b });
        }
        if spec.atom_a == spec.atom_b {
            return Err(TopologyBuildError::SelfBond { atom: spec.atom_a });
        }

        let pair = normalized_bond_pair(spec.atom_a, spec.atom_b);
        if !self.bond_pairs.insert(pair) {
            return Err(TopologyBuildError::DuplicateBond {
                atom_a: pair.0,
                atom_b: pair.1,
            });
        }

        self.bonds.push(Bond {
            atom_a: spec.atom_a,
            atom_b: spec.atom_b,
            order: spec.order,
            kind: spec.kind,
            source: spec.source,
        });
        Ok(())
    }

    /// Finalizes an immutable topology at the initial revision.
    ///
    /// # Errors
    ///
    /// Returns [`TopologyBuildError::TopologyIdentityExhausted`] if the
    /// process-local topology identity space is exhausted.
    pub fn build(mut self) -> Result<Topology, TopologyBuildError> {
        let identity = self.identity()?;
        Ok(Topology {
            identity,
            revision: TopologyRevision::INITIAL,
            chains: self.chains,
            residues: self.residues,
            atoms: self.atoms,
            bonds: self.bonds,
            hierarchy: OnceLock::new(),
        })
    }

    fn identity(&mut self) -> Result<TopologyId, TopologyBuildError> {
        if let Some(identity) = self.identity {
            return Ok(identity);
        }
        let identity =
            allocate_topology_id().ok_or(TopologyBuildError::TopologyIdentityExhausted)?;
        self.identity = Some(identity);
        Ok(identity)
    }
}

fn next_key(existing_count: usize, entity: &'static str) -> Result<NonZeroU32, TopologyBuildError> {
    existing_count
        .checked_add(1)
        .and_then(|next| u32::try_from(next).ok())
        .and_then(NonZeroU32::new)
        .ok_or(TopologyBuildError::IdentifierExhausted { entity })
}

fn normalized_bond_pair(atom_a: AtomKey, atom_b: AtomKey) -> (AtomKey, AtomKey) {
    if atom_a <= atom_b {
        (atom_a, atom_b)
    } else {
        (atom_b, atom_a)
    }
}

/// Failure while maintaining topology referential integrity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyBuildError {
    /// The process cannot allocate a new topology identity.
    TopologyIdentityExhausted,
    /// The project cannot allocate another 32-bit stable key of this entity type.
    IdentifierExhausted {
        /// Entity that exhausted its key space.
        entity: &'static str,
    },
    /// A residue refers to a chain outside this builder.
    UnknownChain {
        /// Referenced chain key.
        chain: ChainKey,
    },
    /// An atom refers to a residue outside this builder.
    UnknownResidue {
        /// Referenced residue key.
        residue: ResidueKey,
    },
    /// A bond refers to an atom outside this builder.
    UnknownAtom {
        /// Referenced atom key.
        atom: AtomKey,
    },
    /// A bond cannot connect an atom to itself.
    SelfBond {
        /// Invalid endpoint.
        atom: AtomKey,
    },
    /// A connection already exists irrespective of endpoint order.
    DuplicateBond {
        /// First normalized endpoint.
        atom_a: AtomKey,
        /// Second normalized endpoint.
        atom_b: AtomKey,
    },
}

impl fmt::Display for TopologyBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TopologyIdentityExhausted => {
                formatter.write_str("process-local topology identity space is exhausted")
            }
            Self::IdentifierExhausted { entity } => {
                write!(formatter, "{entity} key space is exhausted")
            }
            Self::UnknownChain { chain } => write!(formatter, "unknown {chain}"),
            Self::UnknownResidue { residue } => write!(formatter, "unknown {residue}"),
            Self::UnknownAtom { atom } => write!(formatter, "unknown {atom}"),
            Self::SelfBond { atom } => write!(formatter, "cannot create a self-bond for {atom}"),
            Self::DuplicateBond { atom_a, atom_b } => {
                write!(formatter, "duplicate bond between {atom_a} and {atom_b}")
            }
        }
    }
}

impl Error for TopologyBuildError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder_with_two_atoms() -> (TopologyBuilder, AtomKey, AtomKey) {
        let mut builder = TopologyBuilder::new();
        let chain = builder
            .add_chain(ChainSpec {
                auth_asym_id: Some("A".to_owned()),
                label_asym_id: Some("AA".to_owned()),
            })
            .expect("chain should be created");
        let residue = builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".to_owned(),
                auth_sequence: Some(ResidueNumber::new("42")),
                label_sequence: Some(ResidueNumber::with_numeric("105", Some(105))),
                insertion_code: Some("A".to_owned()),
            })
            .expect("residue should be created");
        let mut first_spec = AtomSpec::new(
            "N",
            Element::from_atomic_number(7).expect("nitrogen is valid"),
            residue,
        );
        first_spec.alternate_location = Some("B".to_owned());
        first_spec.formal_charge = Some(1);
        first_spec.source_ids = SourceAtomIdentifiers {
            serial: Some(17),
            file_atom_id: Some("atom-17".to_owned()),
        };
        let first = builder
            .add_atom(first_spec)
            .expect("atom should be created");
        let second = builder
            .add_atom(AtomSpec::new(
                "CA",
                Element::from_atomic_number(6).expect("carbon is valid"),
                residue,
            ))
            .expect("atom should be created");
        (builder, first, second)
    }

    #[test]
    fn topology_separates_stable_keys_from_compact_indices() {
        let (builder, first, second) = builder_with_two_atoms();
        let topology = builder.build().expect("topology should be built");

        assert_eq!(first.get(), 1);
        assert_eq!(second.get(), 2);
        assert_eq!(
            topology.atom_index(first).expect("first atom index").get(),
            0
        );
        assert_eq!(
            topology
                .atom_index(second)
                .expect("second atom index")
                .get(),
            1
        );
        assert_eq!(topology.atom(second).expect("second atom").name(), "CA");
        assert_eq!(topology.revision(), TopologyRevision::INITIAL);

        let residue = topology.residues().first().expect("one residue");
        assert_eq!(residue.auth_sequence().expect("auth id").raw(), "42");
        assert_eq!(
            residue.auth_sequence().expect("auth id").numeric(),
            Some(42)
        );
        assert_eq!(
            residue.label_sequence().expect("label id").numeric(),
            Some(105)
        );
        assert_eq!(residue.insertion_code(), Some("A"));
        assert_eq!(
            topology
                .chains()
                .first()
                .expect("one chain")
                .label_asym_id(),
            Some("AA")
        );
        assert_eq!(ResidueNumber::new("42A").numeric(), None);

        let first_atom = topology.atom(first).expect("first atom");
        assert_eq!(first_atom.alternate_location(), Some("B"));
        assert_eq!(first_atom.formal_charge(), Some(1));
        assert_eq!(first_atom.source_ids().serial, Some(17));
        assert_eq!(
            first_atom.source_ids().file_atom_id.as_deref(),
            Some("atom-17")
        );
    }

    #[test]
    fn topology_rejects_references_outside_the_builder() {
        let (foreign, foreign_atom, _) = builder_with_two_atoms();
        let foreign = foreign.build().unwrap();
        let foreign_chain = foreign.chains()[0].key();
        let foreign_residue = foreign.residues()[0].key();
        let (mut builder, first, _) = builder_with_two_atoms();
        assert_eq!(first.get(), foreign_atom.get());
        assert_eq!(
            builder.add_residue(ResidueSpec {
                chain: foreign_chain,
                name: "GLY".to_owned(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            }),
            Err(TopologyBuildError::UnknownChain {
                chain: foreign_chain
            })
        );

        assert_eq!(
            builder.add_atom(AtomSpec::new("O", Element::UNKNOWN, foreign_residue)),
            Err(TopologyBuildError::UnknownResidue {
                residue: foreign_residue,
            })
        );

        assert_eq!(
            builder.add_bond(BondSpec {
                atom_a: first,
                atom_b: foreign_atom,
                order: BondOrder::Single,
                kind: BondKind::Covalent,
                source: BondSource::ExplicitFile,
            }),
            Err(TopologyBuildError::UnknownAtom { atom: foreign_atom })
        );
        assert_eq!(
            builder.add_bond(BondSpec {
                atom_a: first,
                atom_b: first,
                order: BondOrder::Single,
                kind: BondKind::Covalent,
                source: BondSource::ExplicitFile,
            }),
            Err(TopologyBuildError::SelfBond { atom: first })
        );
        let topology = builder.build().unwrap();
        assert_eq!(topology.chains()[0].key().get(), foreign_chain.get());
        assert_eq!(topology.residues()[0].key().get(), foreign_residue.get());
        assert!(topology.chain(foreign_chain).is_none());
        assert!(topology.residue(foreign_residue).is_none());
        assert!(topology.atom_index(foreign_atom).is_none());
        assert_ne!(first, foreign_atom);
        assert!(topology.clone().atom(first).is_some());
    }

    #[test]
    fn topology_rejects_duplicate_bonds_regardless_of_endpoint_order() {
        let (mut builder, first, second) = builder_with_two_atoms();
        let bond = BondSpec {
            atom_a: first,
            atom_b: second,
            order: BondOrder::Single,
            kind: BondKind::Covalent,
            source: BondSource::ExplicitFile,
        };
        builder
            .add_bond(bond)
            .expect("first bond should be accepted");

        assert_eq!(
            builder.add_bond(BondSpec {
                atom_a: second,
                atom_b: first,
                ..bond
            }),
            Err(TopologyBuildError::DuplicateBond {
                atom_a: first,
                atom_b: second,
            })
        );
    }

    #[test]
    fn topology_finds_stored_bond_metadata_in_either_order() {
        let (mut builder, first, second) = builder_with_two_atoms();
        let (_, foreign, _) = builder_with_two_atoms();
        builder
            .add_bond(BondSpec {
                atom_a: first,
                atom_b: second,
                order: BondOrder::Unknown,
                kind: BondKind::Coordination,
                source: BondSource::ExplicitFile,
            })
            .unwrap();
        let topology = builder.build().unwrap();
        let bond = topology.bond_between(second, first).unwrap();
        assert_eq!(topology.bond_between(first, second), Some(bond));
        assert_eq!(bond.order(), BondOrder::Unknown);
        assert_eq!(bond.kind(), BondKind::Coordination);
        assert_eq!(bond.source(), BondSource::ExplicitFile);
        assert!(topology.bond_between(first, first).is_none());
        assert!(topology.bond_between(foreign, second).is_none());
    }

    #[test]
    fn element_rejects_numbers_outside_the_periodic_table() {
        assert_eq!(
            Element::from_atomic_number(0),
            Err(ElementError::InvalidAtomicNumber(0))
        );
        assert_eq!(
            Element::from_atomic_number(119),
            Err(ElementError::InvalidAtomicNumber(119))
        );
        assert_eq!(Element::UNKNOWN.atomic_number(), None);
    }
}
