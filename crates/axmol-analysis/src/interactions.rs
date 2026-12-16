//! Inter-residue contact heuristics for a single Cartesian frame (no PBC).
//! Directional hydrogen contacts require explicit H. No protonation or bond editing.
//!
//! ```
//! use axmol_analysis::interactions::{calculate, InteractionError, Report};
//! use axmol_core::{CoordinateFrame, Topology};
//! use std::sync::atomic::AtomicBool;
//! fn analyze(top: &Topology, frame: &CoordinateFrame, cancel: &AtomicBool)
//!     -> Result<Report, InteractionError> {
//!     calculate(top, frame, None, cancel)
//! }
//! ```
//!
//! Heuristics adapted from AX Inter `8c85e4d` (config and detector families),
//! not a reproduction of its preparation, feature typing or validation pipeline.
//! Distances in angstroms, angles in degrees. D-A 2.3–3.5 with D-H-A >= 130;
//! X-A 2.5–4 with C-X-A >= 150. Both require a covalent anchor.
//! Halogen contacts from 140 to below 150 degrees are uncertain and also
//! require a neutral donor and an X-A distance within the van der Waals sum.
//! Water bridges and near-coplanar base pairs require two hydrogen bonds.
//! Cys SG-SG 2.038 +/- 10% is evaluated before the three-hop covalent exclusion.
//! Reports include uncertain candidates. Filter by `Status::Accepted` for confirmed rules.
//! Detailed results also expose rejected site fits and uncertain bridges or
//! Watson–Crick pairs supported by missing-H candidates.
//! Charge uses explicit formal charge, common Asp/Glu/Lys/Arg site labels,
//! or reliable four-carbon single-bond topology for quaternary ammonium.
//! A compatible covalent O-H bond suppresses the default Asp/Glu side-chain charge.
//! Rings use standard residue names or explicit aromatic 5/6-cycles, not Kekule
//! perception. Missing bonds or incomplete masks may change chemical typing and
//! exclusions; retain complete residues and filter results for display afterwards.
//! Close, roughly parallel local ring faces and off-axis cation-pi contacts may
//! be reported as uncertain. These candidates do not change the accepted rules.
#![allow(clippy::many_single_char_names)] // Atom indices and Cartesian components.

use axmol_core::{
    AtomKey, BondKind, BondOrder, BondSource, CoordinateFrame, PositionAngstrom as Point,
    ResidueKey, Topology, TopologyId, TopologyRevision,
    geometry::{angle_degrees, cartesian_distance as distance},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

mod details;
mod groups;
mod metal;
pub use metal::{CoordinationGeometry, SiteFit};
pub mod features;
pub mod hydrogen;
mod rings;
pub use details::{
    DetailedReport, MissingHydrogen, SpatialClass, SpatialContact, calculate_detailed,
};
use rings::Ring;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    HydrogenBond,
    Hydrophobic,
    SaltBridge,
    ElectrostaticRepulsion,
    BaseStacking,
    MetalSite,
    PiStacking,
    CationPi,
    AnionPi,
    PiAlkyl,
    PiSigma,
    AlkylAlkyl,
    HalogenBond,
    WaterBridge,
    MetalCoordination,
    Disulfide,
    BasePair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Accepted,
    Uncertain,
    Rejected,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Interaction {
    pub kind: Kind,
    pub status: Status,
    /// Shared by a metal site and its coordination legs.
    pub site_fit: Option<SiteFit>,
    /// Donor first for directed contacts. Groups include all participating keys.
    pub participants: [Vec<AtomKey>; 2],
    /// H for hydrogen bonds and pi-sigma, water O for bridges, carbon for C-X-A.
    pub via: Option<AtomKey>,
    /// Heavy-atom or centroid separation; H-centroid for pi-sigma, outer atoms for bridges.
    pub distance_angstrom: f64,
    /// D-H-A, C-X-A, C-H-centroid, plane-normal or ion-axis angle.
    pub angle_degrees: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub topology_id: TopologyId,
    pub topology_revision: TopologyRevision,
    pub interactions: Vec<Interaction>,
}

impl Report {
    /// Query a completed frame without removing solvent, hydrogens or covalent paths.
    /// Either orientation matches. Any atom of a group qualifies, but `via` is not
    /// an endpoint. Duplicate and overlapping selections never duplicate an event.
    ///
    /// # Errors
    /// Rejects stale reports and keys outside the supplied topology.
    pub fn between<'a>(
        &'a self,
        top: &Topology,
        left: &[AtomKey],
        right: &[AtomKey],
    ) -> Result<impl Iterator<Item = &'a Interaction> + use<'a>, InteractionError> {
        if !self.is_compatible_with(top) {
            return Err(InteractionError::ReportTopologyMismatch);
        }
        let mut sides = HashMap::new();
        for (keys, bit) in [(left, 1_u8), (right, 2)] {
            for &key in keys {
                if top.atom(key).is_none() {
                    return Err(InteractionError::UnknownAtom(key));
                }
                *sides.entry(key).or_insert(0) |= bit;
            }
        }
        Ok(self.interactions.iter().filter(move |event| {
            let [first, second] = event.participants.each_ref().map(|group| {
                group
                    .iter()
                    .fold(0, |bits, key| bits | sides.get(key).copied().unwrap_or(0))
            });
            (first & 1 != 0 && second & 2 != 0) || (first & 2 != 0 && second & 1 != 0)
        }))
    }

    /// Checks the topology only. The caller must track frame and mask changes separately.
    #[must_use]
    pub fn is_compatible_with(&self, topology: &Topology) -> bool {
        self.topology_id == topology.identity() && self.topology_revision == topology.revision()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractionError {
    ReportTopologyMismatch,
    UnknownAtom(AtomKey),
    FrameTopologyMismatch,
    MaskLength { expected: usize, actual: usize },
    AmbiguousConformer(ResidueKey),
    Cancelled,
}
impl fmt::Display for InteractionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReportTopologyMismatch => {
                f.write_str("interaction report does not match topology")
            }
            Self::UnknownAtom(key) => write!(f, "selection atom {key} is outside the topology"),
            Self::FrameTopologyMismatch => f.write_str("interaction frame does not match topology"),
            Self::MaskLength { expected, actual } => {
                write!(f, "expected {expected} mask entries, got {actual}")
            }
            Self::AmbiguousConformer(r) => write!(f, "select one conformer for {r}"),
            Self::Cancelled => f.write_str("interaction calculation cancelled"),
        }
    }
}
impl std::error::Error for InteractionError {}

struct Site<'a> {
    key: AtomKey,
    res: ResidueKey,
    comp: &'a str,
    name: &'a str,
    z: u8,
    p: Point,
    charge: i8,
    formal: Option<i8>,
    neighbors: Vec<(usize, BondOrder)>,
}
impl Site<'_> {
    fn water(&self) -> bool {
        self.z == 8 && matches!(self.comp, "HOH" | "WAT" | "H2O" | "DOD")
    }
    fn base(&self) -> bool {
        matches!(
            self.comp,
            "A" | "G" | "C" | "U" | "T" | "DA" | "DG" | "DC" | "DT" | "DU"
        ) && matches!(
            self.name,
            "N1" | "N2" | "N3" | "N4" | "N6" | "N7" | "N9" | "O2" | "O4" | "O6"
        )
    }
    fn acceptor(&self, sites: &[Site<'_>]) -> bool {
        self.charge <= 0
            && match self.z {
                8 | 16 => true,
                7 => {
                    if self.name == "N" && crate::protein::is_protein_residue(self.comp) {
                        return false;
                    }
                    !matches!(
                        (self.comp, self.name),
                        ("ASN", "ND2") | ("GLN", "NE2") | ("TRP", "NE1") | ("ARG", "NE")
                    ) && !matches!(self.name,"N2"|"N4"|"N6"|"N9" if self.base())
                        && self.neighbors.len() < 4
                        && !self.neighbors.iter().any(|&(j, _)| {
                            sites[j].z == 1
                                || (sites[j].z == 6
                                    && sites[j]
                                        .neighbors
                                        .iter()
                                        .any(|&(k, o)| sites[k].z == 8 && o == BondOrder::Double))
                        })
                }
                _ => false,
            }
    }
    fn nonpolar(&self, sites: &[Site<'_>]) -> bool {
        self.z == 6
            && self.charge == 0
            && !(matches!(self.name, "C" | "CA") && crate::protein::is_protein_residue(self.comp))
            && !matches!(
                (self.comp, self.name),
                ("ASP" | "ASN", "CG") | ("GLU" | "GLN", "CD") | ("ARG", "CZ")
            )
            && self
                .neighbors
                .iter()
                .all(|&(i, _)| matches!(sites[i].z, 1 | 6 | 16))
    }
    fn alkyl(&self, sites: &[Site<'_>]) -> bool {
        if !self.nonpolar(sites)
            || self
                .neighbors
                .iter()
                .any(|&(i, _)| !matches!(sites[i].z, 1 | 6) || sites[i].charge != 0)
        {
            return false;
        }
        let standard = matches!(
            (self.comp, self.name),
            (
                "ALA"
                    | "VAL"
                    | "ILE"
                    | "LEU"
                    | "MET"
                    | "PHE"
                    | "TYR"
                    | "TRP"
                    | "HIS"
                    | "LYS"
                    | "ARG"
                    | "PRO"
                    | "GLN"
                    | "GLU"
                    | "ASP"
                    | "ASN",
                "CB"
            ) | ("VAL" | "ILE", "CG1" | "CG2")
                | ("LEU" | "ILE", "CD1")
                | ("LEU", "CD2")
                | ("MET", "CE")
                | ("LEU" | "MET" | "LYS" | "ARG" | "PRO", "CG")
                | ("LYS", "CD")
        );
        if standard {
            return self
                .neighbors
                .iter()
                .all(|&(_, order)| matches!(order, BondOrder::Unknown | BondOrder::Single));
        }
        !crate::protein::is_protein_residue(self.comp)
            && !self.neighbors.is_empty()
            && self.neighbors.iter().all(|&(_, o)| o == BondOrder::Single)
    }
    fn metal(&self) -> bool {
        matches!(self.z,3|4|11|12|19..=30|37..=48|55..=80)
    }
    fn cysteine(&self) -> bool {
        self.z == 16 && self.name == "SG" && matches!(self.comp, "CYS" | "CYX")
    }
}

fn check(flag: &AtomicBool) -> Result<(), InteractionError> {
    if flag.load(Ordering::Relaxed) {
        Err(InteractionError::Cancelled)
    } else {
        Ok(())
    }
}

fn carboxyl_oxygen(comp: &str, name: &str) -> bool {
    matches!(
        (comp, name),
        ("ASP", "OD1" | "OD2") | ("GLU", "OE1" | "OE2")
    )
}

fn sites<'a>(
    top: &'a Topology,
    frame: &CoordinateFrame,
    mask: Option<&[bool]>,
    flag: &AtomicBool,
) -> Result<Vec<Site<'a>>, InteractionError> {
    check(flag)?;
    if !frame.is_compatible_with(top) {
        return Err(InteractionError::FrameTopologyMismatch);
    }
    if let Some(m) = mask
        && m.len() != top.atom_count()
    {
        return Err(InteractionError::MaskLength {
            expected: top.atom_count(),
            actual: m.len(),
        });
    }
    let mut labels = HashMap::new();
    let mut slots = HashMap::new();
    let mut atoms = Vec::new();
    for (index, p) in frame.present_positions() {
        check(flag)?;
        if mask.is_some_and(|m| !m[index.get()]) {
            continue;
        }
        let Some(atom) = top.atom_by_index(index) else {
            continue;
        };
        let Some(z) = atom.element().atomic_number() else {
            continue;
        };
        let res = atom.residue();
        if let Some(label) = atom.alternate_location()
            && labels.insert(res, label).is_some_and(|old| old != label)
        {
            return Err(InteractionError::AmbiguousConformer(res));
        }
        let Some(residue) = top.residue(res) else {
            continue;
        };
        let comp = residue.name();
        let name = atom.name().trim();
        let charge = atom.formal_charge().unwrap_or(match (comp, name) {
            ("LYS", "NZ") | ("ARG", "NH1" | "NH2") => 1,
            _ => 0,
        });
        slots.insert(atom.key(), atoms.len());
        atoms.push(Site {
            formal: atom.formal_charge(),
            key: atom.key(),
            res,
            comp,
            name,
            z,
            p,
            charge,
            neighbors: vec![],
        });
    }
    connect_sites(top, &mut atoms, &slots, &labels, flag)?;
    Ok(atoms)
}

fn connect_sites(
    top: &Topology,
    atoms: &mut [Site<'_>],
    slots: &HashMap<AtomKey, usize>,
    labels: &HashMap<ResidueKey, &str>,
    flag: &AtomicBool,
) -> Result<(), InteractionError> {
    let mut protonated = BTreeSet::new();
    let mut ammonium = vec![Some(0_u8); atoms.len()];
    for bond in top.bonds() {
        check(flag)?;
        if bond.kind() != BondKind::Covalent {
            continue;
        }
        if let (Some(&i), Some(&j)) = (slots.get(&bond.atom_a()), slots.get(&bond.atom_b())) {
            atoms[i].neighbors.push((j, bond.order()));
            atoms[j].neighbors.push((i, bond.order()));
        }

        // Charge perception uses compatible topology even without positions.
        let (Some(a), Some(b)) = (top.atom(bond.atom_a()), top.atom(bond.atom_b())) else {
            continue;
        };
        // A masked or missing atom still contributes to valence in the active conformer.
        for (n, other) in [(a, b), (b, a)] {
            if n.formal_charge().is_none()
                && n.element().atomic_number() == Some(7)
                && let Some(&i) = slots.get(&n.key())
                && other
                    .alternate_location()
                    .is_none_or(|alt| labels.get(&other.residue()) == Some(&alt))
            {
                if other.residue() == n.residue()
                    && other.element().atomic_number() == Some(6)
                    && bond.order() == BondOrder::Single
                    && bond.source() != BondSource::GeometryInferred
                {
                    ammonium[i] = ammonium[i].map(|count| count.saturating_add(1));
                } else {
                    ammonium[i] = None;
                }
            }
        }
        let (oxygen, hydrogen) = match (a.element().atomic_number(), b.element().atomic_number()) {
            (Some(8), Some(1)) => (a, b),
            (Some(1), Some(8)) => (b, a),
            _ => continue,
        };
        let res = oxygen.residue();
        if res == hydrogen.residue()
            && [oxygen, hydrogen].iter().all(|atom| {
                atom.alternate_location()
                    .is_none_or(|alt| labels.get(&res) == Some(&alt))
            })
            && top
                .residue(res)
                .is_some_and(|r| carboxyl_oxygen(r.name(), oxygen.name().trim()))
        {
            protonated.insert(res);
        }
    }
    for (atom, carbon_bonds) in atoms.iter_mut().zip(ammonium) {
        if carbon_bonds == Some(4) {
            atom.charge = 1;
        } else if atom.formal.is_none()
            && atom.z == 8
            && carboxyl_oxygen(atom.comp, atom.name)
            && !protonated.contains(&atom.res)
        {
            atom.charge = -1;
        }
    }
    Ok(())
}

// Insert after visiting so each pair appears only once.
fn pairs(
    points: impl Iterator<Item = Point>,
    cutoff: f64,
    flag: &AtomicBool,
    mut visit: impl FnMut(usize, usize, f64),
) -> Result<(), InteractionError> {
    let mut grid: HashMap<[i64; 3], Vec<(usize, Point)>> = HashMap::new();
    for (i, p) in points.enumerate() {
        check(flag)?;
        #[allow(clippy::cast_possible_truncation)]
        let cell = p.map(|x| {
            ((x / details::CONTACT_LIMIT).floor() as i64).clamp(i64::MIN + 1, i64::MAX - 1)
        });
        let [x, y, z] = cell;
        for a in x - 1..=x + 1 {
            for b in y - 1..=y + 1 {
                for c in z - 1..=z + 1 {
                    if let Some(bucket) = grid.get(&[a, b, c]) {
                        for &(j, q) in bucket {
                            let d = distance(p, q);
                            if d <= cutoff {
                                visit(j, i, d);
                            }
                        }
                    }
                }
            }
        }
        grid.entry(cell).or_default().push((i, p));
    }
    Ok(())
}

fn linked(s: &[Site<'_>], i: usize, j: usize, hops: u8) -> bool {
    s[i].neighbors
        .iter()
        .any(|&(k, _)| k == j || (hops > 1 && linked(s, k, j, hops - 1)))
}

fn directed(s: &[Site<'_>], i: usize, j: usize, d: f64, out: &mut Vec<Interaction>) {
    let (a, b) = (&s[i], &s[j]);
    if !b.acceptor(s) {
        return;
    }
    let (kind, anchor, minimum) = match a.z {
        7 | 8 | 16 if (2.3..=3.5).contains(&d) && a.charge >= 0 => (Kind::HydrogenBond, 1, 130.),
        17 | 35 | 53 if (2.5..=4.).contains(&d) => (Kind::HalogenBond, 6, 140.),
        _ => return,
    };
    let best = a
        .neighbors
        .iter()
        .filter_map(|&(k, _)| {
            let x = &s[k];
            if x.z != anchor {
                return None;
            }
            let points = if anchor == 1 {
                [a.p, x.p, b.p]
            } else {
                [x.p, a.p, b.p]
            };
            let angle = angle_degrees(points).ok()?;
            (angle >= minimum).then_some((angle, x.key))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((angle, key)) = best {
        let status = if kind == Kind::HalogenBond && angle < 150. {
            let (Some(x), Some(y)) = (
                crate::elements::vdw_radius(a.z),
                crate::elements::vdw_radius(b.z),
            ) else {
                return;
            };
            if a.charge != 0 || d > f64::from(x) + f64::from(y) {
                return;
            }
            Status::Uncertain
        } else {
            Status::Accepted
        };
        out.push(Interaction {
            status,
            via: Some(key),
            angle_degrees: Some(angle),
            ..contact(kind, a, b, d)
        });
    }
}

fn contact(kind: Kind, a: &Site<'_>, b: &Site<'_>, d: f64) -> Interaction {
    Interaction {
        status: Status::Accepted,
        site_fit: None,
        kind,
        participants: [vec![a.key], vec![b.key]],
        via: None,
        distance_angstrom: d,
        angle_degrees: None,
    }
}

fn atomic(
    s: &[Site<'_>],
    i: usize,
    j: usize,
    d: f64,
    out: &mut Vec<Interaction>,
    extra: Option<&mut details::Details>,
) {
    let (a, b) = (&s[i], &s[j]);
    if a.res == b.res || a.z == 1 || b.z == 1 {
        return;
    }
    if a.cysteine() && b.cysteine() && d <= 2.5 {
        let mut event = contact(Kind::Disulfide, a, b, d);
        if d < 1.8342 {
            event.status = Status::Rejected;
        } else if d > 2.2418 {
            event.status = Status::Uncertain;
        }
        let accepted = event.status == Status::Accepted;
        out.push(event);
        if accepted {
            return;
        }
    }
    if linked(s, i, j, 3) {
        return;
    }
    if let Some(details) = extra {
        details.record(s, i, j, d);
    }
    if d > 5.5 {
        return;
    }
    if groups::clash(a, b) {
        return;
    }
    if d <= 4. && a.nonpolar(s) && b.nonpolar(s) {
        out.push(contact(Kind::Hydrophobic, a, b, d));
    }
    directed(s, i, j, d, out);
    directed(s, j, i, d, out);
}

fn motifs(
    s: &[Site<'_>],
    rings: &[Ring],
    out: &mut Vec<Interaction>,
    extra: Option<&mut details::Details>,
) {
    let ids: HashMap<_, _> = s.iter().enumerate().map(|(i, a)| (a.key, i)).collect();
    let mut waters: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    let mut bases: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    let mut canonical: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for event in out.iter().filter(|e| e.kind == Kind::HydrogenBond) {
        let [i, j] = event.participants.each_ref().map(|p| ids[&p[0]]);
        for (a, b) in [(i, j), (j, i)] {
            if s[a].water() && !s[b].water() {
                waters.entry(a).or_default().insert(b);
            }
            if s[a].base() && s[b].base() && s[a].res < s[b].res {
                bases
                    .entry((s[a].res, s[b].res))
                    .or_default()
                    .insert((a, b));
            }
        }
        if extra.is_some() && watson_crick(&s[i], &s[j]) {
            let (a, b) = ordered_base_atoms(s, i, j);
            canonical
                .entry((s[a].res, s[b].res))
                .or_default()
                .insert((a, b));
        }
    }
    let mut pending = BTreeSet::new();
    if let Some(details) = extra.as_ref() {
        for leg in &details.missing_hydrogens {
            let (i, j) = (ids[&leg.donor], ids[&leg.acceptor]);
            if watson_crick(&s[i], &s[j]) {
                let (a, b) = ordered_base_atoms(s, i, j);
                canonical
                    .entry((s[a].res, s[b].res))
                    .or_default()
                    .insert((a, b));
            }
            for (w, p) in [(i, j), (j, i)] {
                if s[w].water() && !s[p].water() && waters.entry(w).or_default().insert(p) {
                    pending.insert((w, p));
                }
            }
        }
    }
    let mut decisions = extra.map(|details| &mut details.decisions);
    for (w, partners) in waters {
        for &i in &partners {
            for &j in partners.range((i + 1)..) {
                let (a, b) = (&s[i], &s[j]);
                if a.res != b.res {
                    let mut bridge = Interaction {
                        via: Some(s[w].key),
                        ..contact(Kind::WaterBridge, a, b, distance(a.p, b.p))
                    };
                    if pending.contains(&(w, i)) || pending.contains(&(w, j)) {
                        bridge.status = Status::Uncertain;
                        if let Some(records) = &mut decisions {
                            records.push(bridge);
                        }
                    } else {
                        out.push(bridge);
                    }
                }
            }
        }
    }
    let planes: HashMap<_, _> = rings
        .iter()
        .filter(|r| r.members.len() >= 6)
        .map(|r| (s[r.members[0]].res, r))
        .collect();
    for (&(a, b), edges) in &bases {
        if edges.len() >= 2
            && let (Some(first), Some(second)) = (planes.get(&a), planes.get(&b))
            && let Some(event) = first.pair(second, s, true)
        {
            out.push(event);
            canonical.remove(&(a, b));
        }
    }
    if let Some(records) = decisions {
        for ((a, b), edges) in canonical {
            if edges.len() >= 2
                && let (Some(first), Some(second)) = (planes.get(&a), planes.get(&b))
                && let Some(mut event) = first.pair(second, s, true)
            {
                event.status = Status::Uncertain;
                records.push(event);
            }
        }
    }
}

fn ordered_base_atoms(s: &[Site<'_>], i: usize, j: usize) -> (usize, usize) {
    if s[i].res < s[j].res { (i, j) } else { (j, i) }
}

fn watson_crick(donor: &Site<'_>, acceptor: &Site<'_>) -> bool {
    matches!(
        (donor.comp, donor.name, acceptor.comp, acceptor.name),
        ("DA" | "A", "N6", "DT" | "T" | "DU" | "U", "O4")
            | ("DT" | "T" | "DU" | "U", "N3", "DA" | "A", "N1")
            | ("DG" | "G", "N1", "DC" | "C", "N3")
            | ("DG" | "G", "N2", "DC" | "C", "O2")
            | ("DC" | "C", "N4", "DG" | "G", "O6")
    )
}

/// Return inter-residue candidates. Include all participating atoms (also H and water)
/// in the optional topology-slot mask. Recalculate after frame or mask changes.
///
/// # Errors
/// Rejects incompatible frames, wrong mask lengths, mixed conformers and cancellation.
pub fn calculate(
    top: &Topology,
    frame: &CoordinateFrame,
    included: Option<&[bool]>,
    cancelled: &AtomicBool,
) -> Result<Report, InteractionError> {
    analyze(top, frame, included, cancelled, None)
}

fn analyze(
    top: &Topology,
    frame: &CoordinateFrame,
    included: Option<&[bool]>,
    cancelled: &AtomicBool,
    mut extra: Option<&mut details::Details>,
) -> Result<Report, InteractionError> {
    let s = sites(top, frame, included, cancelled)?;
    let rings = rings::find(&s, cancelled)?;
    let mut aromatic = vec![false; s.len()];
    for &i in rings.iter().flat_map(|r| &r.members) {
        aromatic[i] = true;
    }
    let mut interactions = Vec::new();
    let mut stacked = BTreeSet::new();
    let cutoff = if extra.is_some() {
        details::CONTACT_LIMIT
    } else {
        6.
    };
    pairs(
        s.iter().map(|a| a.p).chain(rings.iter().map(|r| r.center)),
        cutoff,
        cancelled,
        |i, j, d| {
            if j >= s.len() && (d == 0. || d > 6.) {
                return;
            }
            if j < s.len() {
                atomic(&s, i, j, d, &mut interactions, extra.as_deref_mut());
            } else if i < s.len() {
                if !aromatic[i] {
                    rings[j - s.len()].atom(&s, i, d, &mut interactions);
                }
            } else if let Some(event) = rings[i - s.len()].pair(&rings[j - s.len()], &s, false) {
                stacked.insert((i - s.len(), j - s.len()));
                interactions.push(event);
            }
        },
    )?;
    groups::detect(&s, &rings, &mut interactions, cancelled)?;
    rings::weak_stacking(&s, &rings, &stacked, &mut interactions, cancelled)?;
    metal::detect(&s, &mut interactions, cancelled)?;
    motifs(&s, &rings, &mut interactions, extra.as_deref_mut());
    interactions.retain(|event| {
        if event.status != Status::Rejected {
            return true;
        }
        if let Some(details) = extra.as_deref_mut() {
            details.decisions.push(event.clone());
        }
        false
    });
    check(cancelled)?;
    Ok(Report {
        topology_id: top.identity(),
        topology_revision: top.revision(),
        interactions,
    })
}
