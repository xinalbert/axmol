#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Molecular selection syntax and topology-only evaluation for `AXMol`.
//!
//! Evaluation uses a single immutable topology. The parser also accepts
//! scene-dependent syntax for callers that provide an evaluator for it.

use std::{collections::HashSet, error::Error, fmt};

use axmol_core::{AtomKey, Element, ResidueKey, Topology, TopologyId, TopologyRevision};

mod spatial;

#[doc(hidden)]
pub use spatial::CartesianPositionIndex;
pub use spatial::{AtomContact, AtomNeighbor, NeighborSearch, ResidueContact, SpatialQueryError};

/// A topology-bound collection of selected compact atom slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomSet {
    topology: TopologyBinding,
    words: Vec<u64>,
}

impl AtomSet {
    /// Returns the number of bytes occupied by the bitmap words.
    #[must_use]
    pub fn storage_bytes(&self) -> usize {
        self.words.len() * std::mem::size_of::<u64>()
    }

    /// Creates an empty set compatible only with `topology`.
    #[must_use]
    pub fn empty(topology: &Topology) -> Self {
        Self {
            topology: TopologyBinding::from_topology(topology),
            words: vec![0; word_count(topology.atom_count())],
        }
    }

    /// Creates a set containing every atom in `topology`.
    #[must_use]
    pub fn all(topology: &Topology) -> Self {
        let mut set = Self::empty(topology);
        set.words.fill(u64::MAX);
        set.clear_unused_tail_bits();
        set
    }

    /// Builds a set from stable atom keys in `topology`.
    ///
    /// # Errors
    ///
    /// Returns [`AtomSetError::UnknownAtom`] when a key is absent from
    /// `topology`; no partial selection is returned.
    pub fn from_atom_keys(
        topology: &Topology,
        atom_keys: impl IntoIterator<Item = AtomKey>,
    ) -> Result<Self, AtomSetError> {
        let mut set = Self::empty(topology);
        for atom_key in atom_keys {
            let index = topology
                .atom_index(atom_key)
                .ok_or(AtomSetError::UnknownAtom { atom_key })?;
            set.set_slot(index.get());
        }
        Ok(set)
    }

    /// Returns the topology identity required by this set.
    #[must_use]
    pub const fn topology_identity(&self) -> TopologyId {
        self.topology.identity
    }

    /// Returns the topology revision required by this set.
    #[must_use]
    pub const fn topology_revision(&self) -> TopologyRevision {
        self.topology.revision
    }

    /// Returns the number of selected atoms.
    #[must_use]
    pub fn len(&self) -> usize {
        self.words
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }

    /// Returns whether no atom is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|word| *word == 0)
    }

    /// Returns whether `atom_key` is selected after validating the topology.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch when the supplied topology differs, or an
    /// unknown-atom error when its key cannot be resolved.
    pub fn contains_atom(
        &self,
        topology: &Topology,
        atom_key: AtomKey,
    ) -> Result<bool, AtomSetError> {
        self.ensure_topology(topology)?;
        let index = topology
            .atom_index(atom_key)
            .ok_or(AtomSetError::UnknownAtom { atom_key })?;
        Ok(self.contains_slot(index.get()))
    }

    /// Iterates selected stable atom keys after validating the topology.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch rather than exposing slots from another
    /// topology with a coincidentally equal atom count.
    pub fn atom_keys<'a>(
        &'a self,
        topology: &'a Topology,
    ) -> Result<impl Iterator<Item = AtomKey> + 'a, AtomSetError> {
        Ok(self
            .atom_slots(topology)?
            .map(|slot| topology.atoms()[slot].key()))
    }

    /// Returns the selected compact slots in topology order.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch if the selection belongs to another topology.
    pub fn atom_slots<'a>(
        &'a self,
        topology: &Topology,
    ) -> Result<impl Iterator<Item = usize> + 'a, AtomSetError> {
        self.ensure_topology(topology)?;
        Ok(self.selected_slots())
    }

    /// Returns one selection flag per topology slot, suitable for structure export.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch if the selection belongs to another topology.
    pub fn to_mask(&self, topology: &Topology) -> Result<Vec<bool>, AtomSetError> {
        self.ensure_topology(topology)?;
        Ok((0..topology.atom_count())
            .map(|slot| self.contains_slot(slot))
            .collect())
    }

    fn selected_slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(word_index, mut word)| {
                std::iter::from_fn(move || {
                    if word == 0 {
                        return None;
                    }
                    let bit = word.trailing_zeros() as usize;
                    word &= word - 1;
                    Some(word_index * u64::BITS as usize + bit)
                })
            })
    }

    /// Returns the distinct residues containing the selected atoms.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch if the selection belongs to another topology.
    pub fn residue_keys(&self, topology: &Topology) -> Result<HashSet<ResidueKey>, AtomSetError> {
        self.ensure_topology(topology)?;
        Ok(self.selected_residues(topology))
    }

    fn selected_residues(&self, topology: &Topology) -> HashSet<ResidueKey> {
        self.selected_slots()
            .map(|slot| topology.atoms()[slot].residue())
            .collect()
    }

    /// Selects every atom in each residue that contains a selected atom.
    ///
    /// # Errors
    ///
    /// Returns a topology mismatch if the selection belongs to another topology.
    pub fn expand_residues(&self, topology: &Topology) -> Result<Self, AtomSetError> {
        self.ensure_topology(topology)?;
        Ok(self.expand_compatible_residues(topology))
    }

    fn expand_compatible_residues(&self, topology: &Topology) -> Self {
        let residues = self.selected_residues(topology);
        Self::evaluate_predicate(topology, |topology, slot| {
            residues.contains(&topology.atoms()[slot].residue())
        })
    }

    /// Returns the union of two sets with the same topology binding.
    ///
    /// # Errors
    ///
    /// Returns [`AtomSetError::TopologyMismatch`] for sets from separate
    /// topology identities or revisions.
    pub fn union(&self, other: &Self) -> Result<Self, AtomSetError> {
        self.combine(other, |left, right| left | right)
    }

    /// Returns the intersection of two sets with the same topology binding.
    ///
    /// # Errors
    ///
    /// Returns [`AtomSetError::TopologyMismatch`] for incompatible sets.
    pub fn intersection(&self, other: &Self) -> Result<Self, AtomSetError> {
        self.combine(other, |left, right| left & right)
    }

    /// Returns atoms in `self` but not in `other` for the same topology binding.
    ///
    /// # Errors
    ///
    /// Returns [`AtomSetError::TopologyMismatch`] for incompatible sets.
    pub fn difference(&self, other: &Self) -> Result<Self, AtomSetError> {
        self.combine(other, |left, right| left & !right)
    }

    /// Returns every unselected atom from this set's bound topology.
    #[must_use]
    pub fn complement(&self) -> Self {
        let mut complement = self.clone();
        for word in &mut complement.words {
            *word = !*word;
        }
        complement.clear_unused_tail_bits();
        complement
    }

    /// Selects atoms by a predicate called with the topology and each compact atom slot.
    #[must_use]
    pub fn evaluate_predicate(
        topology: &Topology,
        predicate: impl Fn(&Topology, usize) -> bool,
    ) -> Self {
        let mut set = Self::empty(topology);
        for slot in 0..topology.atom_count() {
            if predicate(topology, slot) {
                set.set_slot(slot);
            }
        }
        set
    }

    fn combine(
        &self,
        other: &Self,
        operation: impl Fn(u64, u64) -> u64,
    ) -> Result<Self, AtomSetError> {
        self.ensure_compatible_with(other)?;
        let mut result = self.clone();
        for (word, other_word) in result.words.iter_mut().zip(&other.words) {
            *word = operation(*word, *other_word);
        }
        Ok(result)
    }

    fn ensure_topology(&self, topology: &Topology) -> Result<(), AtomSetError> {
        let found = TopologyBinding::from_topology(topology);
        if self.topology == found {
            Ok(())
        } else {
            Err(AtomSetError::TopologyMismatch {
                expected: self.topology,
                found,
            })
        }
    }

    fn ensure_compatible_with(&self, other: &Self) -> Result<(), AtomSetError> {
        if self.topology == other.topology {
            Ok(())
        } else {
            Err(AtomSetError::TopologyMismatch {
                expected: self.topology,
                found: other.topology,
            })
        }
    }

    fn contains_slot(&self, slot: usize) -> bool {
        self.words
            .get(slot / u64::BITS as usize)
            .is_some_and(|word| word & (1_u64 << (slot % u64::BITS as usize)) != 0)
    }

    fn set_slot(&mut self, slot: usize) {
        if let Some(word) = self.words.get_mut(slot / u64::BITS as usize) {
            *word |= 1_u64 << (slot % u64::BITS as usize);
        }
    }

    fn clear_unused_tail_bits(&mut self) {
        let remaining = self.topology.atom_count % u64::BITS as usize;
        if remaining == 0 {
            return;
        }
        if let Some(last) = self.words.last_mut() {
            *last &= (1_u64 << remaining) - 1;
        }
    }
}

fn word_count(atom_count: usize) -> usize {
    atom_count.div_ceil(u64::BITS as usize)
}

/// Topology facts that make an [`AtomSet`] safe to reuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopologyBinding {
    identity: TopologyId,
    revision: TopologyRevision,
    atom_count: usize,
}

impl TopologyBinding {
    fn from_topology(topology: &Topology) -> Self {
        Self {
            identity: topology.identity(),
            revision: topology.revision(),
            atom_count: topology.atom_count(),
        }
    }

    /// Returns the process-local topology identity.
    #[must_use]
    pub const fn identity(self) -> TopologyId {
        self.identity
    }

    /// Returns the topology revision.
    #[must_use]
    pub const fn revision(self) -> TopologyRevision {
        self.revision
    }

    /// Returns the compact atom-slot count.
    #[must_use]
    pub const fn atom_count(self) -> usize {
        self.atom_count
    }
}

/// Failure while constructing or combining a topology-bound [`AtomSet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomSetError {
    /// A caller supplied a key absent from the topology.
    UnknownAtom {
        /// Stable key that could not be resolved.
        atom_key: AtomKey,
    },
    /// Two operations used distinct topology identities, revisions, or sizes.
    TopologyMismatch {
        /// Binding retained by the first operand or selection.
        expected: TopologyBinding,
        /// Binding supplied by the other operand or topology.
        found: TopologyBinding,
    },
}

impl fmt::Display for AtomSetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownAtom { atom_key } => {
                write!(formatter, "{atom_key} is absent from topology")
            }
            Self::TopologyMismatch { expected, found } => write!(
                formatter,
                "atom set for {} revision {} with {} atoms is incompatible with {} revision {} with {} atoms",
                expected.identity,
                expected.revision,
                expected.atom_count,
                found.identity,
                found.revision,
                found.atom_count,
            ),
        }
    }
}

impl Error for AtomSetError {}

/// Parsed molecular selection expression.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectionExpr {
    /// Every atom in the topology.
    All,
    /// No atoms in the topology.
    None,
    /// An author chain identifier.
    AuthorChain(String),
    /// An author residue-number range, inclusive on both ends.
    AuthorResidue(ResidueRange),
    /// A label residue-number range, inclusive on both ends.
    LabelResidue(ResidueRange),
    /// A residue name, compared without case sensitivity.
    ResidueName(String),
    /// An exact source atom name.
    AtomName(String),
    /// A normalized chemical element.
    Element(Element),
    /// An application-owned object name.
    Object(String),
    /// An application-owned instance key.
    Instance(u32),
    /// A named selection or built-in shortcut resolved by the application.
    Named(String),
    /// Atoms from the left expression within `distance_angstrom` of the right.
    Within {
        /// Candidate atoms to retain.
        subject: Box<Self>,
        /// Inclusive cutoff in angstroms.
        distance_angstrom: f64,
        /// Reference atoms.
        target: Box<Self>,
    },
    /// Neighbors around the source selection, excluding source members.
    Around {
        /// Reference atoms.
        source: Box<Self>,
        /// Inclusive cutoff in angstroms.
        distance_angstrom: f64,
    },
    /// Expands selected atoms to complete residues within their topology.
    ByResidue(Box<Self>),
    /// Boolean negation.
    Not(Box<Self>),
    /// Boolean intersection.
    And(Box<Self>, Box<Self>),
    /// Boolean union.
    Or(Box<Self>, Box<Self>),
}

/// An inclusive integer residue-number range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResidueRange {
    start: i32,
    end: i32,
}

impl ResidueRange {
    /// Creates an inclusive range. Reversed endpoints are normalized.
    #[must_use]
    pub const fn new(first: i32, second: i32) -> Self {
        if first <= second {
            Self {
                start: first,
                end: second,
            }
        } else {
            Self {
                start: second,
                end: first,
            }
        }
    }

    /// Returns the inclusive lower endpoint.
    #[must_use]
    pub const fn start(self) -> i32 {
        self.start
    }

    /// Returns the inclusive upper endpoint.
    #[must_use]
    pub const fn end(self) -> i32 {
        self.end
    }

    fn contains(self, value: i32) -> bool {
        (self.start..=self.end).contains(&value)
    }
}

/// Parses a molecular selection expression.
///
/// Boolean precedence is `not`/`!` > `and`/`&` > `or`/`|`. Spatial postfix
/// operators bind more tightly than boolean operators: `A within 5 of B`,
/// `A around 5`, and `byres (A)`. Selector values support `+` lists. Residue
/// ranges use `start-end`, including `-5--1`. Double quotes delimit literal
/// selector values such as `object "chain A copy"`.
///
/// # Errors
///
/// Returns [`SelectionParseError`] with the byte offset of malformed or
/// unsupported syntax.
pub fn parse_selection(input: &str) -> Result<SelectionExpr, SelectionParseError> {
    Parser::new(input)?.parse()
}

/// Evaluates a topology-only selection from immutable topology facts.
///
/// # Errors
///
/// Returns [`StaticSelectionError::RequiresSceneContext`] for object, instance,
/// spatial expressions and named expressions other than the built-in `ca` shortcut.
pub fn evaluate_selection(
    topology: &Topology,
    expression: &SelectionExpr,
) -> Result<AtomSet, StaticSelectionError> {
    evaluate_with_names(topology, expression, |actual, expected| actual == expected)
}

/// Evaluates a topology selection with a custom comparison for atom and chain names.
///
/// # Errors
///
/// Returns the same errors as [`evaluate_selection`].
pub fn evaluate_with_names(
    topology: &Topology,
    expression: &SelectionExpr,
    matches_name: fn(&str, &str) -> bool,
) -> Result<AtomSet, StaticSelectionError> {
    let selection = match expression {
        SelectionExpr::All => AtomSet::all(topology),
        SelectionExpr::None => AtomSet::empty(topology),
        SelectionExpr::AuthorChain(identifier) => {
            AtomSet::evaluate_predicate(topology, |topology, slot| {
                let Some(atom) = topology.atoms().get(slot) else {
                    return false;
                };
                let Some(residue) = topology.residue(atom.residue()) else {
                    return false;
                };
                topology
                    .chain(residue.chain())
                    .and_then(|chain| chain.auth_asym_id())
                    .is_some_and(|chain_id| matches_name(chain_id, identifier))
            })
        }
        SelectionExpr::AuthorResidue(range) => select_residue_range(topology, *range, false),
        SelectionExpr::LabelResidue(range) => select_residue_range(topology, *range, true),
        SelectionExpr::AtomName(name) => AtomSet::evaluate_predicate(topology, |topology, slot| {
            topology
                .atoms()
                .get(slot)
                .is_some_and(|atom| matches_name(atom.name(), name))
        }),
        SelectionExpr::ResidueName(name) => {
            AtomSet::evaluate_predicate(topology, |topology, slot| {
                let Some(atom) = topology.atoms().get(slot) else {
                    return false;
                };
                topology
                    .residue(atom.residue())
                    .is_some_and(|residue| residue.name().eq_ignore_ascii_case(name))
            })
        }
        SelectionExpr::Element(element) => {
            AtomSet::evaluate_predicate(topology, |topology, slot| {
                topology
                    .atoms()
                    .get(slot)
                    .is_some_and(|atom| atom.element() == *element)
            })
        }
        SelectionExpr::Not(inner) => {
            evaluate_with_names(topology, inner, matches_name)?.complement()
        }
        SelectionExpr::And(left, right) => combine_evaluated(
            evaluate_with_names(topology, left, matches_name)?,
            evaluate_with_names(topology, right, matches_name)?,
            |left, right| left & right,
        ),
        SelectionExpr::Or(left, right) => combine_evaluated(
            evaluate_with_names(topology, left, matches_name)?,
            evaluate_with_names(topology, right, matches_name)?,
            |left, right| left | right,
        ),
        SelectionExpr::ByResidue(inner) => {
            let selection = evaluate_with_names(topology, inner, matches_name)?;
            selection.expand_compatible_residues(topology)
        }
        SelectionExpr::Named(name) if name.eq_ignore_ascii_case("ca") => {
            return evaluate_with_names(
                topology,
                &SelectionExpr::AtomName("CA".to_owned()),
                matches_name,
            );
        }
        SelectionExpr::Object(_)
        | SelectionExpr::Instance(_)
        | SelectionExpr::Named(_)
        | SelectionExpr::Within { .. }
        | SelectionExpr::Around { .. } => return Err(StaticSelectionError::RequiresSceneContext),
    };
    Ok(selection)
}

fn select_residue_range(topology: &Topology, range: ResidueRange, label: bool) -> AtomSet {
    AtomSet::evaluate_predicate(topology, |topology, slot| {
        let Some(atom) = topology.atoms().get(slot) else {
            return false;
        };
        let Some(residue) = topology.residue(atom.residue()) else {
            return false;
        };
        let number = if label {
            residue.label_sequence()
        } else {
            residue.auth_sequence()
        };
        number
            .and_then(axmol_core::ResidueNumber::numeric)
            .is_some_and(|value| range.contains(value))
    })
}

fn combine_evaluated(
    mut left: AtomSet,
    right: AtomSet,
    operation: impl Fn(u64, u64) -> u64,
) -> AtomSet {
    for (word, other_word) in left.words.iter_mut().zip(right.words) {
        *word = operation(*word, other_word);
    }
    left
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    value: String,
    offset: usize,
    quoted: bool,
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
}

impl Parser {
    fn new(input: &str) -> Result<Self, SelectionParseError> {
        let mut tokens = Vec::new();
        let mut start = None;
        let mut characters = input.char_indices().peekable();
        while let Some((offset, character)) = characters.next() {
            match character {
                '"' if start.is_none() => {
                    let mut value = String::new();
                    loop {
                        let (_, character) = characters
                            .next()
                            .ok_or(SelectionParseError::UnterminatedQuote { offset })?;
                        match character {
                            '"' => break,
                            '\\' => match characters.peek() {
                                Some(&(_, escaped @ ('"' | '\\'))) => {
                                    characters.next();
                                    value.push(escaped);
                                }
                                _ => value.push(character),
                            },
                            _ => value.push(character),
                        }
                    }
                    tokens.push(Token {
                        value,
                        offset,
                        quoted: true,
                    });
                }
                '(' | ')' | '&' | '|' | '!' => {
                    if let Some(word_start) = start.take() {
                        tokens.push(Token {
                            value: input[word_start..offset].to_owned(),
                            offset: word_start,
                            quoted: false,
                        });
                    }
                    tokens.push(Token {
                        value: character.to_string(),
                        offset,
                        quoted: false,
                    });
                }
                character if character.is_whitespace() => {
                    if let Some(word_start) = start.take() {
                        tokens.push(Token {
                            value: input[word_start..offset].to_owned(),
                            offset: word_start,
                            quoted: false,
                        });
                    }
                }
                _ if start.is_none() => start = Some(offset),
                _ => {}
            }
        }
        if let Some(word_start) = start {
            tokens.push(Token {
                value: input[word_start..].to_owned(),
                offset: word_start,
                quoted: false,
            });
        }
        if tokens.is_empty() {
            return Err(SelectionParseError::UnexpectedEnd {
                expected: "a selection predicate",
            });
        }
        Ok(Self { tokens, cursor: 0 })
    }

    fn parse(mut self) -> Result<SelectionExpr, SelectionParseError> {
        let expression = self.parse_or()?;
        if let Some(token) = self.peek() {
            return Err(SelectionParseError::UnexpectedToken {
                offset: token.offset,
                token: token.value.clone(),
            });
        }
        Ok(expression)
    }

    fn parse_or(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let mut expression = self.parse_and()?;
        while self.consume_operator("or", "|") {
            expression = SelectionExpr::Or(Box::new(expression), Box::new(self.parse_and()?));
        }
        Ok(expression)
    }

    fn parse_and(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let mut expression = self.parse_unary()?;
        while self.consume_operator("and", "&") {
            expression = SelectionExpr::And(Box::new(expression), Box::new(self.parse_unary()?));
        }
        Ok(expression)
    }

    fn parse_unary(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        if self.consume_operator("not", "!") {
            return Ok(SelectionExpr::Not(Box::new(self.parse_unary()?)));
        }
        if self.consume_keyword("byres") {
            return Ok(SelectionExpr::ByResidue(Box::new(self.parse_unary()?)));
        }
        self.parse_spatial()
    }

    fn parse_spatial(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let mut expression = self.parse_primary()?;
        while let Some(operator) = self.peek().cloned() {
            if operator.quoted {
                break;
            }
            if operator.value.eq_ignore_ascii_case("within") {
                self.next();
                let distance_angstrom = self.parse_distance()?;
                self.require_keyword("of")?;
                expression = SelectionExpr::Within {
                    subject: Box::new(expression),
                    distance_angstrom,
                    target: Box::new(self.parse_primary()?),
                };
            } else if operator.value.eq_ignore_ascii_case("around") {
                self.next();
                expression = SelectionExpr::Around {
                    source: Box::new(expression),
                    distance_angstrom: self.parse_distance()?,
                };
            } else {
                break;
            }
        }
        Ok(expression)
    }

    fn parse_primary(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        if self.consume_value("(") {
            let expression = self.parse_or()?;
            self.require_keyword(")")?;
            return Ok(expression);
        }
        let predicate = self.required_value("a selection predicate")?;
        if predicate.quoted {
            return Ok(SelectionExpr::Named(predicate.value));
        }
        match predicate.value.to_ascii_lowercase().as_str() {
            "all" => Ok(SelectionExpr::All),
            "none" => Ok(SelectionExpr::None),
            "hydro" | "hydrogens" => Ok(SelectionExpr::Element(
                Element::from_symbol("H").expect("known element"),
            )),
            "chain" | "c." => self.parse_names("a chain identifier", SelectionExpr::AuthorChain),
            "resi" | "resid" | "i." => self.parse_residue(false),
            "label_resi" => self.parse_residue(true),
            "name" | "n." => self.parse_names("an atom name", SelectionExpr::AtomName),
            "resn" | "resname" | "r." => {
                self.parse_names("a residue name", SelectionExpr::ResidueName)
            }
            "elem" | "element" | "e." => self.parse_element(),
            "object" => Ok(SelectionExpr::Object(
                self.required_value("an object name")?.value,
            )),
            "instance" => self.parse_instance(),
            _ => Ok(SelectionExpr::Named(predicate.value)),
        }
    }

    fn parse_names(
        &mut self,
        expected: &'static str,
        selector: impl Fn(String) -> SelectionExpr,
    ) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value(expected)?;
        parse_selector_values(&token, |value, _| Ok(selector(value.to_owned())))
    }

    fn parse_residue(&mut self, label: bool) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value("an integer residue range")?;
        let selector = if label {
            SelectionExpr::LabelResidue
        } else {
            SelectionExpr::AuthorResidue
        };
        let spec = token.value.strip_prefix('=').unwrap_or(&token.value);
        if let Some(range) = parse_residue_range(spec) {
            return Ok(selector(range));
        }
        parse_selector_values(&token, |value, offset| {
            parse_residue_range(value).map(selector).ok_or_else(|| {
                SelectionParseError::InvalidResidueRange {
                    offset,
                    value: value.to_owned(),
                }
            })
        })
    }

    fn parse_element(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value("an element symbol")?;
        parse_selector_values(&token, |value, offset| {
            Element::from_symbol(value)
                .map(SelectionExpr::Element)
                .ok_or_else(|| SelectionParseError::InvalidElement {
                    offset,
                    value: value.to_owned(),
                })
        })
    }

    fn parse_instance(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value("an instance number")?;
        let instance = token
            .value
            .parse::<u32>()
            .ok()
            .filter(|value| *value != 0)
            .ok_or(SelectionParseError::InvalidInstance {
                offset: token.offset,
                value: token.value,
            })?;
        Ok(SelectionExpr::Instance(instance))
    }

    fn parse_distance(&mut self) -> Result<f64, SelectionParseError> {
        let token = self.required_value("a non-negative distance in angstroms")?;
        token
            .value
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or(SelectionParseError::InvalidDistance {
                offset: token.offset,
                value: token.value,
            })
    }

    fn require_keyword(&mut self, expected: &'static str) -> Result<(), SelectionParseError> {
        let token = self
            .next()
            .ok_or(SelectionParseError::UnexpectedEnd { expected })?;
        if !token.quoted && token.value.eq_ignore_ascii_case(expected) {
            Ok(())
        } else {
            Err(SelectionParseError::UnexpectedToken {
                offset: token.offset,
                token: token.value,
            })
        }
    }

    fn required_value(&mut self, expected: &'static str) -> Result<Token, SelectionParseError> {
        let token = self
            .next()
            .ok_or(SelectionParseError::UnexpectedEnd { expected })?;
        if !token.quoted
            && matches!(
                token.value.to_ascii_lowercase().as_str(),
                "(" | ")" | "&" | "|" | "!" | "and" | "or" | "not"
            )
        {
            return Err(SelectionParseError::UnexpectedToken {
                offset: token.offset,
                token: token.value,
            });
        }
        Ok(token)
    }

    fn consume_keyword(&mut self, keyword: &str) -> bool {
        self.peek()
            .is_some_and(|token| !token.quoted && token.value.eq_ignore_ascii_case(keyword))
            && self.next().is_some()
    }

    fn consume_operator(&mut self, keyword: &str, symbol: &str) -> bool {
        let matches = self.peek().is_some_and(|token| {
            !token.quoted && (token.value.eq_ignore_ascii_case(keyword) || token.value == symbol)
        });
        matches && self.next().is_some()
    }

    fn consume_value(&mut self, value: &str) -> bool {
        self.peek()
            .is_some_and(|token| !token.quoted && token.value == value)
            && self.next().is_some()
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.cursor)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.cursor).cloned()?;
        self.cursor += 1;
        Some(token)
    }
}

fn parse_selector_values(
    token: &Token,
    parse: impl Fn(&str, usize) -> Result<SelectionExpr, SelectionParseError>,
) -> Result<SelectionExpr, SelectionParseError> {
    if token.quoted {
        return parse(&token.value, token.offset);
    }
    let mut offset = token.offset;
    let mut expressions = Vec::new();
    for value in token.value.split('+') {
        if value.is_empty() {
            return Err(SelectionParseError::UnexpectedToken {
                offset: offset.min(token.offset + token.value.len().saturating_sub(1)),
                token: "+".to_owned(),
            });
        }
        expressions.push(parse(value, offset)?);
        offset += value.len() + 1;
    }
    Ok(union_selector_values(expressions))
}

fn union_selector_values(expressions: Vec<SelectionExpr>) -> SelectionExpr {
    fn union(expressions: &mut impl Iterator<Item = SelectionExpr>, count: usize) -> SelectionExpr {
        if count == 1 {
            return expressions.next().expect("one remaining selector value");
        }
        let mid = count / 2;
        SelectionExpr::Or(
            Box::new(union(expressions, mid)),
            Box::new(union(expressions, count - mid)),
        )
    }
    let count = expressions.len();
    union(&mut expressions.into_iter(), count)
}

fn parse_residue_range(value: &str) -> Option<ResidueRange> {
    if let Ok(number) = value.parse::<i32>() {
        return Some(ResidueRange::new(number, number));
    }
    for separator in 1..value.len() {
        if value.as_bytes().get(separator) != Some(&b'-') {
            continue;
        }
        if let (Ok(first), Ok(second)) = (
            value[..separator].parse::<i32>(),
            value[separator + 1..].parse::<i32>(),
        ) {
            return Some(ResidueRange::new(first, second));
        }
    }
    None
}

/// Parse failure with a zero-based byte offset into the original expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionParseError {
    /// The expression ended before a required term was found.
    UnexpectedEnd { expected: &'static str },
    /// A token is invalid at this parser position.
    UnexpectedToken { offset: usize, token: String },
    /// A double-quoted value is missing its closing quote.
    UnterminatedQuote { offset: usize },
    /// A predicate is outside the supported static syntax.
    UnknownPredicate { offset: usize, predicate: String },
    /// A residue range is malformed or cannot fit in `i32`.
    InvalidResidueRange { offset: usize, value: String },
    /// An element symbol is not in the IUPAC table.
    InvalidElement { offset: usize, value: String },
    /// A spatial cutoff is malformed, negative, or non-finite.
    InvalidDistance { offset: usize, value: String },
    /// An instance number is malformed or zero.
    InvalidInstance { offset: usize, value: String },
}

impl fmt::Display for SelectionParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd { expected } => {
                write!(formatter, "selection ended; expected {expected}")
            }
            Self::UnexpectedToken { offset, token } => {
                write!(formatter, "unexpected token {token:?} at byte {offset}")
            }
            Self::UnterminatedQuote { offset } => {
                write!(formatter, "unterminated quote at byte {offset}")
            }
            Self::UnknownPredicate { offset, predicate } => write!(
                formatter,
                "unsupported predicate {predicate:?} at byte {offset}"
            ),
            Self::InvalidResidueRange { offset, value } => write!(
                formatter,
                "invalid residue range {value:?} at byte {offset}"
            ),
            Self::InvalidElement { offset, value } => write!(
                formatter,
                "invalid element symbol {value:?} at byte {offset}"
            ),
            Self::InvalidDistance { offset, value } => {
                write!(formatter, "invalid distance {value:?} at byte {offset}")
            }
            Self::InvalidInstance { offset, value } => {
                write!(formatter, "invalid instance {value:?} at byte {offset}")
            }
        }
    }
}

impl Error for SelectionParseError {}

/// Failure when scene-dependent syntax is evaluated without a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticSelectionError {
    /// The expression requires application-owned scene or document state.
    RequiresSceneContext,
}

impl fmt::Display for StaticSelectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("selection expression requires scene context")
    }
}

impl Error for StaticSelectionError {}

#[cfg(test)]
mod tests {
    use axmol_core::{AtomSpec, ChainSpec, ResidueNumber, ResidueSpec, TopologyBuilder};

    use super::*;

    #[test]
    fn atom_set_rejects_a_foreign_key_with_the_same_ordinal() {
        let local = topology();
        let foreign = topology();
        let key = foreign.atoms()[0].key();
        assert_eq!(local.atoms()[0].key().get(), key.get());
        assert!(matches!(
            AtomSet::from_atom_keys(&local, [key]),
            Err(AtomSetError::UnknownAtom { atom_key }) if atom_key == key
        ));
    }

    fn topology() -> Topology {
        topology_with_extra_atoms(0)
    }

    fn topology_with_extra_atoms(count: usize) -> Topology {
        let mut builder = TopologyBuilder::new();
        let chain_a = builder
            .add_chain(ChainSpec {
                auth_asym_id: Some("A".to_owned()),
                label_asym_id: Some("LA".to_owned()),
            })
            .unwrap();
        let chain_b = builder
            .add_chain(ChainSpec {
                auth_asym_id: Some("B".to_owned()),
                label_asym_id: Some("LB".to_owned()),
            })
            .unwrap();
        let residue_a = builder
            .add_residue(ResidueSpec {
                chain: chain_a,
                name: "GLY".to_owned(),
                auth_sequence: Some(ResidueNumber::new("10")),
                label_sequence: Some(ResidueNumber::new("100")),
                insertion_code: None,
            })
            .unwrap();
        let residue_b = builder
            .add_residue(ResidueSpec {
                chain: chain_b,
                name: "LIG".to_owned(),
                auth_sequence: Some(ResidueNumber::new("10")),
                label_sequence: Some(ResidueNumber::new("200")),
                insertion_code: None,
            })
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "N",
                Element::from_symbol("N").unwrap(),
                residue_a,
            ))
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "CA",
                Element::from_symbol("C").unwrap(),
                residue_a,
            ))
            .unwrap();
        builder
            .add_atom(AtomSpec::new(
                "C1",
                Element::from_symbol("C").unwrap(),
                residue_b,
            ))
            .unwrap();
        for _ in 0..count {
            builder
                .add_atom(AtomSpec::new(
                    "C",
                    Element::from_symbol("C").unwrap(),
                    residue_b,
                ))
                .unwrap();
        }
        builder.build().unwrap()
    }

    #[test]
    fn atom_slots_skip_empty_words_and_preserve_topology_order() {
        let topology = topology_with_extra_atoms(191);
        let slots = [193, 64, 63, 0];
        let set =
            AtomSet::from_atom_keys(&topology, slots.map(|slot| topology.atoms()[slot].key()))
                .unwrap();
        assert!(set.atom_slots(&topology).unwrap().eq([0, 63, 64, 193]));
        assert!(
            set.complement()
                .atom_slots(&topology)
                .unwrap()
                .eq((0..topology.atom_count()).filter(|slot| !slots.contains(slot)))
        );
    }

    #[test]
    fn parser_observes_boolean_precedence_and_parentheses() {
        let expression = parse_selection("not chain A or chain B and name C1").unwrap();
        assert!(
            matches!(expression, SelectionExpr::Or(_, right) if matches!(*right, SelectionExpr::And(_, _)))
        );
        let parenthesized = parse_selection("not (chain A or chain B) and element C").unwrap();
        assert!(
            matches!(parenthesized, SelectionExpr::And(left, _) if matches!(*left, SelectionExpr::Not(_)))
        );
        let symbolic = parse_selection("!c. A | c. B & n. CA").unwrap();
        assert!(
            matches!(symbolic, SelectionExpr::Or(left, right) if matches!(*left, SelectionExpr::Not(_)) && matches!(*right, SelectionExpr::And(_, _)))
        );
    }

    #[test]
    fn pymol_selector_aliases_lists_and_ca_select_consistent_atoms() {
        let topology = topology();
        let select =
            |query: &str| evaluate_selection(&topology, &parse_selection(query).unwrap()).unwrap();

        let canonical = select("chain A and resi 10 and name CA");
        let shorthand = select("c. A & i. 10 & n. CA");
        assert_eq!(shorthand, canonical);
        assert_eq!(select("r. gly"), select("resn GLY"));
        assert_eq!(select("r. GLY+ALA"), select("resn GLY or resn ALA"));
        assert_eq!(select("n. CA+N"), select("name CA or name N"));
        assert_eq!(select("e. C+N"), select("elem C or element N"));
        assert_eq!(select("ca"), select("name CA"));
        assert_eq!(select("c. A+B"), AtomSet::all(&topology));
        assert_eq!(
            select("i. -3--1+10+20"),
            select("resi -3--1 or resi 10 or resi 20")
        );
    }

    #[test]
    fn malformed_selector_lists_report_the_bad_separator() {
        for expression in ["name +CA", "resn GLY+", "elem C++N"] {
            assert!(matches!(
                parse_selection(expression),
                Err(SelectionParseError::UnexpectedToken { token, .. }) if token == "+"
            ));
        }
        for expression in ["chain A & |", "name CA or )", "name ("] {
            assert!(matches!(
                parse_selection(expression),
                Err(SelectionParseError::UnexpectedToken { .. })
            ));
        }
    }

    #[test]
    fn evaluator_keeps_author_and_label_numbering_distinct() {
        let topology = topology();
        let author = evaluate_selection(
            &topology,
            &parse_selection("chain A and resi 10 and element C").unwrap(),
        )
        .unwrap();
        let label =
            evaluate_selection(&topology, &parse_selection("label_resi 200").unwrap()).unwrap();
        assert_eq!(author.len(), 1);
        assert_eq!(label.len(), 1);
        assert!(
            author
                .contains_atom(&topology, topology.atoms()[1].key())
                .unwrap()
        );
        assert!(
            label
                .contains_atom(&topology, topology.atoms()[2].key())
                .unwrap()
        );
    }

    #[test]
    fn negative_and_reversed_residue_ranges_are_inclusive() {
        assert_eq!(
            parse_residue_range("-5--1"),
            Some(ResidueRange::new(-5, -1))
        );
        assert_eq!(
            parse_residue_range("20-10"),
            Some(ResidueRange::new(10, 20))
        );
    }

    #[test]
    fn topology_selection_expands_residues_by_identity() {
        let topology = topology();
        let expression = parse_selection("byres (name CA)").unwrap();
        let selected = evaluate_selection(&topology, &expression).unwrap();
        assert_eq!(
            selected.atom_keys(&topology).unwrap().collect::<Vec<_>>(),
            vec![topology.atoms()[0].key(), topology.atoms()[1].key()]
        );
        assert_eq!(
            selected.residue_keys(&topology).unwrap(),
            HashSet::from([topology.residues()[0].key()])
        );
        assert!(matches!(
            evaluate_selection(&topology, &parse_selection("byres ligand").unwrap()),
            Err(StaticSelectionError::RequiresSceneContext)
        ));
    }

    #[test]
    fn set_operations_reject_another_topology() {
        let first = topology();
        let second = topology();
        assert!(matches!(
            AtomSet::all(&first).union(&AtomSet::all(&second)),
            Err(AtomSetError::TopologyMismatch { .. })
        ));
        assert!(matches!(
            AtomSet::all(&first).expand_residues(&second),
            Err(AtomSetError::TopologyMismatch { .. })
        ));
    }

    #[test]
    fn parser_represents_scene_terms_and_static_evaluator_rejects_them() {
        let expression = parse_selection("object protein within 5 of name CA").unwrap();
        assert!(
            matches!(expression, SelectionExpr::Within { subject, target, .. } if matches!(*subject, SelectionExpr::Object(_)) && matches!(*target, SelectionExpr::AtomName(_)))
        );
        assert_eq!(
            evaluate_selection(&topology(), &parse_selection("ligand").unwrap()),
            Err(StaticSelectionError::RequiresSceneContext)
        );
    }
}
