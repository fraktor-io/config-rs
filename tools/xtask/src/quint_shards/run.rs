// SPDX-License-Identifier: Apache-2.0

//! Typechecks the specifications of one shard, and replays fresh traces of them.

use std::{collections::BTreeMap, path::Path, process::Command, str::FromStr};

use quint_shards_domain::ShardCount;

use super::{
  parse_count, parse_number,
  split::{load, split, verify_partition, Shard},
};
use crate::{
  error::{Error, Result},
  fail, process,
  quint::{self, Replay},
};

/// A shard and the number of all shards, written `K/N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShardId {
  number: u64,
  count: ShardCount,
}

impl FromStr for ShardId {
  type Err = Error;

  fn from_str(text: &str) -> Result<Self> {
    let (number, count) = text.split_once('/').ok_or_else(|| Error::new(format!("`{text}` is not <K/N>")))?;
    let count = parse_count(count)?;
    match parse_number(number) {
      | Some(number) if (1..=count.number()).contains(&number) => Ok(Self { number, count }),
      | _ => Err(Error::new(format!("the shard is `{number}`, but it must be from 1 to {}", count.number()))),
    }
  }
}

/// The tests of one test target, by package and target.
type TestTargets<'a> = BTreeMap<(&'a str, &'a str), Vec<&'a str>>;

fn test_targets<'a>(shard: &'a Shard<'_>) -> TestTargets<'a> {
  let mut targets = TestTargets::new();
  for Replay { package, target, test, .. } in shard.replays() {
    targets.entry((package, target)).or_default().push(test);
  }
  targets
}

pub fn run(root: &Path, id: ShardId) -> Result<()> {
  verify_partition(root)?;
  require_registered(&ignored_tests(root, &["--workspace", "--tests"], &[])?, &quint::replays(root)?)?;

  let specs = load(root)?;
  let shards = split(&specs, id.count);
  let Some(shard) = shards.iter().find(|shard| shard.number == id.number) else {
    fail!("the split has no shard {}", id.number);
  };
  if shard.specs.is_empty() {
    println!("quint-shards run: shard {}/{} has no specification", id.number, id.count.number());
    return Ok(());
  }

  let paths: Vec<String> = shard.specs.iter().map(|spec| spec.path.clone()).collect();
  quint::typecheck_specs(root, &paths)?;
  if id.count == ShardCount::One {
    return process::run(&mut replay_command(root, &["--workspace"], &[]));
  }
  for ((package, target), tests) in test_targets(shard) {
    let scope = ["-p", package, "--test", target];
    // A filter that matches nothing succeeds, so the tests are looked up before they run.
    let selected = ignored_tests(root, &scope, &tests)?;
    if selected.len() != tests.len() {
      fail!("{package} --test {target} has {} of the {} assigned replays", selected.len(), tests.len());
    }
    process::run(&mut replay_command(root, &scope, &tests))?;
  }
  Ok(())
}

/// `cargo test` for the ignored tests of `scope`: those named in `tests`, or all of them when it is empty.
fn replay_command(root: &Path, scope: &[&str], tests: &[&str]) -> Command {
  let mut command = Command::new("cargo");
  let _ = command.current_dir(root).env("FRAKTOR_MBT_MODE", "live").args(["test", "--locked"]).args(scope);
  let _ = command.args(["--", "--ignored"]);
  if !tests.is_empty() {
    let _ = command.arg("--exact").args(tests);
  }
  command
}

/// The names of the tests that [`replay_command`] would run.
fn ignored_tests(root: &Path, scope: &[&str], tests: &[&str]) -> Result<Vec<String>> {
  let listed = process::capture_text(replay_command(root, scope, tests).arg("--list"))?;
  Ok(listed.lines().filter_map(|line| line.strip_suffix(": test")).map(str::to_owned).collect())
}

/// Requires the ignored tests of the workspace to be exactly the registered replays. No shard would run another one.
fn require_registered(ignored: &[String], replays: &[Replay]) -> Result<()> {
  let mut difference: BTreeMap<&str, i64> = BTreeMap::new();
  for test in ignored {
    *difference.entry(test).or_default() += 1;
  }
  for replay in replays {
    *difference.entry(&replay.test).or_default() -= 1;
  }
  let mut violations = Vec::new();
  for (test, difference) in difference {
    match difference {
      | 0 => {},
      | 1.. => violations.push(format!("{test}: an ignored test that mbt-replays/ does not register")),
      | _ => violations.push(format!("{test}: registered in mbt-replays/, but not an ignored test")),
    }
  }
  Error::from_violations("quint-shards run", &violations)
}

#[cfg(test)]
mod tests {
  use super::{super::split::tests::spec, *};

  #[test]
  fn a_shard_is_one_of_an_allowed_count() {
    let id = |number, count| ShardId { number, count };
    assert_eq!("1/1".parse::<ShardId>().unwrap(), id(1, ShardCount::One));
    assert_eq!("16/16".parse::<ShardId>().unwrap(), id(16, ShardCount::Sixteen));
    for bad in ["0/1", "2/1", "5/4", "1/3", "1/0", "1/32", "1", "/", "a/2", "1/2/4", "01/2", "-1/2", ""] {
      assert!(bad.parse::<ShardId>().is_err(), "{bad:?}");
    }
  }

  #[test]
  fn the_shards_together_run_every_replay_once_and_name_no_empty_target() {
    let specs = [spec("a", 9, 5), spec("b", 7, 2), spec("c", 7, 0), spec("d", 3, 4)];
    let mut expected: Vec<&str> =
      specs.iter().flat_map(|spec| spec.replays.iter().map(|replay| replay.test.as_str())).collect();
    expected.sort_unstable();
    for count in ShardCount::ALL {
      let shards = split(&specs, count);
      let targets: Vec<_> = shards.iter().map(test_targets).collect();
      assert!(targets.iter().flat_map(BTreeMap::values).all(|tests| !tests.is_empty()));
      let mut run: Vec<&str> = targets.iter().flat_map(BTreeMap::values).flatten().copied().collect();
      run.sort_unstable();
      assert_eq!(run, expected, "{count:?}");
    }
  }

  #[test]
  fn an_unregistered_and_a_missing_test_are_reported() {
    let replays = spec("a", 1, 2).replays;
    let names = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    require_registered(&names(&["a::replay_1", "a::replay_0"]), &replays).unwrap();
    let error = require_registered(&names(&["a::replay_1", "b::other"]), &replays).unwrap_err().to_string();
    assert!(error.contains("a::replay_0: registered"), "{error}");
    assert!(error.contains("b::other: an ignored test"), "{error}");
  }

  #[test]
  fn a_filtered_run_names_its_tests_exactly() {
    let command = replay_command(Path::new("."), &["-p", "p", "--test", "t"], &["a::b"]);
    let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
    assert_eq!(args.join(" "), "test --locked -p p --test t -- --ignored --exact a::b");
  }
}
