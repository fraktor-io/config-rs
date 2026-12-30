// SPDX-License-Identifier: Apache-2.0

//! From the Rust code to checked proofs: extract, compare, build, and inspect the axioms.

use std::{
  path::{Path, PathBuf},
  process::Command,
};

use super::{axioms, target::Target, LEAN_DIR};
use crate::{
  error::{Error, Result},
  fail, files, process,
  source_text::lean_code,
};

fn absolute(path: &Path) -> Result<PathBuf> {
  std::path::absolute(path).map_err(|error| Error::at_path(path, error))
}

/// A `lake` command in `tools/lean`.
///
/// Aeneas precompiles its modules unless `CI` is set, and Lake rebuilds all of them when that choice differs from
/// the one behind the published build.
fn lake(root: &Path, args: &[&str]) -> Command {
  let mut command = Command::new("lake");
  let _ = command.current_dir(root.join(LEAN_DIR)).env_remove("CI").args(args);
  command
}

/// Removes what `cargo run` and rustup set for this tool. Charon selects its own toolchain.
fn without_cargo_environment(command: &mut Command) -> &mut Command {
  command.env_remove("RUSTUP_TOOLCHAIN").env_remove("CARGO").env_remove("LD_LIBRARY_PATH")
}

/// Installs the Rust toolchain that this release of Charon was built for.
pub fn install_charon_toolchain(aeneas_dir: &Path) -> Result<()> {
  let path = aeneas_dir.join("rust-toolchain");
  let file: toml::Table = files::read(&path)?.parse().map_err(|error| Error::at_path(&path, error))?;
  let channel = file.get("toolchain").and_then(|toolchain| toolchain.get("channel")).and_then(toml::Value::as_str);
  let channel = channel.ok_or_else(|| Error::at_path(&path, "no toolchain.channel"))?;
  let components = ["--component", "rustc-dev,rust-src,llvm-tools"];
  process::run(
    Command::new("rustup")
      .args(["toolchain", "install", channel, "--profile", "minimal", "--no-self-update"])
      .args(components),
  )
}

/// Regenerates the Lean of every target into `out_dir`.
pub fn extract(root: &Path, out_dir: &Path, aeneas_dir: &Path) -> Result<()> {
  let (out_dir, aeneas_dir) = (absolute(out_dir)?, absolute(aeneas_dir)?);
  files::create_dir(&out_dir)?;
  for target in Target::load_all(root)? {
    println!("extracting {}", target.name);
    let extract = &target.file.extract;
    let llbc = out_dir.join(&extract.llbc_name);
    process::run(
      without_cargo_environment(&mut Command::new(aeneas_dir.join("charon")))
        .current_dir(root.join(&extract.crate_dir))
        .args(target.charon_args(&llbc)),
    )?;
    let generated = target.generated_dir(&out_dir);
    process::run(
      Command::new(aeneas_dir.join("aeneas")).current_dir(&out_dir).args(target.aeneas_args(&llbc, &generated)),
    )?;
  }
  Ok(())
}

/// Fails with the difference when the regenerated Lean is not the committed Lean.
pub fn diff(root: &Path, out_dir: &Path, diff_file: Option<&Path>) -> Result<()> {
  let mut difference = String::new();
  let mut stale = Vec::new();
  for target in Target::load_all(root)? {
    let generated_dir = target.generated_dir(&absolute(out_dir)?);
    for file in &target.file.extract.generated_files {
      let (committed, generated) = (root.join(&file.committed), generated_dir.join(&file.generated));
      if files::read(&committed)? != files::read(&generated)? {
        let mut command = Command::new("git");
        let _ = command.args(["diff", "--no-index", "--no-color", "--"]).args([&committed, &generated]);
        difference.push_str(&process::capture_combined(&mut command)?.1);
        stale.push(format!("{} is stale", file.committed));
      }
    }
  }
  if let Some(path) = diff_file {
    files::write_atomic(path, difference.as_bytes())?;
  }
  Error::from_violations("lean-verify diff", &stale)?;
  println!("lean-verify diff: the committed Lean is current");
  Ok(())
}

/// Copies the regenerated Lean over the committed Lean, so that the proofs are checked against the current Rust code.
pub fn sync_generated(root: &Path, out_dir: &Path) -> Result<()> {
  for target in Target::load_all(root)? {
    let generated_dir = target.generated_dir(out_dir);
    for file in &target.file.extract.generated_files {
      // Aeneas writes a template for external definitions, and the committed file is its hand-written completion.
      if file.generated.ends_with("_Template.lean") {
        continue;
      }
      let (generated, committed) = (generated_dir.join(&file.generated), root.join(&file.committed));
      // Lake compares modification times, so an unchanged file stays untouched.
      if files::read(&generated)? != files::read(&committed)? {
        files::copy(&generated, &committed)?;
        println!("updated {}", file.committed);
      }
    }
  }
  Ok(())
}

pub fn build(root: &Path) -> Result<()> {
  let targets = Target::load_all(root)?;
  let names: Vec<&str> = targets.iter().map(|target| target.name.as_str()).collect();
  println!("lake build {}", names.join(" "));
  process::run(lake(root, &["build"]).args(&names))
}

/// Requires every theorem that the `Axioms.lean` files list to rest on Lean's three standard axioms alone.
pub fn verify_axioms(root: &Path) -> Result<()> {
  let mut violations = Vec::new();
  let mut theorems = 0;
  let targets = Target::load_all(root)?;
  for target in &targets {
    let requested = axioms::requested(&lean_code(&files::read(&target.axioms_path(root))?));
    let (succeeded, output) = process::capture_combined(&mut lake(root, &["env", "lean", &target.file.axioms_file]))?;
    if !succeeded {
      fail!("Lean rejects {}", target.file.axioms_file);
    }
    violations.extend(axioms::violations(&output, requested));
    theorems += requested;
  }
  Error::from_violations("lean-verify verify-axioms", &violations)?;
  println!("lean-verify verify-axioms: {theorems} theorems of {} targets use only standard axioms", targets.len());
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::{super::target::tests::TARGET_JSON, *};

  #[test]
  fn drift_is_reported_and_synced_except_for_templates() {
    let root = std::env::temp_dir().join(format!("xtask-lean-sync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let out = root.join("out");
    for (path, text) in [
      ("tools/lean/targets/ConfigA.json", TARGET_JSON),
      ("tools/lean/product/ConfigA/Funs.lean", "old\n"),
      ("tools/lean/product/ConfigA/Template.lean", "by hand\n"),
      ("out/gen_ConfigA/Funs.lean", "new\n"),
      ("out/gen_ConfigA/FunsExternal_Template.lean", "by hand\n"),
    ] {
      let path = root.join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, text).unwrap();
    }
    let report = root.join("generated.diff");
    assert!(diff(&root, &out, Some(&report)).is_err());
    let difference = fs::read_to_string(&report).unwrap();
    assert!(difference.contains("-old") && difference.contains("+new"), "{difference}");

    sync_generated(&root, &out).unwrap();
    diff(&root, &out, Some(&report)).unwrap();
    assert_eq!(fs::read_to_string(&report).unwrap(), "");

    fs::write(out.join("gen_ConfigA/FunsExternal_Template.lean"), "template\n").unwrap();
    sync_generated(&root, &out).unwrap();
    assert_eq!(fs::read_to_string(root.join("tools/lean/product/ConfigA/Template.lean")).unwrap(), "by hand\n");
    fs::remove_dir_all(root).unwrap();
  }
}
