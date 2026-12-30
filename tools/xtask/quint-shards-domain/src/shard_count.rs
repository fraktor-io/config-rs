// SPDX-License-Identifier: Apache-2.0

//! How many shards there may be, and when their results count.

/// The number of shards. A power of two, so that a step to the next number doubles the shards.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShardCount {
  One,
  Two,
  Four,
  Eight,
  Sixteen,
}

impl ShardCount {
  pub const ALL: [Self; 5] = [Self::One, Self::Two, Self::Four, Self::Eight, Self::Sixteen];

  /// The shard count of `n`, or `None` for every number other than 1, 2, 4, 8, and 16.
  pub fn of(n: u64) -> Option<Self> {
    match n {
      | 1 => Some(Self::One),
      | 2 => Some(Self::Two),
      | 4 => Some(Self::Four),
      | 8 => Some(Self::Eight),
      | 16 => Some(Self::Sixteen),
      | _ => None,
    }
  }

  pub fn number(self) -> u64 {
    match self {
      | Self::One => 1,
      | Self::Two => 2,
      | Self::Four => 4,
      | Self::Eight => 8,
      | Self::Sixteen => 16,
    }
  }
}

/// Whether the gate passes: the shard count is allowed, the matrix lists exactly its shards, and every shard succeeded.
pub fn gate_accepts(count: u64, matrix_matches: bool, shards_succeeded: bool) -> bool {
  match ShardCount::of(count) {
    | Some(_) => matrix_matches && shards_succeeded,
    | None => false,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_the_five_powers_of_two_are_shard_counts() {
    let accepted: alloc::vec::Vec<u64> = (0..=64).filter(|&n| ShardCount::of(n).is_some()).collect();
    assert_eq!(accepted, [1, 2, 4, 8, 16]);
    assert_eq!(ShardCount::of(u64::MAX), None);
    for count in ShardCount::ALL {
      assert_eq!(ShardCount::of(count.number()), Some(count));
    }
  }

  #[test]
  fn the_gate_needs_all_three_facts() {
    assert!(gate_accepts(1, true, true));
    assert!(gate_accepts(16, true, true));
    for (count, matrix, succeeded) in [(3, true, true), (0, true, true), (4, false, true), (4, true, false)] {
      assert!(!gate_accepts(count, matrix, succeeded), "{count} {matrix} {succeeded}");
    }
  }
}
