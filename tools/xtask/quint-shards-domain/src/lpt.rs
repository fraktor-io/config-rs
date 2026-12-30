// SPDX-License-Identifier: Apache-2.0

//! Longest processing time first: the heaviest item that is left goes to the shard with the least load.

use alloc::{vec, vec::Vec};
use core::cmp::Reverse;

use crate::{shard_balance::add_capped, ShardCount};

/// The index of the least of the `loads`, the first one of equals, or 0 when there is none.
pub fn lightest(loads: &[u64]) -> usize {
  let mut best = 0;
  let mut i = 1;
  while i < loads.len() {
    if loads[i] < loads[best] {
      best = i;
    }
    i += 1;
  }
  best
}

/// The shard of each item, numbered from 1. `weights[i]` is the weight of item `i`, and the result has its shard at `i`.
///
/// Items of the same weight are assigned in the order of their indices, so equal input gives an equal split.
pub fn allocate(weights: &[u64], count: ShardCount) -> Vec<u64> {
  let mut heaviest_first: Vec<usize> = (0..weights.len()).collect();
  heaviest_first.sort_by_key(|&item| (Reverse(weights[item]), item));

  let numbers: Vec<u64> = (1..=count.number()).collect();
  let mut loads = vec![0; numbers.len()];
  let mut shards = vec![0; weights.len()];
  for item in heaviest_first {
    let shard = lightest(&loads);
    loads[shard] = add_capped(loads[shard], weights[item]);
    shards[item] = numbers[shard];
  }
  shards
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::shard_balance::{balanced_share, max_weight, wall_floor};

  fn loads(weights: &[u64], count: ShardCount) -> Vec<u64> {
    let shards = allocate(weights, count);
    let load = |shard| weights.iter().zip(&shards).filter(|(_, &own)| own == shard).map(|(weight, _)| weight).sum();
    (1..=count.number()).map(load).collect()
  }

  #[test]
  fn the_heaviest_items_go_first_to_the_lightest_shard() {
    // 7 -> 1, 6 -> 2, 5 -> 2, 4 -> 1, 3 -> 1 (both hold 11, and 1 is the smaller number)
    assert_eq!(allocate(&[3, 7, 5, 4, 6], ShardCount::Two), [1, 1, 2, 1, 2]);
  }

  #[test]
  fn equal_weights_follow_the_order_of_the_items() {
    assert_eq!(allocate(&[60; 6], ShardCount::Four), [1, 2, 3, 4, 1, 2]);
  }

  #[test]
  fn one_shard_takes_everything_and_no_items_need_none() {
    assert_eq!(allocate(&[9, 0, 4], ShardCount::One), [1, 1, 1]);
    assert_eq!(allocate(&[], ShardCount::Sixteen), []);
  }

  #[test]
  fn every_item_gets_one_valid_shard_and_the_split_stays_near_the_floor() {
    let mut state = 7_u64;
    for items in 0..40 {
      let weights: Vec<u64> = (0..items)
        .map(|_| {
          state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
          (state >> 33) % 100 + 1
        })
        .collect();
      for count in ShardCount::ALL {
        let shards = allocate(&weights, count);
        assert_eq!(shards.len(), weights.len());
        assert!(shards.iter().all(|shard| (1..=count.number()).contains(shard)), "{shards:?}");
        assert_eq!(shards, allocate(&weights, count));

        let slowest = loads(&weights, count).into_iter().max().unwrap();
        assert!(slowest >= wall_floor(&weights, count.number(), 1));
        assert!(slowest <= balanced_share(&weights, count.number(), 1) + max_weight(&weights));
      }
    }
  }

  #[test]
  fn loads_that_overflow_stay_at_the_cap() {
    assert_eq!(allocate(&[u64::MAX, u64::MAX, 1], ShardCount::Two), [1, 2, 1]);
  }
}
