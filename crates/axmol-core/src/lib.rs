#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Stable molecular topology and coordinate-frame types for `AXMol`.
//!
//! This crate deliberately contains no parser, GUI, renderer, or GPU type.
//! Import crates normalize file data into [`Topology`] and [`CoordinateFrame`];
//! later layers derive selections and render packets from those immutable values.

mod bond_graph;
mod frame;
pub mod geometry;
mod identity;
mod topology;
mod unit_cell;

pub use bond_graph::BondGraph;
pub use frame::{
    Angstrom, AtomMask, AtomMaskError, BoundsAngstrom, CoordinateAxis, CoordinateFrame,
    CoordinateFrameError, FrameProperties, FramePropertiesError, PositionAngstrom,
};
pub use identity::{AtomIndex, AtomKey, ChainKey, ResidueKey, TopologyId, TopologyRevision};
pub use topology::{
    Atom, AtomSpec, Bond, BondKind, BondOrder, BondSource, BondSpec, Chain, ChainSpec, Element,
    ElementError, Residue, ResidueNumber, ResidueSpec, SourceAtomIdentifiers, Topology,
    TopologyBuildError, TopologyBuilder,
};
pub use unit_cell::{UnitCell, UnitCellError};
