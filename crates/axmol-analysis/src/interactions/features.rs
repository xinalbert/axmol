//! Chemical site labels shared with single-frame interaction detection.
use super::{
    AtomKey, AtomicBool, CoordinateFrame, InteractionError, Topology, TopologyId, TopologyRevision,
    check, details, rings, sites,
};

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // Independent chemical properties may overlap.
pub struct AtomFeatures {
    pub atom: AtomKey,
    pub donor: bool,
    pub donor_missing_hydrogen: bool,
    pub acceptor: bool,
    /// Per-site sign from formal charge, residue labels or covalent topology.
    /// Do not sum over a group.
    pub charge_sign: i8,
    pub hydrophobic: bool,
    pub alkyl: bool,
    pub metal: bool,
    pub water: bool,
    pub halogen_donor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupKind {
    Charge { sign: i8, explicit: bool },
    Alkyl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureGroup {
    pub kind: GroupKind,
    pub atoms: Vec<AtomKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Features {
    pub topology_id: TopologyId,
    pub topology_revision: TopologyRevision,
    pub atoms: Vec<AtomFeatures>,
    pub groups: Vec<FeatureGroup>,
    /// Fused cycles are represented by the union of their atoms.
    pub aromatic_rings: Vec<Vec<AtomKey>>,
}

/// Labels present atoms with known elements and finds planar aromatic cycles.
///
/// # Errors
/// Rejects incompatible frames, mixed conformers, mask length errors and cancellation.
pub fn perceive(
    top: &Topology,
    frame: &CoordinateFrame,
    included: Option<&[bool]>,
    cancelled: &AtomicBool,
) -> Result<Features, InteractionError> {
    let s = sites(top, frame, included, cancelled)?;
    let systems = rings::find(&s, cancelled)?;
    let groups = super::groups::perceive(&s, &systems);
    let aromatic_rings = systems
        .into_iter()
        .map(|r| r.members.iter().map(|&i| s[i].key).collect())
        .collect();
    let mut atoms = Vec::with_capacity(s.len());
    for a in &s {
        check(cancelled)?;
        let bonded = |z| a.neighbors.iter().any(|&(i, _)| s[i].z == z);
        atoms.push(AtomFeatures {
            atom: a.key,
            donor: matches!(a.z, 7 | 8 | 16) && a.charge >= 0 && bonded(1),
            donor_missing_hydrogen: details::potential_donor(a, &s),
            acceptor: a.acceptor(&s),
            charge_sign: a.charge.signum(),
            hydrophobic: a.nonpolar(&s),
            alkyl: a.alkyl(&s),
            metal: a.metal(),
            water: a.water(),
            halogen_donor: matches!(a.z, 17 | 35 | 53) && bonded(6),
        });
    }
    Ok(Features {
        groups,
        topology_id: top.identity(),
        topology_revision: top.revision(),
        atoms,
        aromatic_rings,
    })
}
