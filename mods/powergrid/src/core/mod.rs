// Vendored `powergrid-core` solver, MIT, see `solver.rs` for the full notice.
//
// `allow(dead_code)`: this is a trimmed copy of a public crate. A few solver
// items (the current-source branch, the g_min setter) are kept so the algorithm
// stays identical to the reference but are not reachable from the bridge. The
// authoritative copy with its own tests is `crates/powergrid-core`.
#![allow(dead_code)]

mod solver;

pub(crate) use solver::{BranchId, Circuit, CircuitError, MAX_NODES, NodeId};
