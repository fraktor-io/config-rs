// SPDX-License-Identifier: Apache-2.0

//! The Quint specifications and their replays, spread over the shards of `quint-verify.yml`.
//!
//! `quint-shards-domain` decides the split. This module reads the registrations, checks that the split loses and
//! repeats nothing, and runs one shard of it.

mod report;
mod run;
mod split;

use quint_shards_domain::ShardCount;

use crate::error::{Error, Result};

pub use report::{report, Report};
pub use run::{run, ShardId};
pub use split::verify_partition;

/// Reads a number that is written without a sign or leading zeros, as the workflow writes it.
fn parse_number(text: &str) -> Option<u64> {
  text.parse().ok().filter(|number: &u64| number.to_string() == text)
}

pub fn parse_count(text: &str) -> Result<ShardCount> {
  let count = parse_number(text).and_then(ShardCount::of);
  count.ok_or_else(|| Error::new(format!("the shard count is `{text}`, but only 1, 2, 4, 8, and 16 are allowed")))
}

pub fn parse_positive(name: &str, text: &str) -> Result<u64> {
  let number = parse_number(text).filter(|&number| number > 0);
  number.ok_or_else(|| Error::new(format!("--{name} is `{text}`, but it must be a positive whole number")))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_the_allowed_counts_are_read() {
    for count in ShardCount::ALL {
      assert_eq!(parse_count(&count.number().to_string()).unwrap(), count);
    }
    for bad in ["0", "3", "5", "32", "abc", "", " 1", "+1", "01", "-1", "1.0", "18446744073709551617"] {
      assert!(parse_count(bad).is_err(), "{bad:?}");
    }
  }

  #[test]
  fn workers_and_budgets_are_positive() {
    assert_eq!(parse_positive("workers", "4").unwrap(), 4);
    assert!(parse_positive("workers", "0").is_err());
    assert!(parse_positive("budget", "x").is_err());
  }
}
