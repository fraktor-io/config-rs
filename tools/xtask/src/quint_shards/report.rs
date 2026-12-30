// SPDX-License-Identifier: Apache-2.0

//! The split of one shard count, and whether another count would be better.

use std::{fmt, path::Path};

use quint_shards_domain::{
  shard_balance::{effective_shards, is_outlier, max_weight, over_sharded, total_weight, wall_floor},
  ShardCount,
};
use serde::Serialize;

use super::split::{load, split, weights, Spec};
use crate::{error::Result, quint::stem};

/// What `quint-shards plan` prints. All weights are in seconds.
#[derive(Debug, Serialize)]
pub struct Report {
  shards: u64,
  /// The numbers of the shards, as the workflow matrix lists them.
  matrix: Vec<u64>,
  /// How many specifications a shard handles at the same time.
  workers: u64,
  total_weight: u64,
  max_weight: u64,
  /// No split into this many shards finishes sooner.
  wall_floor: u64,
  /// From this many shards on, another shard no longer lowers `wall_floor`.
  k_eff: u64,
  over_sharded: bool,
  budget: Option<u64>,
  /// The specifications that alone exceed the budget.
  over_budget: Vec<String>,
  allocation: Vec<ShardReport>,
}

#[derive(Debug, Serialize)]
struct ShardReport {
  shard: u64,
  load: u64,
  specs: Vec<String>,
  replays: usize,
}

pub fn report(root: &Path, count: ShardCount, workers: u64, budget: Option<u64>) -> Result<Report> {
  Ok(report_of(&load(root)?, count, workers, budget))
}

fn report_of(specs: &[Spec], count: ShardCount, workers: u64, budget: Option<u64>) -> Report {
  let (weights, shards) = (weights(specs), count.number());
  let stems = |specs: &mut dyn Iterator<Item = &Spec>| specs.map(|spec| stem(&spec.path).to_owned()).collect();
  let exceeds = |spec: &&Spec| budget.is_some_and(|budget| is_outlier(spec.weight, budget));
  let allocation = split(specs, count).into_iter().map(|shard| ShardReport {
    shard: shard.number,
    load: total_weight(&shard.specs.iter().map(|spec| spec.weight).collect::<Vec<_>>()),
    replays: shard.replays().count(),
    specs: stems(&mut shard.specs.iter().copied()),
  });
  Report {
    shards,
    matrix: (1..=shards).collect(),
    workers,
    total_weight: total_weight(&weights),
    max_weight: max_weight(&weights),
    wall_floor: wall_floor(&weights, shards, workers),
    k_eff: effective_shards(&weights, workers),
    over_sharded: over_sharded(&weights, shards, workers),
    budget,
    over_budget: stems(&mut specs.iter().filter(exceeds)),
    allocation: allocation.collect(),
  }
}

/// Markdown, which reads well in a terminal and in the summary of a workflow run.
impl fmt::Display for Report {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let list = |names: &[String]| if names.is_empty() { "none".to_owned() } else { names.join(", ") };
    writeln!(f, "### Quint shards\n")?;
    writeln!(f, "| Measure | Value |\n| :--- | ---: |")?;
    writeln!(f, "| Shards | {} |", self.shards)?;
    writeln!(f, "| Workers per shard | {} |", self.workers)?;
    writeln!(f, "| Total weight | {} s |", self.total_weight)?;
    writeln!(f, "| Heaviest specification | {} s |", self.max_weight)?;
    writeln!(f, "| Wall-clock floor | {} s |", self.wall_floor)?;
    writeln!(f, "| Shards that reach the lowest floor (`k_eff`) | {} |", self.k_eff)?;
    writeln!(f, "| More shards than `k_eff` | {} |", if self.over_sharded { "yes" } else { "no" })?;
    if let Some(budget) = self.budget {
      writeln!(f, "| Over the budget of {budget} s | {} |", list(&self.over_budget))?;
    }
    writeln!(f, "\n| Shard | Load | Replays | Specifications |\n| ---: | ---: | ---: | :--- |")?;
    for shard in &self.allocation {
      writeln!(f, "| {} | {} s | {} | {} |", shard.shard, shard.load, shard.replays, list(&shard.specs))?;
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::{super::split::tests::spec, *};

  fn specs() -> [Spec; 4] {
    [spec("a", 60, 3), spec("b", 30, 1), spec("c", 20, 1), spec("d", 10, 0)]
  }

  #[test]
  fn json_carries_the_matrix_the_balance_and_the_allocation() {
    let report = serde_json::to_value(report_of(&specs(), ShardCount::Two, 1, Some(30))).unwrap();
    let expected = serde_json::json!({
      "shards": 2, "matrix": [1, 2], "workers": 1, "total_weight": 120, "max_weight": 60, "wall_floor": 60,
      "k_eff": 2, "over_sharded": false, "budget": 30, "over_budget": ["a"],
      "allocation": [
        {"shard": 1, "load": 60, "specs": ["a"], "replays": 3},
        {"shard": 2, "load": 60, "specs": ["b", "c", "d"], "replays": 2},
      ],
    });
    assert_eq!(report, expected);
  }

  #[test]
  fn a_split_past_k_eff_is_over_sharded() {
    let over = |count, workers| report_of(&specs(), count, workers, None).over_sharded;
    assert!(!over(ShardCount::Two, 1));
    assert!(over(ShardCount::Four, 1));
    assert!(over(ShardCount::Two, 2));
  }

  #[test]
  fn text_lists_empty_shards_too() {
    let text = report_of(&specs(), ShardCount::Eight, 1, None).to_string();
    assert!(text.contains("| More shards than `k_eff` | yes |"), "{text}");
    assert!(text.contains("| 8 | 0 s | 0 | none |"), "{text}");
    assert!(!text.contains("budget"), "{text}");
  }
}
