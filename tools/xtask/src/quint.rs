// SPDX-License-Identifier: Apache-2.0

//! The Quint specifications and everything that is registered for them.

use std::{
  collections::{BTreeMap, BTreeSet},
  num::NonZeroU64,
  path::{Path, PathBuf},
  process::Command,
};

use serde::Deserialize;

use crate::{
  error::{Error, Result},
  fail, files,
  git::Git,
  process,
  source_text::{lines_with_word, rust_code},
};

const VERIFY_DIR: &str = "quint-verify";
const TRACES_DIR: &str = "itf-cache/traces";
const REPLAYS_DIR: &str = "mbt-replays";

/// The specification files below `crates/config/`, relative to `root`.
pub fn specs(root: &Path) -> Result<Vec<String>> {
  let mut specs = Git::new(root).present_files()?;
  specs.retain(|path| path.starts_with("crates/config/") && path.ends_with(".qnt"));
  if specs.is_empty() {
    fail!("no Quint specification below crates/config/");
  }
  Ok(specs)
}

pub fn stem(path: &str) -> &str {
  let file = path.rsplit('/').next().unwrap_or(path);
  file.split_once('.').map_or(file, |(stem, _)| stem)
}

fn quint_binary(root: &Path) -> PathBuf {
  let local = root.join("node_modules/.bin/quint");
  if local.exists() {
    local
  } else {
    PathBuf::from("quint")
  }
}

pub fn typecheck(root: &Path) -> Result<()> {
  typecheck_specs(root, &specs(root)?)
}

pub fn typecheck_specs(root: &Path, specs: &[String]) -> Result<()> {
  let quint = quint_binary(root);
  let mut failed = Vec::new();
  for spec in specs {
    println!("quint typecheck {spec}");
    if let Err(error) = process::run(Command::new(&quint).current_dir(root).arg("typecheck").arg(spec)) {
      failed.push(format!("{spec}: {error}"));
    }
  }
  Error::from_violations("quint typecheck", &failed)?;
  println!("quint typecheck: {} specifications", specs.len());
  Ok(())
}

/// `quint-verify/<stem>.json`: the bounds for `quint verify`, and what the specification costs in `quint-verify.yml`.
#[derive(Deserialize)]
pub struct Verification {
  #[serde(skip)]
  pub name: String,
  pub spec: String,
  timeout_sec: NonZeroU64,
  weight_sec: Option<NonZeroU64>,
}

impl Verification {
  /// The measured seconds for the typecheck and all replays, or the time limit when nobody measured them.
  pub fn weight(&self) -> u64 {
    self.weight_sec.unwrap_or(self.timeout_sec).get()
  }
}

/// `mbt-replays/<name>.json`: a test that replays the traces of a specification.
#[derive(Debug, Clone, Deserialize)]
pub struct Replay {
  #[serde(skip)]
  pub name: String,
  pub spec: String,
  source: String,
  pub package: String,
  pub target: String,
  pub test: String,
}

/// Every registration below `quint-verify/`, in the order of the names.
pub fn verifications(root: &Path) -> Result<Vec<Verification>> {
  let mut found: Vec<Verification> = Vec::new();
  for name in files::stems(&root.join(VERIFY_DIR), "json")? {
    let registration = files::read_json(&root.join(format!("{VERIFY_DIR}/{name}.json")))?;
    found.push(Verification { name, ..registration });
  }
  Ok(found)
}

/// Every registration below `mbt-replays/`, in the order of the names.
pub fn replays(root: &Path) -> Result<Vec<Replay>> {
  let mut found: Vec<Replay> = Vec::new();
  for name in files::stems(&root.join(REPLAYS_DIR), "json")? {
    let registration = files::read_json(&root.join(format!("{REPLAYS_DIR}/{name}.json")))?;
    found.push(Replay { name, ..registration });
  }
  Ok(found)
}

pub fn check_registrations(root: &Path) -> Result<()> {
  let specs = specs(root)?;
  let mut violations = Vec::new();

  let by_stem: BTreeMap<&str, &str> = specs.iter().map(|spec| (stem(spec), spec.as_str())).collect();
  if by_stem.len() != specs.len() {
    violations.push("two specifications share a file name, so they would share their traces".to_owned());
  }

  let verified = verifications(root)?;
  for registration in &verified {
    let name = &registration.name;
    if by_stem.get(name.as_str()) != Some(&registration.spec.as_str()) {
      violations.push(format!("{VERIFY_DIR}/{name}.json: no specification {}", registration.spec));
    }
  }
  let traced = files::entry_names(&root.join(TRACES_DIR))?;
  for name in traced.iter().filter(|name| !by_stem.contains_key(name.as_str())) {
    violations.push(format!("{TRACES_DIR}/{name}: no specification of this name"));
  }
  for (name, spec) in &by_stem {
    if !verified.iter().any(|verified| verified.name == *name) {
      violations.push(format!("{spec}: {VERIFY_DIR}/{name}.json is missing"));
    }
    if files::stems(&root.join(TRACES_DIR).join(name), "itf.json")?.is_empty() {
      violations.push(format!("{spec}: {TRACES_DIR}/{name}/ holds no trace"));
    }
  }

  let replays = replays(root)?;
  let mut replayed = BTreeSet::new();
  for replay in &replays {
    let found = replay_violations(root, &specs, replay)?;
    violations.extend(found.into_iter().map(|what| format!("{REPLAYS_DIR}/{}.json: {what}", replay.name)));
    let _ = replayed.insert(replay.spec.as_str());
  }
  for spec in specs.iter().filter(|spec| !replayed.contains(spec.as_str())) {
    violations.push(format!("{spec}: no test in {REPLAYS_DIR}/ replays it"));
  }

  Error::from_violations("quint-check", &violations)?;
  println!("quint-check: {} specifications, {} registered replays", specs.len(), replays.len());
  Ok(())
}

fn replay_violations(root: &Path, specs: &[String], replay: &Replay) -> Result<Vec<String>> {
  let mut found = Vec::new();
  if !specs.contains(&replay.spec) {
    found.push(format!("no specification {}", replay.spec));
  }
  let source = root.join(&replay.source);
  if !source.is_file() {
    found.push(format!("no test source {}", replay.source));
    return Ok(found);
  }
  let function = replay.test.rsplit("::").next().unwrap_or_default();
  let declaration = format!("fn {function}");
  if function.is_empty() || lines_with_word(&rust_code(&files::read(&source)?), &declaration).is_empty() {
    found.push(format!("{} has no test `{function}`", replay.source));
  }
  Ok(found)
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::*;

  /// A repository with one registered specification.
  fn repository(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("xtask-quint-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
      let path = root.join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, text).unwrap();
    };
    write("crates/config/kernel/specs/a.qnt", "module a {}");
    write("crates/config/kernel/tests/a_test.rs", "#[test]\nfn replays_a() {}\n");
    write("quint-verify/a.json", r#"{"spec": "crates/config/kernel/specs/a.qnt", "timeout_sec": 60}"#);
    write("itf-cache/traces/a/init.itf.json", "{}");
    write(
      "mbt-replays/a.json",
      r#"{"spec": "crates/config/kernel/specs/a.qnt", "source": "crates/config/kernel/tests/a_test.rs", "package": "p", "target": "a_test", "test": "a_test::replays_a"}"#,
    );
    process::run(Command::new("git").args(["init", "--quiet"]).arg(&root)).unwrap();
    root
  }

  #[test]
  fn a_fully_registered_specification_passes() {
    let root = repository("complete");
    check_registrations(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
  }

  /// Name, expected message, and the change.
  type Breakage = (&'static str, &'static str, fn(&Path));

  #[test]
  fn every_missing_or_stale_registration_is_reported() {
    let breakages: [Breakage; 6] = [
      ("verify", "quint-verify/a.json is missing", |root| fs::remove_file(root.join("quint-verify/a.json")).unwrap()),
      ("trace", "holds no trace", |root| fs::remove_file(root.join("itf-cache/traces/a/init.itf.json")).unwrap()),
      ("stale", "itf-cache/traces/b", |root| fs::create_dir(root.join("itf-cache/traces/b")).unwrap()),
      ("replay", "no test in mbt-replays/", |root| fs::remove_file(root.join("mbt-replays/a.json")).unwrap()),
      ("source", "no test source", |root| fs::remove_file(root.join("crates/config/kernel/tests/a_test.rs")).unwrap()),
      ("test", "has no test `replays_a`", |root| {
        fs::write(root.join("crates/config/kernel/tests/a_test.rs"), "// fn replays_a\nfn replays_ab() {}\n").unwrap();
      }),
    ];
    for (name, message, break_it) in breakages {
      let root = repository(name);
      break_it(&root);
      let error = check_registrations(&root).unwrap_err().to_string();
      assert!(error.contains(message), "{name}: {error}");
      fs::remove_dir_all(root).unwrap();
    }
  }
}
