#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Application-owned molecular scene and scene-dependent selection evaluation.
//!
//! The library owns object and instance identity, frame-aware selections,
//! and named queries. Build with `--no-default-features` for headless use.

pub mod commands;
mod document;
pub mod elements;
pub mod residue_class;
pub mod smooth;

pub use axmol_core::geometry::cartesian_distance;
pub use axmol_select as select;

#[cfg(feature = "offscreen")]
#[doc(hidden)]
pub mod gpu;
#[doc(hidden)]
pub mod jobs;
#[doc(hidden)]
pub mod raster;
#[doc(hidden)]
pub mod render_data;
#[doc(hidden)]
pub mod representation;
#[doc(hidden)]
pub mod scalar_color;
#[doc(hidden)]
pub mod scene;
#[doc(hidden)]
pub mod surface;

pub use document::{
    DistanceMode, Document, DocumentError, InstanceKey, InstanceTransform, MolecularObject,
    ObjectKey, SceneAtomRef, SceneAtomSet, SceneRevision,
};
