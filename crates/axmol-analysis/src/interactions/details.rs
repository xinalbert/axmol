use super::{
    AtomKey, AtomicBool, CoordinateFrame, InteractionError, Report, Site, Topology, analyze,
};
use crate::elements::vdw_radius;

pub(super) const CONTACT_LIMIT: f64 = 8.;

/// Exclusive spatial classes. Chemical interactions may overlap these classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpatialClass {
    Clash,
    VanDerWaals,
    Proximal,
    MetalProximal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpatialContact {
    pub atoms: [AtomKey; 2],
    pub distance_angstrom: f64,
    /// Distance divided by the sum of the two `AXMol` van der Waals radii.
    pub vdw_ratio: f64,
    pub class: SpatialClass,
}

/// A plausible donor lacks a bonded hydrogen position. No angle was evaluated.
#[derive(Debug, Clone, PartialEq)]
pub struct MissingHydrogen {
    pub donor: AtomKey,
    pub acceptor: AtomKey,
    pub distance_angstrom: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetailedReport {
    /// Supplemental rejected site/disulfide candidates and uncertain missing-H
    /// bridge or Watson–Crick base-pair candidates.
    pub decisions: Vec<super::Interaction>,
    pub report: Report,
    pub contacts: Vec<SpatialContact>,
    pub missing_hydrogens: Vec<MissingHydrogen>,
}

#[derive(Default)]
pub(super) struct Details {
    pub(super) decisions: Vec<super::Interaction>,
    contacts: Vec<SpatialContact>,
    pub(super) missing_hydrogens: Vec<MissingHydrogen>,
}

pub(super) fn potential_donor(a: &Site<'_>, sites: &[Site<'_>]) -> bool {
    if a.charge < 0 || a.neighbors.iter().any(|&(i, _)| sites[i].z == 1) {
        return false;
    }
    a.water()
        || matches!(
            (a.comp, a.name, a.z),
            ("SER", "OG", 8)
                | ("THR", "OG1", 8)
                | ("TYR", "OH", 8)
                | ("CYS", "SG", 16)
                | ("LYS", "NZ", 7)
                | ("ARG", "NH1" | "NH2" | "NE", 7)
                | ("TRP", "NE1", 7)
                | ("GLN", "NE2", 7)
                | ("ASN", "ND2", 7)
                | ("HIS", "NE2" | "ND1", 7)
                | ("DA" | "A", "N6", 7)
                | ("DG" | "G", "N1" | "N2", 7)
                | ("C" | "DC", "N4", 7)
                | ("U" | "T" | "DT" | "DU", "N3", 7)
        )
        || (a.z == 7
            && a.name == "N"
            && a.comp != "PRO"
            && crate::protein::is_protein_residue(a.comp))
}

impl Details {
    pub(super) fn record(&mut self, sites: &[Site<'_>], i: usize, j: usize, d: f64) {
        let (a, b) = (&sites[i], &sites[j]);
        let (Some(ra), Some(rb)) = (vdw_radius(a.z), vdw_radius(b.z)) else {
            return;
        };
        let ratio = d / (f64::from(ra) + f64::from(rb));
        let class = if a.metal() || b.metal() {
            SpatialClass::MetalProximal
        } else if ratio < 0.75 {
            SpatialClass::Clash
        } else if ratio <= 1.05 {
            SpatialClass::VanDerWaals
        } else {
            SpatialClass::Proximal
        };
        self.contacts.push(SpatialContact {
            atoms: [a.key, b.key],
            distance_angstrom: d,
            vdw_ratio: ratio,
            class,
        });
        if (2.3..=3.5).contains(&d) {
            for (donor, acceptor) in [(a, b), (b, a)] {
                if potential_donor(donor, sites) && acceptor.acceptor(sites) {
                    self.missing_hydrogens.push(MissingHydrogen {
                        donor: donor.key,
                        acceptor: acceptor.key,
                        distance_angstrom: d,
                    });
                }
            }
        }
    }
}

/// Collect inter-residue heavy atom contacts through 8 Å, excluding up to three
/// covalent hops and disulfides. Metals take precedence, otherwise ratio < 0.75
/// is a clash and ratios through 1.05 are van der Waals contacts.
/// Missing-H notices cover common protein, nucleic acid and water donor sites.
/// Missing-H legs can support uncertain bridges and Watson–Crick base pairs in `decisions`.
///
/// # Errors
/// Same frame, conformer, mask and cancellation checks as [`super::calculate`].
pub fn calculate_detailed(
    top: &Topology,
    frame: &CoordinateFrame,
    included: Option<&[bool]>,
    cancelled: &AtomicBool,
) -> Result<DetailedReport, InteractionError> {
    let mut details = Details::default();
    let report = analyze(top, frame, included, cancelled, Some(&mut details))?;
    Ok(DetailedReport {
        decisions: details.decisions,
        report,
        contacts: details.contacts,
        missing_hydrogens: details.missing_hydrogens,
    })
}
