// SPDX-License-Identifier: Apache-2.0

//! The lockstep version in the root manifest and in the lockfiles that record the library crates.
//!
//! The edits work on the text, so a bump keeps the comments and the layout and changes nothing but versions.

use std::collections::BTreeMap;

use toml::{Table, Value};

use crate::{
  error::{Error, Result},
  fail,
  version::Version,
  workspace::is_library,
};

pub const MANIFEST: &str = "Cargo.toml";
pub const ROOT_LOCK: &str = "Cargo.lock";
pub const FUZZ_LOCK: &str = "fuzz/Cargo.lock";

/// The files that a version bump changes, all of them and nothing else.
pub const BUMP_FILES: [&str; 3] = [MANIFEST, ROOT_LOCK, FUZZ_LOCK];

fn parse_toml(text: &str) -> Result<Table> {
  text.parse().map_err(|error| Error::new(format!("invalid TOML: {error}")))
}

fn workspace_table<'a>(manifest: &'a Table, name: &str) -> Option<&'a Table> {
  manifest.get("workspace")?.as_table()?.get(name)?.as_table()
}

/// `[workspace.package].version` of the root manifest.
pub fn workspace_version(manifest: &str) -> Result<Version> {
  let table = parse_toml(manifest).map_err(|error| error.within(MANIFEST))?;
  match workspace_table(&table, "package").and_then(|package| package.get("version")) {
    | Some(Value::String(version)) => version.parse(),
    | _ => Err(Error::new(format!("{MANIFEST} has no [workspace.package].version"))),
  }
}

/// The version that `[workspace.dependencies]` requires of each library crate.
fn internal_requirements(manifest: &str) -> Result<BTreeMap<String, String>> {
  let table = parse_toml(manifest).map_err(|error| error.within(MANIFEST))?;
  let mut found = BTreeMap::new();
  for (name, spec) in workspace_table(&table, "dependencies").into_iter().flatten() {
    if is_library(name) {
      let version = spec.get("version").and_then(Value::as_str);
      let version = version.ok_or_else(|| Error::new(format!("{MANIFEST}: `{name}` states no version")))?;
      let _ = found.insert(name.clone(), version.to_owned());
    }
  }
  Ok(found)
}

/// Replaces the quoted value of the first `version = "..."` in `line`.
fn replace_version(line: &str, version: Version) -> Option<String> {
  let key = line.match_indices("version").find(|(at, _)| {
    let boundary = line[..*at].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '_');
    boundary && line[at + "version".len()..].trim_start().starts_with('=')
  })?;
  let open = key.0 + line[key.0..].find('"')? + 1;
  let close = open + line[open..].find('"')?;
  Some(format!("{}{version}{}", &line[..open], &line[close..]))
}

/// The root manifest with `version` as the workspace version and as the requirement on every library crate.
pub fn with_version(manifest: &str, version: Version) -> Result<String> {
  let before = internal_requirements(manifest)?;
  let mut section = String::new();
  let mut lines = Vec::new();
  for line in manifest.split('\n') {
    let trimmed = line.trim();
    if trimmed.starts_with('[') {
      section = trimmed.to_owned();
    }
    let key = trimmed.split(['=', ' ', '.']).next().unwrap_or_default();
    let holds_version = match section.as_str() {
      | "[workspace.package]" => key == "version",
      | "[workspace.dependencies]" => is_library(key),
      | _ => false,
    };
    let replaced = if holds_version { replace_version(line, version) } else { None };
    lines.push(replaced.unwrap_or_else(|| line.to_owned()));
  }
  let updated = lines.join("\n");

  let expected = version.to_string();
  let after = internal_requirements(&updated)?;
  if workspace_version(&updated)? != version
    || before.keys().ne(after.keys())
    || after.values().any(|requirement| *requirement != expected)
  {
    fail!("{MANIFEST}: could not set every lockstep version to {version}");
  }
  Ok(updated)
}

/// The version that a lockfile records for each library crate of this repository.
pub fn locked_versions(lockfile: &str) -> Result<BTreeMap<String, String>> {
  let table = parse_toml(lockfile)?;
  let Some(Value::Array(packages)) = table.get("package") else {
    fail!("the lockfile lists no package");
  };
  let mut found = BTreeMap::new();
  for package in packages {
    let field = |name| package.get(name).and_then(Value::as_str);
    if let (Some(name), Some(version), None) = (field("name"), field("version"), field("source")) {
      if is_library(name) {
        let _ = found.insert(name.to_owned(), version.to_owned());
      }
    }
  }
  if found.is_empty() {
    fail!("the lockfile records no library crate");
  }
  Ok(found)
}

/// Requires the lockfile to record every library crate that it lists at `version`.
pub fn require_locked_version(lockfile: &str, version: Version) -> Result<()> {
  let expected = version.to_string();
  let stale: Vec<String> = locked_versions(lockfile)?
    .iter()
    .filter(|(_, locked)| **locked != expected)
    .map(|(name, locked)| format!("{name} {locked}"))
    .collect();
  if !stale.is_empty() {
    fail!("the lockfile does not record {version}: {}", stale.join(", "));
  }
  Ok(())
}

/// The lockfile with every library crate at `version`. No other package moves, so it needs no Cargo and no network.
pub fn with_locked_version(lockfile: &str, version: Version) -> Result<String> {
  const HEADER: &str = "[[package]]\n";
  let before = locked_versions(lockfile)?;
  let mut blocks = lockfile.split(HEADER);
  let mut updated = blocks.next().unwrap_or_default().to_owned();
  for block in blocks {
    updated.push_str(HEADER);
    let name = block.lines().next().and_then(|line| line.strip_prefix("name = \"")?.strip_suffix('"'));
    let is_local = !block.lines().any(|line| line.starts_with("source = "));
    match name.and_then(|name| before.get(name)) {
      | Some(old) if is_local => {
        updated.push_str(&block.replacen(
          &format!("\nversion = \"{old}\"\n"),
          &format!("\nversion = \"{version}\"\n"),
          1,
        ));
      },
      | _ => updated.push_str(block),
    }
  }
  for (name, old) in &before {
    // Cargo adds the version to a dependency entry only when the name alone is ambiguous.
    updated = updated.replace(&format!(" \"{name} {old}\""), &format!(" \"{name} {version}\""));
  }
  require_locked_version(&updated, version)?;
  Ok(updated)
}

#[cfg(test)]
mod tests {
  use super::*;

  const MANIFEST_TEXT: &str = r#"# version = "0.1.0" in a comment
[workspace.package]
version = "0.1.0" # lockstep
rust-version = "1.95"

[workspace.dependencies]
fraktor-config-domain = { path = "crates/config/domain", version = "0.1.0" }
fraktor-config-port = { version = "0.1.0", path = "crates/config/port" }
other = { version = "0.1.0" }

[workspace.lints.rust]
version = "0.1.0"
"#;

  const LOCK_TEXT: &str = r#"# generated
version = 4

[[package]]
name = "fraktor-config-domain"
version = "0.1.0"

[[package]]
name = "fraktor-config-kernel"
version = "0.1.0"
dependencies = [
 "fraktor-config-domain",
]

[[package]]
name = "libc"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "00"
"#;

  fn version(text: &str) -> Version {
    text.parse().unwrap()
  }

  #[test]
  fn set_version_changes_only_lockstep_versions() {
    let updated = with_version(MANIFEST_TEXT, version("0.2.0")).unwrap();
    let changed: Vec<_> = MANIFEST_TEXT.lines().zip(updated.lines()).filter(|(a, b)| a != b).map(|(_, b)| b).collect();
    assert_eq!(
      changed,
      [
        r#"version = "0.2.0" # lockstep"#,
        r#"fraktor-config-domain = { path = "crates/config/domain", version = "0.2.0" }"#,
        r#"fraktor-config-port = { version = "0.2.0", path = "crates/config/port" }"#,
      ]
    );
    assert_eq!(updated.len(), MANIFEST_TEXT.len());
    assert_eq!(workspace_version(&updated).unwrap(), version("0.2.0"));
  }

  #[test]
  fn set_version_refuses_an_internal_dependency_without_a_version() {
    let bare = MANIFEST_TEXT.replace(r#"{ version = "0.1.0", path = "crates/config/port" }"#, r#"{ path = "p" }"#);
    assert!(with_version(&bare, version("0.2.0")).is_err());
  }

  #[test]
  fn a_lockfile_bump_leaves_registry_packages_alone() {
    let updated = with_locked_version(LOCK_TEXT, version("0.2.0")).unwrap();
    assert_eq!(updated.matches("version = \"0.2.0\"").count(), 2);
    assert!(updated.contains("name = \"libc\"\nversion = \"0.1.0\"\nsource"));
    require_locked_version(&updated, version("0.2.0")).unwrap();
    assert!(require_locked_version(LOCK_TEXT, version("0.2.0")).is_err());
  }

  #[test]
  fn a_lockfile_without_library_crates_is_an_error() {
    assert!(locked_versions("version = 4\n[[package]]\nname = \"libc\"\nversion = \"1.0.0\"\n").is_err());
  }
}
