// SPDX-License-Identifier: Apache-2.0

//! How the Quint specifications spread over the shards of `quint-verify.yml`.
//!
//! [`allocate`] assigns every item to one shard, [`shard_balance`] judges the split from its weights, and
//! [`gate_accepts`] decides whether the result of the shards counts. Nothing here reads files or runs processes.
//! `tools/lean/tooling/QuintShards` proves the functions that work without an allocator.
#![no_std]

extern crate alloc;

mod lpt;
pub mod shard_balance;
mod shard_count;

pub use lpt::{allocate, lightest};
pub use shard_count::{gate_accepts, ShardCount};
