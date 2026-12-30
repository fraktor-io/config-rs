// SPDX-License-Identifier: Apache-2.0

//! What crates.io needs from every library crate, checked before a release can need it.

use std::path::Path;

use crate::{
  cargo_files::{workspace_version, MANIFEST},
  error::{Error, Result},
  files,
  git::Git,
  version::Version,
  workspace::{is_library, Metadata, Package, LIBRARY_CRATES},
};

pub const REPOSITORY: &str = "https://github.com/fraktor-io/config-rs";
const LICENSE: &str = "Apache-2.0";
const PACKAGED_FILES: [&str; 3] = ["README.md", "LICENSE-APACHE", "NOTICE"];

pub fn check(root: &Path) -> Result<()> {
  let manifest = root.join(MANIFEST);
  let version = workspace_version(&files::read(&manifest)?)?;
  let metadata = Metadata::load(&manifest)?;
  let mut violations = violations(&metadata, version);
  violations.extend(python_files(&Git::new(root).present_files()?));
  Error::from_violations("check-packaging", &violations)?;
  println!("check-packaging: {} library crates are ready to publish at {version}", metadata.packages.len());
  Ok(())
}

/// The automation of this repository is Rust, so a Python file is always a mistake.
pub fn python_files(paths: &[String]) -> Vec<String> {
  let is_python = |path: &&String| Path::new(path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("py"));
  paths.iter().filter(is_python).map(|path| format!("{path}: Python files are not allowed; use tools/xtask")).collect()
}

fn violations(metadata: &Metadata, version: Version) -> Vec<String> {
  let mut found = Vec::new();
  for name in LIBRARY_CRATES {
    if !metadata.packages.iter().any(|package| package.name == name) {
      found.push(format!("{name}: missing from the workspace"));
    }
  }
  for package in &metadata.packages {
    if is_library(&package.name) {
      found.extend(package_violations(package, version).into_iter().map(|what| format!("{}: {what}", package.name)));
    } else {
      found.push(format!("{}: not a library crate that xtask knows how to release", package.name));
    }
  }
  found
}

fn package_violations(package: &Package, version: Version) -> Vec<String> {
  let mut found = Vec::new();
  let mut require = |holds: bool, what: String| {
    if !holds {
      found.push(what);
    }
  };
  let filled = |text: &Option<String>| text.as_deref().is_some_and(|text| !text.trim().is_empty());

  require(package.version == version.to_string(), format!("version {} is not {version}", package.version));
  require(package.license.as_deref() == Some(LICENSE), format!("license must be {LICENSE}"));
  require(package.repository.as_deref() == Some(REPOSITORY), format!("repository must be {REPOSITORY}"));
  require(package.readme.as_deref() == Some("README.md"), "readme must be README.md".to_owned());
  require(filled(&package.description), "description is empty".to_owned());
  require(!package.keywords.is_empty(), "keywords are empty".to_owned());
  require(!package.categories.is_empty(), "categories are empty".to_owned());
  require(package.publish.is_none(), "publish must stay enabled".to_owned());

  let dir = package.manifest_path.parent().unwrap_or(Path::new(""));
  for file in PACKAGED_FILES {
    require(dir.join(file).is_file(), format!("{file} is missing"));
  }
  for dependency in &package.dependencies {
    let is_internal = is_library(&dependency.name) && dependency.path.is_some();
    require(is_internal, format!("depends on `{}`, which is not a crate of this workspace", dependency.name));
  }
  found
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::*;
  use crate::workspace::Dependency;

  fn metadata(dir: &Path) -> Metadata {
    let package = |name: &str| {
      let crate_dir = dir.join(name);
      fs::create_dir_all(&crate_dir).unwrap();
      for file in PACKAGED_FILES {
        fs::write(crate_dir.join(file), "x").unwrap();
      }
      Package {
        name: name.to_owned(),
        version: "0.1.0".to_owned(),
        license: Some(LICENSE.to_owned()),
        repository: Some(REPOSITORY.to_owned()),
        description: Some("text".to_owned()),
        readme: Some("README.md".to_owned()),
        keywords: vec!["config".to_owned()],
        categories: vec!["config".to_owned()],
        publish: None,
        dependencies: Vec::new(),
        manifest_path: crate_dir.join("Cargo.toml"),
      }
    };
    Metadata { packages: LIBRARY_CRATES.map(package).to_vec() }
  }

  fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-packaging-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
  }

  #[test]
  fn a_complete_workspace_has_no_violation() {
    let dir = temp_dir("complete");
    assert_eq!(violations(&metadata(&dir), "0.1.0".parse().unwrap()), Vec::<String>::new());
    fs::remove_dir_all(dir).unwrap();
  }

  type Breakage = (&'static str, fn(&mut Package));

  #[test]
  fn every_broken_field_is_reported() {
    let dir = temp_dir("broken");
    let dependency = |name: &str, path: Option<&str>| Dependency {
      name: name.to_owned(),
      req: "^1".to_owned(),
      kind: Some("dev".to_owned()),
      path: path.map(Into::into),
    };
    let breakages: [Breakage; 8] = [
      ("version 0.0.9 is not 0.1.0", |p| p.version = "0.0.9".to_owned()),
      ("license must be", |p| p.license = Some("MIT".to_owned())),
      ("repository must be", |p| p.repository = None),
      ("readme must be", |p| p.readme = None),
      ("description is empty", |p| p.description = Some(" ".to_owned())),
      ("keywords are empty", |p| p.keywords.clear()),
      ("categories are empty", |p| p.categories.clear()),
      ("publish must stay enabled", |p| p.publish = Some(Vec::new())),
    ];
    for (message, break_it) in breakages {
      let mut metadata = metadata(&dir);
      break_it(&mut metadata.packages[1]);
      let found = violations(&metadata, "0.1.0".parse().unwrap());
      assert_eq!(found.len(), 1, "{found:?}");
      assert!(found[0].starts_with("fraktor-config-port: ") && found[0].contains(message), "{found:?}");
    }

    let mut metadata = metadata(&dir);
    metadata.packages[0].dependencies =
      vec![dependency("serde", None), dependency("fraktor-actor", Some("/x")), dependency("fraktor-config-port", None)];
    fs::remove_file(dir.join("fraktor-config-domain/NOTICE")).unwrap();
    let _ = metadata.packages.pop();
    let found = violations(&metadata, "0.1.0".parse().unwrap());
    assert_eq!(found.len(), 5, "{found:?}");
    fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn python_files_are_found_by_extension_only() {
    let paths = ["scripts/a.py", "docs/py", "b.PY", "c.pyx.md"].map(str::to_owned);
    assert_eq!(python_files(&paths).len(), 2);
  }
}
