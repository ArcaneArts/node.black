//! Plays the part of the node.black core, in memory, to test a driver.
//!
//! [`problems`] is the test every driver has to pass. [`Rig`] is one node to
//! try things on by hand.

mod conformance;
mod rig;
mod wire;

pub use conformance::{Sample, problems};
pub use rig::Rig;
