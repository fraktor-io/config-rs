// SPDX-License-Identifier: Apache-2.0

//! The library crates of the workspace, as Cargo reports them.

use std::{
  path::{Path, PathBuf},
  process::Command,
};

use serde::Deserialize;

use crate::{
  error::{Error, Result},
  process,
};

/// The crates that every release publishes in lockstep.
pub const LIBRARY_CRATES: [&str; 5] = [
  "fraktor-config-domain",
  "fraktor-config-port",
  "fraktor-config-kernel",
  "fraktor-config-adaptor-std",
  "fraktor-config",
];

pub fn is_library(name: &str) -> bool {
  LIBRARY_CRATES.contains(&name)
}

/// The part of `cargo metadata` that the checks read.
#[derive(Debug, Clone, Deserialize)]
pub struct Metadata {
  pub packages: Vec<Package>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Package {
  pub name: String,
  pub version: String,
  pub license: Option<String>,
  pub repository: Option<String>,
  pub description: Option<String>,
  pub readme: Option<String>,
  #[serde(default)]
  pub keywords: Vec<String>,
  #[serde(default)]
  pub categories: Vec<String>,
  /// `None` publishes to any registry, and an empty list is `publish = false`.
  pub publish: Option<Vec<String>>,
  #[serde(default)]
  pub dependencies: Vec<Dependency>,
  pub manifest_path: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Dependency {
  pub name: String,
  pub req: String,
  /// `None` is a normal dependency; the others are `dev` and `build`.
  pub kind: Option<String>,
  pub path: Option<PathBuf>,
}

impl Dependency {
  pub fn is_dev(&self) -> bool {
    self.kind.as_deref() == Some("dev")
  }
}

impl Metadata {
  pub fn load(manifest_path: &Path) -> Result<Self> {
    let mut command = Command::new("cargo");
    let _ = command.args(["metadata", "--no-deps", "--format-version", "1", "--manifest-path"]).arg(manifest_path);
    Self::parse(&process::capture_text(&mut command)?)
  }

  pub fn parse(json: &str) -> Result<Self> {
    serde_json::from_str(json).map_err(|error| Error::new(format!("unreadable cargo metadata: {error}")))
  }
}
