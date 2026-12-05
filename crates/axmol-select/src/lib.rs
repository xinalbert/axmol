#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Molecular selection syntax and topology-only evaluation for `AXMol`.
//!
//! Scene-dependent expressions are parsed here but evaluated by `axmol-app`.
//! This keeps topology predicates reusable without making this crate depend on
//! document ownership, coordinate frames, or rendering state.

use std::{error::Error, fmt};

use axmol_core::{AtomKey, Element, Topology, TopologyId, TopologyRevision};

/// A topology-bound collection of selected compact atom slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomSet {
    topology: TopologyBinding,
    words: Vec<u64>,
}

impl AtomSet {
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
        for word in &mut set.words {
            *word = u64::MAX;
        }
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
        self.ensure_topology(topology)?;
        Ok(topology
            .atoms()
            .iter()
            .enumerate()
            .filter(move |(slot, _)| self.contains_slot(*slot))
            .map(|(_, atom)| atom.key()))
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

    fn evaluate_predicate(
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
    /// An exact source atom name.
    AtomName(String),
    /// A normalized chemical element.
    Element(Element),
    /// An application-owned object name.
    Object(String),
    /// An application-owned instance key.
    Instance(u32),
    /// A named selection resolved by the application document.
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
    /// Expands selected atoms to complete residues within each scene instance.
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
/// Boolean precedence is `not > and > or`. Spatial postfix operators bind more
/// tightly than boolean operators: `A within 5 of B`, `A around 5`, and
/// `byres (A)`. Predicate values are unquoted exact tokens; residue ranges use
/// `start-end`, including `-5--1`.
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
/// named, spatial, or residue-expansion expressions.
pub fn evaluate_selection(
    topology: &Topology,
    expression: &SelectionExpr,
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
                    == Some(identifier.as_str())
            })
        }
        SelectionExpr::AuthorResidue(range) => select_residue_range(topology, *range, false),
        SelectionExpr::LabelResidue(range) => select_residue_range(topology, *range, true),
        SelectionExpr::AtomName(name) => AtomSet::evaluate_predicate(topology, |topology, slot| {
            topology
                .atoms()
                .get(slot)
                .is_some_and(|atom| atom.name() == name)
        }),
        SelectionExpr::Element(element) => {
            AtomSet::evaluate_predicate(topology, |topology, slot| {
                topology
                    .atoms()
                    .get(slot)
                    .is_some_and(|atom| atom.element() == *element)
            })
        }
        SelectionExpr::Not(inner) => evaluate_selection(topology, inner)?.complement(),
        SelectionExpr::And(left, right) => combine_evaluated(
            evaluate_selection(topology, left)?,
            evaluate_selection(topology, right)?,
            |left, right| left & right,
        ),
        SelectionExpr::Or(left, right) => combine_evaluated(
            evaluate_selection(topology, left)?,
            evaluate_selection(topology, right)?,
            |left, right| left | right,
        ),
        SelectionExpr::Object(_)
        | SelectionExpr::Instance(_)
        | SelectionExpr::Named(_)
        | SelectionExpr::Within { .. }
        | SelectionExpr::Around { .. }
        | SelectionExpr::ByResidue(_) => return Err(StaticSelectionError::RequiresSceneContext),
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
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
}

impl Parser {
    fn new(input: &str) -> Result<Self, SelectionParseError> {
        let mut tokens = Vec::new();
        let mut start = None;
        for (offset, character) in input.char_indices() {
            match character {
                '(' | ')' => {
                    if let Some(word_start) = start.take() {
                        tokens.push(Token {
                            value: input[word_start..offset].to_owned(),
                            offset: word_start,
                        });
                    }
                    tokens.push(Token {
                        value: character.to_string(),
                        offset,
                    });
                }
                character if character.is_whitespace() => {
                    if let Some(word_start) = start.take() {
                        tokens.push(Token {
                            value: input[word_start..offset].to_owned(),
                            offset: word_start,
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
        while self.consume_keyword("or") {
            expression = SelectionExpr::Or(Box::new(expression), Box::new(self.parse_and()?));
        }
        Ok(expression)
    }

    fn parse_and(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let mut expression = self.parse_unary()?;
        while self.consume_keyword("and") {
            expression = SelectionExpr::And(Box::new(expression), Box::new(self.parse_unary()?));
        }
        Ok(expression)
    }

    fn parse_unary(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        if self.consume_keyword("not") {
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
            if self.consume_value(")") {
                return Ok(expression);
            }
            return Err(SelectionParseError::UnexpectedEnd { expected: "')'" });
        }
        let predicate = self.next().ok_or(SelectionParseError::UnexpectedEnd {
            expected: "a selection predicate",
        })?;
        match predicate.value.to_ascii_lowercase().as_str() {
            "all" => Ok(SelectionExpr::All),
            "none" => Ok(SelectionExpr::None),
            "chain" => Ok(SelectionExpr::AuthorChain(
                self.required_value("a chain identifier")?.value,
            )),
            "resi" => self.parse_residue(false),
            "label_resi" => self.parse_residue(true),
            "name" => Ok(SelectionExpr::AtomName(
                self.required_value("an atom name")?.value,
            )),
            "element" => self.parse_element(),
            "object" => Ok(SelectionExpr::Object(
                self.required_value("an object name")?.value,
            )),
            "instance" => self.parse_instance(),
            _ => Ok(SelectionExpr::Named(predicate.value)),
        }
    }

    fn parse_residue(&mut self, label: bool) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value("an integer residue range")?;
        let range =
            parse_residue_range(&token.value).ok_or(SelectionParseError::InvalidResidueRange {
                offset: token.offset,
                value: token.value,
            })?;
        Ok(if label {
            SelectionExpr::LabelResidue(range)
        } else {
            SelectionExpr::AuthorResidue(range)
        })
    }

    fn parse_element(&mut self) -> Result<SelectionExpr, SelectionParseError> {
        let token = self.required_value("an element symbol")?;
        let element =
            Element::from_symbol(&token.value).ok_or(SelectionParseError::InvalidElement {
                offset: token.offset,
                value: token.value,
            })?;
        Ok(SelectionExpr::Element(element))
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
        if token.value.eq_ignore_ascii_case(expected) {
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
        if matches!(
            token.value.to_ascii_lowercase().as_str(),
            "(" | ")" | "and" | "or" | "not"
        ) {
            return Err(SelectionParseError::UnexpectedToken {
                offset: token.offset,
                token: token.value,
            });
        }
        Ok(token)
    }

    fn consume_keyword(&mut self, keyword: &str) -> bool {
        self.peek()
            .is_some_and(|token| token.value.eq_ignore_ascii_case(keyword))
            && self.next().is_some()
    }

    fn consume_value(&mut self, value: &str) -> bool {
        self.peek().is_some_and(|token| token.value == value) && self.next().is_some()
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
        builder.build().unwrap()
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
    fn set_operations_reject_another_topology() {
        let first = topology();
        let second = topology();
        assert!(matches!(
            AtomSet::all(&first).union(&AtomSet::all(&second)),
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
