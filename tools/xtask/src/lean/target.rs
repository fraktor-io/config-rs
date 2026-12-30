// SPDX-License-Identifier: Apache-2.0

//! `tools/lean/targets/<Name>.json`: what to translate for one Lean library, and where its proofs are.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{LEAN_DIR, TARGETS_DIR};
use crate::{error::Result, fail, files};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetFile {
  pub rust_paths: Vec<String>,
  pub src_dir: String,
  pub lean_paths: Vec<String>,
  /// Relative to `tools/lean`.
  pub axioms_file: String,
  pub extract: Extraction,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extraction {
  pub crate_dir: String,
  pub start_from: String,
  pub rustc_cap_lints: bool,
  pub cargo_args: Vec<String>,
  pub llbc_name: String,
  pub aeneas_flags: Vec<String>,
  pub generated_files: Vec<GeneratedFile>,
}

/// A file that Aeneas writes, and the copy of it that the proofs were written against.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedFile {
  pub generated: String,
  pub committed: String,
}

#[derive(Debug, Clone)]
pub struct Target {
  pub name: String,
  pub file: TargetFile,
}

impl Target {
  /// Every target, in the order of their names.
  pub fn load_all(root: &Path) -> Result<Vec<Self>> {
    let mut targets = Vec::new();
    for name in files::stems(&root.join(TARGETS_DIR), "json")? {
      let file = files::read_json(&root.join(format!("{TARGETS_DIR}/{name}.json")))?;
      targets.push(Self { name, file });
    }
    if targets.is_empty() {
      fail!("{TARGETS_DIR} holds no target");
    }
    Ok(targets)
  }

  pub fn axioms_path(&self, root: &Path) -> PathBuf {
    root.join(LEAN_DIR).join(&self.file.axioms_file)
  }

  pub fn generated_dir(&self, out_dir: &Path) -> PathBuf {
    out_dir.join(format!("gen_{}", self.name))
  }

  /// The arguments that make Charon translate the crate to LLBC.
  pub fn charon_args(&self, llbc: &Path) -> Vec<String> {
    let extract = &self.file.extract;
    let mut args = vec!["cargo".to_owned(), "--preset=aeneas".to_owned()];
    args.push(format!("--start-from={}", extract.start_from));
    if extract.rustc_cap_lints {
      args.push("--rustc-arg=--cap-lints=warn".to_owned());
    }
    args.extend(["--dest-file".to_owned(), llbc.display().to_string(), "--".to_owned()]);
    args.extend(extract.cargo_args.iter().cloned());
    args
  }

  /// The arguments that make Aeneas translate the LLBC to Lean.
  pub fn aeneas_args(&self, llbc: &Path, generated_dir: &Path) -> Vec<String> {
    let mut args: Vec<String> = ["-backend", "lean", "-no-progress-bar"].map(str::to_owned).into();
    args.extend(self.file.extract.aeneas_flags.iter().cloned());
    args.extend(["-dest".to_owned(), generated_dir.display().to_string(), llbc.display().to_string()]);
    args
  }
}

#[cfg(test)]
pub mod tests {
  use super::*;

  pub const TARGET_JSON: &str = r#"{
    "rust_paths": ["crates/config/domain/src/a.rs"],
    "src_dir": "product",
    "lean_paths": ["tools/lean/product/ConfigA.lean", "tools/lean/product/ConfigA/*"],
    "axioms_file": "product/ConfigA/Axioms.lean",
    "extract": {
      "crate_dir": "crates/config/domain",
      "start_from": "crate::a::f",
      "rustc_cap_lints": true,
      "cargo_args": ["--lib"],
      "llbc_name": "ConfigA.llbc",
      "aeneas_flags": ["-loops-to-rec", "-split-files"],
      "generated_files": [
        {"generated": "Funs.lean", "committed": "tools/lean/product/ConfigA/Funs.lean"},
        {"generated": "FunsExternal_Template.lean", "committed": "tools/lean/product/ConfigA/Template.lean"}
      ]
    }
  }"#;

  #[test]
  fn builds_the_charon_and_aeneas_command_lines() {
    let target = Target { name: "ConfigA".to_owned(), file: serde_json::from_str(TARGET_JSON).unwrap() };
    let llbc = Path::new("/out/ConfigA.llbc");
    assert_eq!(
      target.charon_args(llbc),
      [
        "cargo",
        "--preset=aeneas",
        "--start-from=crate::a::f",
        "--rustc-arg=--cap-lints=warn",
        "--dest-file",
        "/out/ConfigA.llbc",
        "--",
        "--lib",
      ]
    );
    assert_eq!(
      target.aeneas_args(llbc, Path::new("/out/gen_ConfigA")),
      [
        "-backend",
        "lean",
        "-no-progress-bar",
        "-loops-to-rec",
        "-split-files",
        "-dest",
        "/out/gen_ConfigA",
        "/out/ConfigA.llbc",
      ]
    );
  }

  #[test]
  fn an_unknown_key_is_an_error() {
    let misspelled = TARGET_JSON.replace("axioms_file", "axiom_file");
    assert!(serde_json::from_str::<TargetFile>(&misspelled).is_err());
  }
}
