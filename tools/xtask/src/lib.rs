// SPDX-License-Identifier: Apache-2.0

//! Repository automation for `fraktor-io/config-rs`: packaging and source checks, the release gate,
//! crates.io publishing, and the Quint and Lean checks.

pub mod cargo_files;
pub mod cli;
pub mod command;
pub mod crates_io;
pub mod digest;
pub mod error;
pub mod files;
pub mod git;
pub mod http;
pub mod lean;
pub mod packaging;
pub mod process;
pub mod quint;
pub mod quint_shards;
pub mod release_gate;
pub mod release_notes;
pub mod source_text;
pub mod syn_check;
pub mod version;
pub mod workspace;
