//! God Field simulator, heuristic policy and search. No network or I/O here;
//! the Python package owns the live client and calls `decide` via pyo3.
pub mod arena;
pub mod belief;
pub mod cards;
pub mod game;
pub mod learned;
pub mod policy;
pub mod rng;
pub mod search;
pub mod select;
pub mod value;
pub mod wire;
#[cfg(feature = "python")]
mod py;
