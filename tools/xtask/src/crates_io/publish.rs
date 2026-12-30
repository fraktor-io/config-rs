// SPDX-License-Identifier: Apache-2.0

//! The publish loop. A run that stopped half way can be repeated: a crate that is already on crates.io with the
//! recorded checksum is skipped.

use std::{
  path::{Path, PathBuf},
  process::Command,
  time::Duration,
};

use super::{
  manifest::{archive_name, ReleaseManifest},
  registry::{Expected, Registry, Status},
};
use crate::{
  digest::Sha256Hex,
  error::{Error, Result},
  fail,
  git::Git,
  process,
  workspace::Metadata,
};

/// How long to wait for crates.io to serve one uploaded crate.
///
/// The waits for all five crates have to fit into the 30 minutes that a Trusted Publishing token is valid.
pub const CONFIRM_BUDGET: Duration = Duration::from_secs(5 * 60);

/// Uploads one crate.
pub type Upload<'a> = &'a dyn Fn(&str) -> Result<()>;

/// Publishes the crates layer by layer, and moves on only when crates.io serves the crate with its checksum.
///
/// Returns the names of the crates that this run uploaded.
pub fn run<'a>(manifest: &'a ReleaseManifest, registry: &Registry<'_>, upload: Upload<'_>) -> Result<Vec<&'a str>> {
  let mut uploaded = Vec::new();
  for name in manifest.ordered() {
    let expected = Expected { name, version: &manifest.version, sha256: &manifest.crates[name] };
    if registry.status(expected)? == Status::Absent {
      println!("publishing {name} {}", manifest.version);
      upload(name)?;
      uploaded.push(name.as_str());
    } else {
      println!("{name} {} is already uploaded", manifest.version);
    }
    registry.confirm(expected, CONFIRM_BUDGET)?;
  }
  Ok(uploaded)
}

/// Requires crates.io to serve every crate of the manifest with its checksum.
pub fn confirm_all(manifest: &ReleaseManifest, registry: &Registry<'_>, budget: Duration) -> Result<()> {
  for name in manifest.ordered() {
    registry.confirm(Expected { name, version: &manifest.version, sha256: &manifest.crates[name] }, budget)?;
  }
  Ok(())
}

/// The checkout that `cargo publish` packages, and the packages that were sealed before.
pub struct ReleaseSource {
  pub manifest_path: PathBuf,
  pub lockfile: PathBuf,
  pub crates_dir: PathBuf,
}

impl ReleaseSource {
  /// Requires the checkout to be the release commit with the sealed lockfile and the sealed crates.
  pub fn verify(&self, manifest: &ReleaseManifest, sha: &str) -> Result<()> {
    let directory = self.manifest_path.parent().filter(|parent| !parent.as_os_str().is_empty());
    let directory = directory.unwrap_or(Path::new("."));
    let git = Git::new(directory);
    if git.commit("HEAD")? != git.commit(sha)? {
      fail!("{} is not a checkout of {sha}", directory.display());
    }
    let resolved = |path: &Path| path.canonicalize().map_err(|error| Error::at_path(path, error));
    if resolved(&self.lockfile)? != resolved(&directory.join("Cargo.lock"))? {
      fail!("{} is not the lockfile that Cargo reads for {}", self.lockfile.display(), self.manifest_path.display());
    }
    manifest.lockfile_sha256.verify_file(&self.lockfile)?;
    manifest.verify_workspace(&Metadata::load(&self.manifest_path)?)?;
    manifest.verify_crates(&self.crates_dir)
  }

  fn cargo(&self, command: &str, name: &str) -> Command {
    let mut cargo = Command::new("cargo");
    let _ =
      cargo.args([command, "--no-verify", "--locked", "--manifest-path"]).arg(&self.manifest_path).args(["-p", name]);
    cargo
  }

  /// Packages the crate again and uploads it only when the result is the sealed package. An upload cannot be undone.
  pub fn upload(&self, manifest: &ReleaseManifest, name: &str) -> Result<()> {
    manifest.verify_crate(name, &self.crates_dir)?;
    let target_dir = std::env::temp_dir().join(format!("xtask-publish-{}", std::process::id()));
    process::run(self.cargo("package", name).arg("--target-dir").arg(&target_dir))?;
    let repackaged = target_dir.join("package").join(archive_name(name, &manifest.version));
    let digest = Sha256Hex::of_file(&repackaged)?;
    if digest != manifest.crates[name] {
      fail!("{name}: the package of this checkout has SHA-256 {digest}, not the sealed {}", manifest.crates[name]);
    }
    process::run(&mut self.cargo("publish", name))
  }
}

#[cfg(test)]
mod tests {
  use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
  };

  use super::{
    super::registry::tests::{api_body, index_line},
    *,
  };

  fn manifest() -> ReleaseManifest {
    let digest = |name: &str| Sha256Hex::of_bytes(name.as_bytes());
    let names = ["fraktor-config-domain", "fraktor-config-port", "fraktor-config-kernel"];
    ReleaseManifest {
      version: "0.1.0".to_owned(),
      lockfile_sha256: digest("lock"),
      layers: vec![vec![names[0].to_owned(), names[1].to_owned()], vec![names[2].to_owned()]],
      crates: names.iter().map(|&name| (name.to_owned(), digest(name))).collect::<BTreeMap<_, _>>(),
    }
  }

  /// A crates.io that serves the crates in `published`, each with the digest of `content`.
  fn publish(published: &[(&str, &str)], refuse: Option<&str>) -> (Result<Vec<String>>, Vec<String>) {
    let manifest = manifest();
    let served: RefCell<BTreeMap<String, Sha256Hex>> = RefCell::new(
      published.iter().map(|(name, content)| ((*name).to_owned(), Sha256Hex::of_bytes(content.as_bytes()))).collect(),
    );
    let attempts = RefCell::new(Vec::new());
    let get = |url: &str| {
      let mut parts = url.rsplit('/');
      let last = parts.next().unwrap();
      let (name, is_api) = if last == "0.1.0" { (parts.next().unwrap(), true) } else { (last, false) };
      let body =
        served.borrow().get(name).map(|sha| if is_api { api_body(last, sha) } else { index_line("0.1.0", sha) });
      Ok(body.map_or((404, Vec::new()), |body| (200, body.into_bytes())))
    };
    let upload = |name: &str| {
      attempts.borrow_mut().push(name.to_owned());
      if refuse == Some(name) {
        fail!("upload refused");
      }
      let _ = served.borrow_mut().insert(name.to_owned(), manifest.crates[name].clone());
      Ok(())
    };
    let result = run(&manifest, &Registry { get: &get, sleep: &|_| {}, elapsed: &|| Duration::ZERO }, &upload);
    let result = result.map(|names| names.into_iter().map(str::to_owned).collect());
    (result, attempts.into_inner())
  }

  #[test]
  fn publishes_in_dependency_order() {
    let (result, _) = publish(&[], None);
    assert_eq!(result.unwrap(), ["fraktor-config-domain", "fraktor-config-port", "fraktor-config-kernel"]);
  }

  #[test]
  fn a_repeated_run_uploads_only_what_is_missing() {
    let (result, _) = publish(&[("fraktor-config-domain", "fraktor-config-domain")], None);
    assert_eq!(result.unwrap(), ["fraktor-config-port", "fraktor-config-kernel"]);
    let all: BTreeSet<_> = manifest().ordered().cloned().collect();
    let all: Vec<_> = all.iter().map(|name| (name.as_str(), name.as_str())).collect();
    assert_eq!(publish(&all, None).0.unwrap(), Vec::<String>::new());
  }

  #[test]
  fn a_foreign_checksum_stops_the_run_before_any_later_upload() {
    let (result, attempts) = publish(&[("fraktor-config-port", "someone else")], None);
    assert!(result.unwrap_err().to_string().contains("serves SHA-256"));
    assert_eq!(attempts, ["fraktor-config-domain"]);
  }

  #[test]
  fn a_failed_upload_stops_the_run() {
    let (result, attempts) = publish(&[], Some("fraktor-config-port"));
    assert!(result.is_err());
    assert_eq!(attempts, ["fraktor-config-domain", "fraktor-config-port"]);
  }
}
