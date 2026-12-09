//! Sunstill's simulation: fixed-point, integer-only, one step per 1/60 s from the
//! inputs. The same state and inputs give the same next state on every machine.
//! No floats, no clocks, no threads and no hash maps (iteration order), so a
//! checksum of the state can be compared between peers.

pub mod fx;
pub mod net;
pub mod rollback;
pub mod world;

pub use fx::Fx;
pub use rollback::Rollback;
pub use world::{Behavior, Decision, Input, Native, Sim, MAX_PLAYERS};
