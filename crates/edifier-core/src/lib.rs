//! Shared by `edifierd`, `edifctl` and the GUI:
//! - [`Speaker`]: the last known state, updated from typed replies;
//! - [`Change`]: what a user asks for, planned into protocol [`Command`]s;
//! - [`ipc`]: the JSON-lines protocol on the daemon's Unix socket, with a blocking client.
//!
//! The daemon owns the only BLE link (the speaker accepts one at a time); every other program
//! goes through it.

pub mod change;
pub mod i18n;
pub mod ipc;
pub mod state;
pub mod text;

pub use change::{Change, PlanError};
pub use edifier_proto as proto;
pub use edifier_proto::Command;
pub use state::{AutoOff, Link, Snapshot, Speaker};
