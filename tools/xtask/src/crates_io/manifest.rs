// SPDX-License-Identifier: Apache-2.0

//! `release-manifest.json`: the digests that tie the published crates to the packages that were checked.

use std::{
  collections::{BTreeMap, BTreeSet},
  path::Path,
};

use serde::{Deserialize, Serialize};

use super::plan::{self, Layers};
use crate::{
  cargo_files::ROOT_LOCK,
  digest::Sha256Hex,
  error::{Error, Result},
  fail, files,
  version::Version,
  workspace::{is_library, Metadata},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseManifest {
  pub version: String,
  pub lockfile_sha256: Sha256Hex,
  pub layers: Layers,
  pub crates: BTreeMap<String, Sha256Hex>,
}

impl ReleaseManifest {
  /// Digests the lockfile and the package of every crate in `crates_dir`.
  pub fn record(metadata: &Metadata, version: Version, lockfile: &Path, crates_dir: &Path) -> Result<Self> {
    let layers = plan::layers(metadata)?;
    let mut crates = BTreeMap::new();
    for name in layers.iter().flatten() {
      let _ =
        crates.insert(name.clone(), Sha256Hex::of_file(&crates_dir.join(archive_name(name, &version.to_string())))?);
    }
    let manifest =
      Self { version: version.to_string(), lockfile_sha256: Sha256Hex::of_file(lockfile)?, layers, crates };
    manifest.verify_workspace(metadata)?;
    Ok(manifest)
  }

  pub fn load(path: &Path) -> Result<Self> {
    let manifest: Self = files::read_json(path)?;
    manifest.check_shape().map_err(|error| Error::at_path(path, error))?;
    Ok(manifest)
  }

  /// The names become file names and command arguments, so only the crates of this repository are accepted.
  fn check_shape(&self) -> Result<()> {
    let _: Version = self.version.parse()?;
    let ordered: Vec<&String> = self.ordered().collect();
    let unique: BTreeSet<&String> = ordered.iter().copied().collect();
    if ordered.is_empty() || unique.len() != ordered.len() || !unique.iter().copied().eq(self.crates.keys()) {
      fail!("the layers and the digests must list the same crates once");
    }
    match ordered.into_iter().find(|name| !is_library(name)) {
      | Some(name) => Err(Error::new(format!("`{name}` is not a library crate of this repository"))),
      | None => Ok(()),
    }
  }

  pub fn save(&self, path: &Path) -> Result<()> {
    let json = serde_json::to_string_pretty(self).map_err(|error| Error::at_path(path, error))?;
    files::write_atomic(path, format!("{json}\n").as_bytes())
  }

  /// The crates in the order of publishing.
  pub fn ordered(&self) -> impl Iterator<Item = &String> {
    self.layers.iter().flatten()
  }

  /// The archive of `name` below `crates_dir`, whose digest must match.
  pub fn verify_crate(&self, name: &str, crates_dir: &Path) -> Result<()> {
    let Some(expected) = self.crates.get(name) else { fail!("the release manifest has no crate `{name}`") };
    expected.verify_file(&crates_dir.join(archive_name(name, &self.version)))
  }

  /// Requires `crates_dir` to hold the recorded packages and no other.
  pub fn verify_crates(&self, crates_dir: &Path) -> Result<()> {
    for name in self.ordered() {
      self.verify_crate(name, crates_dir)?;
    }
    let found = files::stems(crates_dir, "crate")?;
    if found.len() != self.crates.len() {
      fail!("{} holds {} packages, but the manifest lists {}", crates_dir.display(), found.len(), self.crates.len());
    }
    Ok(())
  }

  /// Requires the workspace to have the recorded crates, versions, and layers.
  pub fn verify_workspace(&self, metadata: &Metadata) -> Result<()> {
    if plan::layers(metadata)? != self.layers {
      fail!("the workspace does not have the publish order of the release manifest");
    }
    match metadata.packages.iter().find(|package| package.version != self.version) {
      | Some(package) => {
        Err(Error::new(format!("{} is at {}, not at {}", package.name, package.version, self.version)))
      },
      | None => Ok(()),
    }
  }
}

pub fn archive_name(name: &str, version: &str) -> String {
  format!("{name}-{version}.crate")
}

/// Copies `Cargo.lock` from `source_dir` to `destination` when its digest is `expected`.
pub fn copy_lock(source_dir: &Path, destination: &Path, expected: &Sha256Hex) -> Result<()> {
  let source = source_dir.join(ROOT_LOCK);
  let content = files::read(&source)?;
  let actual = Sha256Hex::of_bytes(content.as_bytes());
  if actual != *expected {
    return Err(Error::at_path(&source, format!("SHA-256 mismatch: expected {expected}, got {actual}")));
  }
  files::write_atomic(destination, content.as_bytes())
}

#[cfg(test)]
mod tests {
  use std::{fs, path::PathBuf};

  use super::*;

  fn metadata(version: &str) -> Metadata {
    let package = |name: &str, dependencies: &[&str]| {
      let dependencies: Vec<_> = dependencies
        .iter()
        .map(|name| serde_json::json!({"name": name, "req": "^0.1.0", "kind": null, "path": "/x"}))
        .collect();
      serde_json::json!({
        "name": name, "version": version, "manifest_path": "/x/Cargo.toml", "dependencies": dependencies,
      })
    };
    let packages = [package("fraktor-config-kernel", &["fraktor-config-port"]), package("fraktor-config-port", &[])];
    Metadata::parse(&serde_json::json!({ "packages": packages }).to_string()).unwrap()
  }

  fn bundle(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-manifest-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("crates")).unwrap();
    fs::write(dir.join("Cargo.lock"), "lock").unwrap();
    fs::write(dir.join("crates/fraktor-config-port-0.1.0.crate"), "port").unwrap();
    fs::write(dir.join("crates/fraktor-config-kernel-0.1.0.crate"), "kernel").unwrap();
    dir
  }

  fn record(dir: &Path) -> ReleaseManifest {
    let version = "0.1.0".parse().unwrap();
    ReleaseManifest::record(&metadata("0.1.0"), version, &dir.join("Cargo.lock"), &dir.join("crates")).unwrap()
  }

  #[test]
  fn a_recorded_manifest_round_trips_and_verifies() {
    let dir = bundle("round-trip");
    let path = dir.join("release-manifest.json");
    record(&dir).save(&path).unwrap();
    let manifest = ReleaseManifest::load(&path).unwrap();
    assert_eq!(manifest, record(&dir));
    assert_eq!(manifest.ordered().collect::<Vec<_>>(), ["fraktor-config-port", "fraktor-config-kernel"]);
    assert_eq!(manifest.crates["fraktor-config-port"], Sha256Hex::of_bytes(b"port"));
    manifest.verify_crates(&dir.join("crates")).unwrap();
    manifest.verify_workspace(&metadata("0.1.0")).unwrap();
    assert!(manifest.verify_workspace(&metadata("0.2.0")).is_err());
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn changed_missing_and_extra_packages_are_errors() {
    let dir = bundle("tampered");
    let manifest = record(&dir);
    let crates = dir.join("crates");
    fs::write(crates.join("fraktor-config-port-0.1.0.crate"), "changed").unwrap();
    assert!(manifest.verify_crates(&crates).unwrap_err().to_string().contains("SHA-256 mismatch"));
    fs::remove_file(crates.join("fraktor-config-port-0.1.0.crate")).unwrap();
    assert!(manifest.verify_crates(&crates).is_err());
    fs::write(crates.join("fraktor-config-port-0.1.0.crate"), "port").unwrap();
    fs::write(crates.join("other-0.1.0.crate"), "other").unwrap();
    assert!(manifest.verify_crates(&crates).is_err());
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn a_manifest_with_a_foreign_or_repeated_crate_is_refused() {
    let dir = bundle("shape");
    let good = record(&dir);
    let digest = Sha256Hex::of_bytes(b"x");
    let mut foreign = good.clone();
    foreign.layers.push(vec!["../evil".to_owned()]);
    let _ = foreign.crates.insert("../evil".to_owned(), digest);
    let mut repeated = good.clone();
    repeated.layers.push(vec!["fraktor-config-port".to_owned()]);
    let mut unlisted = good;
    let _ = unlisted.layers.pop();
    for bad in [foreign, repeated, unlisted] {
      let path = dir.join("bad.json");
      bad.save(&path).unwrap();
      assert!(ReleaseManifest::load(&path).is_err(), "{bad:?}");
    }
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn copy_lock_writes_only_verified_content() {
    let dir = bundle("lock");
    let target = dir.join("out/Cargo.lock");
    assert!(copy_lock(&dir, &target, &Sha256Hex::of_bytes(b"other")).is_err());
    assert!(!target.exists());
    copy_lock(&dir, &target, &Sha256Hex::of_bytes(b"lock")).unwrap();
    assert_eq!(fs::read_to_string(target).unwrap(), "lock");
    fs::remove_dir_all(dir).unwrap();
  }
}
