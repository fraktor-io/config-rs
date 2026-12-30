// SPDX-License-Identifier: Apache-2.0

//! Downloads, verifies, and unpacks the pinned Aeneas release.
//!
//! `x86_64` takes both archives from the public OCI package on GHCR, through the pinned manifest digest. `aarch64`
//! takes them from the upstream GitHub release. Either way nothing is unpacked before its SHA-256 matches, and an
//! archive that is already present with the pinned SHA-256 is not downloaded again.

use std::{
  fs,
  path::{Path, PathBuf},
  process::Command,
};

use serde::Deserialize;

use crate::{
  digest::Sha256Hex,
  error::{Error, Result},
  fail, files, http, process,
};

const REGISTRY: &str = "https://ghcr.io";
const UPSTREAM: &str = "https://github.com/AeneasVerif/aeneas/releases/download";
const MANIFEST_TYPE: &str = "application/vnd.oci.image.manifest.v1+json";
const LEAN_BUILD_DIR: &str = "backends/lean/.lake/build";

/// Reads a pin, usually from an environment variable of the workflow.
type Pins<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Archive {
  name: String,
  sha256: Sha256Hex,
  /// Relative to the Aeneas directory.
  unpack_to: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
  Ghcr { repository: String, manifest_digest: Sha256Hex },
  Upstream { tag: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
  archives: [Archive; 2],
  source: Source,
}

impl Release {
  fn select(arch: &str, pins: Pins<'_>) -> Result<Self> {
    let pin = |key: &str| {
      let value = pins(key).filter(|value| !value.trim().is_empty());
      value.ok_or_else(|| Error::new(format!("the environment variable {key} is missing or empty")))
    };
    let digest = |key: &str| pin(key)?.parse::<Sha256Hex>().map_err(|error| error.within(key));
    let (arch, suffix) = match arch {
      | "x86_64" => ("x86_64", ""),
      | "aarch64" | "arm64" => ("aarch64", "_ARM64"),
      | other => fail!("no Aeneas release for the architecture `{other}`"),
    };
    let source = if arch == "x86_64" {
      let pinned = pin("AENEAS_GHCR_MANIFEST_DIGEST")?;
      let digest = pinned.strip_prefix("sha256:").unwrap_or_default().parse();
      let manifest_digest = digest.map_err(|error: Error| error.within("AENEAS_GHCR_MANIFEST_DIGEST"))?;
      Source::Ghcr { repository: pin("AENEAS_GHCR_REPO")?, manifest_digest }
    } else {
      Source::Upstream { tag: pin("AENEAS_RELEASE_TAG")? }
    };
    let archives = [
      Archive {
        name: format!("aeneas-linux-{arch}.tar.gz"),
        sha256: digest(&format!("AENEAS_SHA256{suffix}"))?,
        unpack_to: PathBuf::new(),
      },
      Archive {
        name: format!("lean-build-aeneas-{arch}-unknown-linux-gnu.tar.gz"),
        sha256: digest(&format!("AENEAS_LEAN_BUILD_SHA256{suffix}"))?,
        unpack_to: LEAN_BUILD_DIR.into(),
      },
    ];
    Ok(Self { archives, source })
  }

  fn fetch(&self, download_dir: &Path) -> Result<()> {
    files::create_dir(download_dir)?;
    let is_present = |archive: &&Archive| archive.sha256.verify_file(&download_dir.join(&archive.name)).is_ok();
    let missing: Vec<&Archive> = self.archives.iter().filter(|archive| !is_present(archive)).collect();
    if missing.is_empty() {
      return Ok(());
    }
    match &self.source {
      | Source::Ghcr { repository, manifest_digest } => {
        let authorization = format!("Authorization: Bearer {}", pull_token(repository)?);
        let manifest_url = format!("{REGISTRY}/v2/{repository}/manifests/sha256:{manifest_digest}");
        let accept = format!("Accept: {MANIFEST_TYPE}");
        let manifest = http::get(&manifest_url, &[&authorization, &accept], None)?;
        if manifest.status != 200 {
          fail!("{manifest_url}: HTTP status {}", manifest.status);
        }
        check_manifest(&manifest.body, manifest_digest, &self.archives)?;
        for archive in missing {
          let blob = format!("{REGISTRY}/v2/{repository}/blobs/sha256:{}", archive.sha256);
          download(&blob, &[&authorization], archive, download_dir)?;
        }
      },
      | Source::Upstream { tag } => {
        for archive in missing {
          download(&format!("{UPSTREAM}/{tag}/{}", archive.name), &[], archive, download_dir)?;
        }
      },
    }
    Ok(())
  }

  fn unpack(&self, download_dir: &Path, aeneas_dir: &Path) -> Result<()> {
    for archive in &self.archives {
      let target = aeneas_dir.join(&archive.unpack_to);
      files::create_dir(&target)?;
      process::run(Command::new("tar").arg("-xzf").arg(download_dir.join(&archive.name)).arg("-C").arg(&target))?;
    }
    Ok(())
  }
}

/// The file gets its final name only after its SHA-256 matches.
fn download(url: &str, headers: &[&str], archive: &Archive, download_dir: &Path) -> Result<()> {
  println!("downloading {}", archive.name);
  let partial = download_dir.join(format!("{}.part", archive.name));
  let target = download_dir.join(&archive.name);
  let result = http::download(url, headers, &partial)
    .and_then(|()| archive.sha256.verify_file(&partial))
    .and_then(|()| fs::rename(&partial, &target).map_err(|error| Error::at_path(&target, error)));
  if result.is_err() {
    let _ = fs::remove_file(&partial);
  }
  result
}

/// An anonymous token: the package is public, but GHCR still wants one.
fn pull_token(repository: &str) -> Result<String> {
  #[derive(Deserialize)]
  struct Token {
    token: String,
  }
  let url = format!("{REGISTRY}/token?service=ghcr.io&scope=repository:{repository}:pull");
  let response = http::get(&url, &[], None)?;
  match serde_json::from_slice::<Token>(&response.body) {
    | Ok(Token { token }) if response.status == 200 && !token.is_empty() => Ok(token),
    | _ => Err(Error::new(format!("{url}: no pull token (HTTP status {})", response.status))),
  }
}

/// Requires the pinned manifest, and in it the pinned digest for the name of each archive.
fn check_manifest(raw: &[u8], expected: &Sha256Hex, archives: &[Archive]) -> Result<()> {
  #[derive(Deserialize)]
  struct Manifest {
    layers: Vec<Layer>,
  }
  #[derive(Deserialize)]
  struct Layer {
    digest: String,
    #[serde(default)]
    annotations: Annotations,
  }
  #[derive(Default, Deserialize)]
  struct Annotations {
    #[serde(rename = "org.opencontainers.image.title")]
    title: Option<String>,
  }

  let actual = Sha256Hex::of_bytes(raw);
  if actual != *expected {
    fail!("the OCI manifest does not match its pin: expected {expected}, got {actual}");
  }
  let manifest: Manifest =
    serde_json::from_slice(raw).map_err(|error| Error::new(format!("unreadable OCI manifest: {error}")))?;
  for archive in archives {
    let layer = manifest.layers.iter().find(|layer| layer.annotations.title.as_ref() == Some(&archive.name));
    let digest = layer.map(|layer| layer.digest.as_str());
    if digest != Some(&format!("sha256:{}", archive.sha256)) {
      fail!("the OCI manifest lists {} as {digest:?}, not sha256:{}", archive.name, archive.sha256);
    }
  }
  Ok(())
}

/// Puts the release for `arch` into `aeneas_dir`, with `download_dir` as the cache of the archives.
pub fn fetch(download_dir: &Path, aeneas_dir: &Path, arch: &str, pins: Pins<'_>) -> Result<()> {
  let release = Release::select(arch, pins)?;
  release.fetch(download_dir)?;
  release.unpack(download_dir, aeneas_dir)?;
  for archive in &release.archives {
    println!("{}: sha256:{} OK", archive.name, archive.sha256);
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  fn hex(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
  }

  fn pins(key: &str) -> Option<String> {
    Some(match key {
      | "AENEAS_SHA256" => hex('a'),
      | "AENEAS_LEAN_BUILD_SHA256" => hex('b'),
      | "AENEAS_SHA256_ARM64" => hex('c'),
      | "AENEAS_LEAN_BUILD_SHA256_ARM64" => hex('d'),
      | "AENEAS_GHCR_REPO" => "owner/mirror".to_owned(),
      | "AENEAS_GHCR_MANIFEST_DIGEST" => format!("sha256:{}", hex('e')),
      | "AENEAS_RELEASE_TAG" => "nightly".to_owned(),
      | _ => return None,
    })
  }

  #[test]
  fn each_architecture_has_its_source_and_pins() {
    let release = Release::select("x86_64", &pins).unwrap();
    assert_eq!(release.archives[0].name, "aeneas-linux-x86_64.tar.gz");
    assert_eq!(release.archives[0].sha256.as_str(), hex('a'));
    assert_eq!(release.archives[1].unpack_to, Path::new(LEAN_BUILD_DIR));
    assert!(matches!(release.source, Source::Ghcr { .. }));

    let release = Release::select("aarch64", &pins).unwrap();
    assert_eq!(release.archives[1].name, "lean-build-aeneas-aarch64-unknown-linux-gnu.tar.gz");
    assert_eq!(release.archives[1].sha256.as_str(), hex('d'));
    assert_eq!(release.source, Source::Upstream { tag: "nightly".to_owned() });

    assert!(Release::select("riscv64", &pins).is_err());
  }

  #[test]
  fn a_missing_or_malformed_pin_is_an_error() {
    for broken in ["AENEAS_SHA256", "AENEAS_GHCR_REPO", "AENEAS_GHCR_MANIFEST_DIGEST"] {
      let without = |key: &str| pins(key).filter(|_| key != broken);
      assert!(Release::select("x86_64", &without).is_err(), "{broken}");
    }
    let untyped = |key: &str| if key == "AENEAS_GHCR_MANIFEST_DIGEST" { Some(hex('e')) } else { pins(key) };
    assert!(Release::select("x86_64", &untyped).is_err());
  }

  #[test]
  fn the_manifest_must_match_its_digest_and_name_both_archives() {
    let archives = Release::select("x86_64", &pins).unwrap().archives;
    let manifest = |second: &str| {
      format!(
        r#"{{"layers": [
          {{"digest": "sha256:{}", "annotations": {{"org.opencontainers.image.title": "{}"}}}},
          {{"digest": "sha256:{second}", "annotations": {{"org.opencontainers.image.title": "{}"}}}}]}}"#,
        hex('a'),
        archives[0].name,
        archives[1].name
      )
      .into_bytes()
    };
    let good = manifest(&hex('b'));
    check_manifest(&good, &Sha256Hex::of_bytes(&good), &archives).unwrap();
    assert!(check_manifest(&good, &Sha256Hex::of_bytes(b"other"), &archives).is_err());
    let swapped = manifest(&hex('f'));
    assert!(check_manifest(&swapped, &Sha256Hex::of_bytes(&swapped), &archives).is_err());
  }

  #[test]
  fn cached_archives_are_unpacked_without_a_download() {
    let dir = std::env::temp_dir().join(format!("xtask-aeneas-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let cache = dir.join("cache");
    fs::create_dir_all(&cache).unwrap();
    for (name, file) in [("aeneas-linux-x86_64", "charon"), ("lean-build-aeneas-x86_64-unknown-linux-gnu", "lib")] {
      fs::write(dir.join(file), file).unwrap();
      let archive = cache.join(format!("{name}.tar.gz"));
      process::run(Command::new("tar").arg("-czf").arg(archive).arg("-C").arg(&dir).arg(file)).unwrap();
    }
    let sha = |name: &str| Sha256Hex::of_file(&cache.join(name)).unwrap().to_string();
    let cached = |key: &str| match key {
      | "AENEAS_SHA256" => Some(sha("aeneas-linux-x86_64.tar.gz")),
      | "AENEAS_LEAN_BUILD_SHA256" => Some(sha("lean-build-aeneas-x86_64-unknown-linux-gnu.tar.gz")),
      | _ => pins(key),
    };
    fetch(&cache, &dir.join("aeneas"), "x86_64", &cached).unwrap();
    assert!(dir.join("aeneas/charon").is_file());
    assert!(dir.join("aeneas").join(LEAN_BUILD_DIR).join("lib").is_file());
    fs::remove_dir_all(dir).unwrap();
  }
}
