use axmol_core::{AtomKey, ChainKey, ResidueKey, Topology};
use serde::{Deserialize, Serialize};

use crate::{AxmolApp, object_panel::ScenePatch, object_tree::NodeId};

pub(crate) const OFFSET_LIMIT: f32 = 32_768.0;

pub(crate) fn valid_offset(offset: [f32; 2]) -> bool {
    offset.into_iter().all(|value| value.abs() <= OFFSET_LIMIT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum LabelSite {
    Atom(AtomKey),
    Residue(ResidueKey),
    Chain(ChainKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LabelTarget {
    pub source: NodeId,
    pub member: Option<(usize, bool, LabelSite)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LabelKind {
    Name,
    Atom,
    Residue,
    Chain,
    SelectionAtom,
    SelectionResidue,
    SelectionChain,
}

impl LabelKind {
    const ALL: [(Self, &'static str); 7] = [
        (Self::Name, "name"),
        (Self::Atom, "atom"),
        (Self::Residue, "residue"),
        (Self::Chain, "chain"),
        (Self::SelectionAtom, "selection-atom"),
        (Self::SelectionResidue, "selection-residue"),
        (Self::SelectionChain, "selection-chain"),
    ];

    fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find_map(|(kind, name)| (word == name).then_some(kind))
    }

    pub(crate) fn resolve(self, topology: &Topology, slot: usize) -> Option<(bool, LabelSite)> {
        Some(match self {
            Self::Name => return None,
            Self::Atom | Self::SelectionAtom => (
                self == Self::SelectionAtom,
                LabelSite::Atom(topology.atoms().get(slot)?.key()),
            ),
            Self::Residue | Self::SelectionResidue => (
                self == Self::SelectionResidue,
                LabelSite::Residue(topology.residues().get(slot)?.key()),
            ),
            Self::Chain | Self::SelectionChain => (
                self == Self::SelectionChain,
                LabelSite::Chain(topology.chains().get(slot)?.key()),
            ),
        })
    }
}

impl LabelTarget {
    pub(crate) fn kind(self) -> LabelKind {
        match self.member {
            None => LabelKind::Name,
            Some((_, false, LabelSite::Atom(_))) => LabelKind::Atom,
            Some((_, false, LabelSite::Residue(_))) => LabelKind::Residue,
            Some((_, false, LabelSite::Chain(_))) => LabelKind::Chain,
            Some((_, true, LabelSite::Atom(_))) => LabelKind::SelectionAtom,
            Some((_, true, LabelSite::Residue(_))) => LabelKind::SelectionResidue,
            Some((_, true, LabelSite::Chain(_))) => LabelKind::SelectionChain,
        }
    }

    pub(crate) fn slot(site: LabelSite) -> usize {
        let ordinal = match site {
            LabelSite::Atom(key) => key.get(),
            LabelSite::Residue(key) => key.get(),
            LabelSite::Chain(key) => key.get(),
        };
        ordinal as usize - 1
    }
}

#[derive(Clone, Copy)]
pub(crate) struct LabelMove {
    source: NodeId,
    member: Option<(usize, usize)>,
    kind: LabelKind,
    offset: [f32; 2],
}

impl LabelMove {
    const USAGE: &str =
        "usage: label move #SOURCE name X Y or label move #SOURCE:RECORD:INDEX KIND X Y";

    pub(crate) fn new(target: LabelTarget, offset: [f32; 2]) -> Self {
        Self {
            source: target.source,
            member: target
                .member
                .map(|(record, _, site)| (record, LabelTarget::slot(site))),
            kind: target.kind(),
            offset,
        }
    }

    pub(crate) fn parse(arguments: &str) -> Result<Self, String> {
        let words: Vec<_> = arguments.split_whitespace().collect();
        let [target, kind, x, y] = words.as_slice() else {
            return Err(Self::USAGE.into());
        };
        let parse = || {
            let kind = LabelKind::parse(kind)?;
            let target = target.strip_prefix('#')?;
            let (source, member) = if kind == LabelKind::Name {
                (target.parse().ok()?, None)
            } else {
                let (source, rest) = target.split_once(':')?;
                let (record, slot) = rest.split_once(':')?;
                (
                    source.parse().ok()?,
                    Some((
                        record.parse::<usize>().ok()?.checked_sub(1)?,
                        slot.parse().ok()?,
                    )),
                )
            };
            let offset = [x.parse().ok()?, y.parse().ok()?];
            valid_offset(offset).then_some(Self {
                source,
                member,
                kind,
                offset,
            })
        };
        parse().ok_or_else(|| Self::USAGE.into())
    }

    pub(crate) fn console_text(self) -> String {
        let [x, y] = self.offset;
        let kind = self.kind.name();
        let source = self.source;
        match self.member {
            None => format!("label move #{source} {kind} {x} {y}"),
            Some((record, slot)) => {
                format!("label move #{source}:{}:{slot} {kind} {x} {y}", record + 1)
            }
        }
    }

    pub(crate) fn execute(self, app: &mut AxmolApp) -> Result<(), String> {
        let (file, _) = app
            .displayed_objects()
            .find(|(file, _)| file.node == self.source)
            .ok_or_else(|| format!("unknown label source #{}", self.source))?;
        let member = if let Some((record, slot)) = self.member {
            let topology = file
                .result
                .structures()
                .get(record)
                .ok_or("unknown label record")?
                .topology();
            let (selection, site) = self
                .kind
                .resolve(topology, slot)
                .ok_or("unknown label member")?;
            Some((record, selection, site))
        } else {
            None
        };
        let target = LabelTarget {
            source: self.source,
            member,
        };
        let next = self
            .offset
            .into_iter()
            .any(|value| value != 0.0)
            .then_some(self.offset);
        let previous = app.saved_selection.exchange_label_offset(target, next);
        if previous != next {
            app.record_scene_patch(ScenePatch::label_offset(target, previous));
        }
        Ok(())
    }
}
