// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Distributed worker protocol, controller, and solve dispatch for fnec-rust.
//!
//! See `docs/distributed-execution-design.md` for the full design spec.

pub mod capability;
pub mod controller;
pub mod hosts;
pub mod pipe;
pub mod pool;
pub mod protocol;
pub mod solve;
pub mod ssh_worker;
pub mod worker;

#[cfg(test)]
#[path = "../../nec_solver/tests/support/unsplit_runs.rs"]
mod unsplit_runs;

pub use capability::{Capability, CapabilityCache};
pub use controller::{DispatchError, LocalWorkerHandle};
pub use hosts::{HostEntry, HostsConfig, HostsConfigError};
pub use pool::{DispatchOutcome, WorkerPool};
pub use protocol::{
    same_frequency, ErrorCode, Impedance, TaskMessage, TaskResult, WorkerSolverConfig, MESH,
};
pub use ssh_worker::{connect_all, SshWorkerHandle};
pub use worker::{run_worker_stdio, WorkerStreamError};

/// Encode a NEC deck string as base64 for inclusion in a [`TaskMessage`].
pub fn encode_deck(deck: &str) -> String {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    STANDARD.encode(deck.as_bytes())
}
