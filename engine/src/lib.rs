//! LittleCircuit engine: circuit model, extraction, 4-value event-driven
//! simulation, logic analyzer, analysis, export and the LCT1 project format.
//!
//! * `no_std`, no allocation, no recursion, no `unsafe`, no dependencies.
//! * Every table has a fixed capacity; running out is reported, never a panic.
//! * All large types are all-zero when created by `new()`, so the XAP can keep
//!   them in `.bss`.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod analyzer;
pub mod check;
pub mod circuit;
pub mod edit;
pub mod export;
pub mod format;
pub mod kind;
pub mod logic;
pub mod sim;
pub mod truth;

pub use circuit::{Circuit, Comp, Wire};
pub use kind::Kind;
pub use logic::Bits;
pub use sim::Sim;
