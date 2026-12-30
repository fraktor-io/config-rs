// SPDX-License-Identifier: Apache-2.0

//! The Lean 4 proofs about the Rust code that Charon and Aeneas translate.

pub mod aeneas_release;
mod axioms;
mod isolation;
mod pipeline;
mod target;

pub use isolation::check as check_isolation;
pub use pipeline::{build, diff, extract, install_charon_toolchain, sync_generated, verify_axioms};

const LEAN_DIR: &str = "tools/lean";
/// The directories of `tools/lean` that hold proofs: about the library crates, and about the repository automation.
const SOURCE_DIRS: [&str; 2] = ["product", "tooling"];
const TARGETS_DIR: &str = "tools/lean/targets";
