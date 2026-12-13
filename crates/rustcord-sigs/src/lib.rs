//! Locating Phoenix code by structure rather than fixed addresses.
//!
//! Phoenix ships stripped: no exports, no PDB. Every hook target is found from
//! string literals, their references and the call graph, and must be found
//! again on each build. This crate owns that search; the loader only applies
//! what it reports.

pub mod error;
pub mod image;
pub mod index;
pub mod locate;
pub mod resolve;

pub use error::{Error, Result};
pub use image::{Func, Image};
pub use index::Index;
pub use resolve::resolve;
