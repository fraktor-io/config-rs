// SPDX-License-Identifier: Apache-2.0

//! What a split costs, judged from the weights of its items.

/// `a + b`, or `u64::MAX` when the sum does not fit.
pub(crate) fn add_capped(a: u64, b: u64) -> u64 {
  if a > u64::MAX - b {
    u64::MAX
  } else {
    a + b
  }
}

/// `a * b`, or `u64::MAX` when the product does not fit.
fn mul_capped(a: u64, b: u64) -> u64 {
  if a == 0 {
    0
  } else if b > u64::MAX / a {
    u64::MAX
  } else {
    a * b
  }
}

/// `d`, or 1 when it is 0.
fn at_least_one(d: u64) -> u64 {
  if d == 0 {
    1
  } else {
    d
  }
}

/// `n / d` rounded up. A divisor of 0 counts as 1.
fn ceil_div(n: u64, d: u64) -> u64 {
  if n == 0 {
    0
  } else {
    (n - 1) / at_least_one(d) + 1
  }
}

/// The sum of the weights, capped at `u64::MAX`.
pub fn total_weight(weights: &[u64]) -> u64 {
  let mut total = 0;
  let mut i = 0;
  while i < weights.len() {
    total = add_capped(total, weights[i]);
    i += 1;
  }
  total
}

/// The largest weight, or 0 when there is none.
pub fn max_weight(weights: &[u64]) -> u64 {
  let mut max = 0;
  let mut i = 0;
  while i < weights.len() {
    if weights[i] > max {
      max = weights[i];
    }
    i += 1;
  }
  max
}

/// An item is an outlier when it alone takes longer than the budget.
pub fn is_outlier(weight: u64, budget: u64) -> bool {
  weight > budget
}

/// How many items are outliers.
pub fn outlier_count(weights: &[u64], budget: u64) -> usize {
  let mut count = 0;
  let mut i = 0;
  while i < weights.len() {
    if is_outlier(weights[i], budget) {
      count += 1;
    }
    i += 1;
  }
  count
}

/// The balanced share of one worker: the total spread evenly over the
/// `shards * workers` slots, rounded up. No split finishes sooner.
pub fn balanced_share(weights: &[u64], shards: u64, workers: u64) -> u64 {
  ceil_div(total_weight(weights), mul_capped(shards, workers))
}

/// The wall-clock floor of a split: the heaviest item or the balanced share,
/// whichever is larger.
pub fn wall_floor(weights: &[u64], shards: u64, workers: u64) -> u64 {
  let max = max_weight(weights);
  let share = balanced_share(weights, shards, workers);
  if max > share {
    max
  } else {
    share
  }
}

/// `k_eff`: the fewest shards whose floor is the heaviest item, at least 1,
/// and at most the item count when `workers` is positive. From there on,
/// another shard cannot lower the floor.
pub fn effective_shards(weights: &[u64], workers: u64) -> u64 {
  let max = max_weight(weights);
  if max == 0 {
    return 1;
  }
  let shards = ceil_div(total_weight(weights), mul_capped(max, workers));
  if shards == 0 {
    1
  } else {
    shards
  }
}

/// More shards than `k_eff`: the extra shards take runners without lowering the floor.
pub fn over_sharded(weights: &[u64], shards: u64, workers: u64) -> bool {
  shards > effective_shards(weights, workers)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn totals_and_outliers() {
    let weights = [60, 180, 60];
    assert_eq!((total_weight(&weights), max_weight(&weights)), (300, 180));
    assert_eq!((outlier_count(&weights, 179), outlier_count(&weights, 180)), (1, 0));
  }

  #[test]
  fn the_floor_is_the_heaviest_item_from_k_eff_on() {
    let weights = [100, 60, 60, 60, 20];
    assert_eq!(effective_shards(&weights, 1), 3);
    let floors: [u64; 5] = [1, 2, 3, 4, 16].map(|shards| wall_floor(&weights, shards, 1));
    assert_eq!(floors, [300, 150, 100, 100, 100]);
    assert!(!over_sharded(&weights, 3, 1));
    assert!(over_sharded(&weights, 4, 1));
  }

  #[test]
  fn workers_lower_k_eff() {
    assert_eq!(effective_shards(&[60; 14], 1), 14);
    assert_eq!(effective_shards(&[60; 14], 4), 4);
    assert_eq!(effective_shards(&[60; 14], 14), 1);
  }

  #[test]
  fn the_edges_neither_overflow_nor_divide_by_zero() {
    assert_eq!((effective_shards(&[], 1), wall_floor(&[], 1, 1)), (1, 0));
    assert_eq!(effective_shards(&[0, 0], 1), 1);
    assert_eq!(wall_floor(&[5, 6], 0, 0), 11);
    assert_eq!(total_weight(&[u64::MAX, 1]), u64::MAX);
    assert_eq!(balanced_share(&[u64::MAX], u64::MAX, 2), 1);
  }
}
