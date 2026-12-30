// SPDX-License-Identifier: Apache-2.0

//! Which shard typechecks and replays each specification.

use std::{collections::BTreeMap, path::Path};

use quint_shards_domain::{allocate, ShardCount};

use crate::{
  error::{Error, Result},
  fail,
  quint::{self, Replay},
};

/// A specification with everything that runs in its shard.
#[derive(Debug, Clone)]
pub struct Spec {
  pub path: String,
  pub weight: u64,
  pub replays: Vec<Replay>,
}

/// One shard of a split.
#[derive(Debug)]
pub struct Shard<'a> {
  /// From 1 to the number of shards.
  pub number: u64,
  pub specs: Vec<&'a Spec>,
}

impl Shard<'_> {
  pub fn replays(&self) -> impl Iterator<Item = &Replay> {
    self.specs.iter().flat_map(|spec| &spec.replays)
  }
}

/// Every specification with its weight and its replays, in the order of the paths.
pub fn load(root: &Path) -> Result<Vec<Spec>> {
  let weights: BTreeMap<String, u64> =
    quint::verifications(root)?.into_iter().map(|file| (file.spec.clone(), file.weight())).collect();
  let mut replays: BTreeMap<String, Vec<Replay>> = BTreeMap::new();
  for replay in quint::replays(root)? {
    replays.entry(replay.spec.clone()).or_default().push(replay);
  }
  let mut specs = Vec::new();
  for path in quint::specs(root)? {
    let Some(&weight) = weights.get(&path) else { fail!("{path}: no file of quint-verify/ registers it") };
    let replays = replays.remove(&path).unwrap_or_default();
    specs.push(Spec { path, weight, replays });
  }
  Ok(specs)
}

pub fn weights(specs: &[Spec]) -> Vec<u64> {
  specs.iter().map(|spec| spec.weight).collect()
}

/// All shards of the split, including those that got no specification.
pub fn split(specs: &[Spec], count: ShardCount) -> Vec<Shard<'_>> {
  let owners = allocate(&weights(specs), count);
  let owned = |number: u64| specs.iter().zip(&owners).filter(move |(_, &owner)| owner == number).map(|(spec, _)| spec);
  (1..=count.number()).map(|number| Shard { number, specs: owned(number).collect() }).collect()
}

/// Requires every specification and every replay to be in exactly one shard, for each allowed number of shards.
pub fn verify_partition(root: &Path) -> Result<()> {
  // What must be covered comes from the files, not from `specs`, so that a loss while loading shows as well.
  let paths = quint::specs(root)?;
  let replays = quint::replays(root)?;
  let specs = load(root)?;
  let mut violations = Vec::new();
  for count in ShardCount::ALL {
    let found = partition_violations(&paths, &replays, &split(&specs, count));
    violations.extend(found.into_iter().map(|what| format!("{} shard(s): {what}", count.number())));
  }
  Error::from_violations("quint-shards verify-partition", &violations)?;
  let counts = ShardCount::ALL.map(|count| count.number().to_string()).join(", ");
  println!(
    "quint-shards verify-partition: {} specifications and {} replays run exactly once with {counts} shards",
    paths.len(),
    replays.len()
  );
  Ok(())
}

/// What identifies the test of a replay. Two registrations of the same test would run it twice.
fn test_id(replay: &Replay) -> String {
  format!("{} --test {} {}", replay.package, replay.target, replay.test)
}

fn partition_violations(paths: &[String], replays: &[Replay], shards: &[Shard<'_>]) -> Vec<String> {
  let placed_specs = shards.iter().flat_map(|shard| shard.specs.iter().map(|spec| spec.path.clone()));
  let placed_replays = shards.iter().flat_map(|shard| shard.replays().map(test_id));
  let mut found = not_exactly_once(paths.iter().cloned(), placed_specs);
  found.extend(not_exactly_once(replays.iter().map(test_id), placed_replays));
  found
}

/// The items whose number of places is not 1.
fn not_exactly_once(expected: impl Iterator<Item = String>, placed: impl Iterator<Item = String>) -> Vec<String> {
  let mut places: BTreeMap<String, usize> = expected.map(|item| (item, 0)).collect();
  for item in placed {
    *places.entry(item).or_default() += 1;
  }
  places.retain(|_, times| *times != 1);
  places.into_iter().map(|(item, times)| format!("{item} is in {times} shards")).collect()
}

#[cfg(test)]
pub mod tests {
  use super::*;

  pub fn spec(name: &str, weight: u64, replays: usize) -> Spec {
    let path = format!("crates/config/kernel/specs/{name}.qnt");
    let replay = |index: usize| {
      let json = serde_json::json!({
        "spec": path, "source": "s.rs", "package": "p", "target": format!("t{}", index % 2),
        "test": format!("{name}::replay_{index}"),
      });
      serde_json::from_value(json).unwrap()
    };
    Spec { replays: (0..replays).map(replay).collect(), weight, path }
  }

  fn specs() -> Vec<Spec> {
    [("a", 40, 9), ("b", 30, 1), ("c", 30, 2), ("d", 20, 0), ("e", 10, 3)].map(|(n, w, r)| spec(n, w, r)).into()
  }

  fn expected(specs: &[Spec]) -> (Vec<String>, Vec<Replay>) {
    (specs.iter().map(|spec| spec.path.clone()).collect(), specs.iter().flat_map(|spec| spec.replays.clone()).collect())
  }

  #[test]
  fn every_allowed_split_is_a_partition() {
    let specs = specs();
    let (paths, replays) = expected(&specs);
    for count in ShardCount::ALL {
      let shards = split(&specs, count);
      let numbers: Vec<u64> = shards.iter().map(|shard| shard.number).collect();
      assert_eq!(numbers, (1..=count.number()).collect::<Vec<_>>());
      assert_eq!(partition_violations(&paths, &replays, &shards), Vec::<String>::new());
    }
  }

  #[test]
  fn a_lost_and_a_repeated_specification_are_reported_with_their_replays() {
    let specs = specs();
    let (paths, replays) = expected(&specs);
    let mut shards = split(&specs, ShardCount::Two);
    let b = shards.iter_mut().find(|shard| shard.specs.iter().any(|spec| spec.path.ends_with("/b.qnt"))).unwrap();
    b.specs.retain(|spec| !spec.path.ends_with("/b.qnt"));
    assert_eq!(
      partition_violations(&paths, &replays, &shards),
      ["crates/config/kernel/specs/b.qnt is in 0 shards", "p --test t0 b::replay_0 is in 0 shards"]
    );

    let mut shards = split(&specs, ShardCount::Two);
    for shard in &mut shards {
      shard.specs.retain(|spec| !spec.path.ends_with("/b.qnt"));
      shard.specs.push(&specs[1]);
    }
    assert_eq!(
      partition_violations(&paths, &replays, &shards),
      ["crates/config/kernel/specs/b.qnt is in 2 shards", "p --test t0 b::replay_0 is in 2 shards"]
    );
  }

  #[test]
  fn a_replay_of_no_specification_and_a_test_that_is_registered_twice_are_reported() {
    let specs = specs();
    let (paths, mut replays) = expected(&specs);
    replays.push(spec("gone", 1, 1).replays.remove(0));
    let found = partition_violations(&paths, &replays, &split(&specs, ShardCount::Four));
    assert_eq!(found, ["p --test t0 gone::replay_0 is in 0 shards"]);

    let mut twice = specs.clone();
    let copy = twice[1].replays[0].clone();
    twice[1].replays.push(copy);
    let (paths, replays) = expected(&twice);
    let found = partition_violations(&paths, &replays, &split(&twice, ShardCount::One));
    assert_eq!(found, ["p --test t0 b::replay_0 is in 2 shards"]);
  }
}
