#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! Structural analysis over immutable molecular topology and coordinates.

pub mod dssp;
#[doc(hidden)]
pub mod elements;
pub use interactions::{features, hydrogen};
pub mod interactions;
#[doc(hidden)]
pub mod protein;
pub mod sasa;
