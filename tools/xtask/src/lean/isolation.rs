// SPDX-License-Identifier: Apache-2.0

//! The parts of the Lean setup that can be checked without Lean.

use std::path::Path;

use super::{axioms, target::Target, LEAN_DIR, PRODUCT_DIR, TARGETS_DIR};
use crate::{
  error::{Error, Result},
  files,
  git::Git,
  source_text::{lean_code, lines_with_word},
};

/// Words that let a file compile without a proof.
const FORBIDDEN: [&str; 4] = ["sorry", "sorryAx", "admit", "axiom"];

pub fn check(root: &Path) -> Result<()> {
  let targets = Target::load_all(root)?;
  let present = Git::new(root).present_files()?;
  let mut violations = Vec::new();

  let libraries = files::stems(&root.join(PRODUCT_DIR), "lean")?;
  for library in &libraries {
    if !targets.iter().any(|target| target.name == *library) {
      violations.push(format!("{PRODUCT_DIR}/{library}.lean: {TARGETS_DIR}/{library}.json is missing"));
    }
  }
  for target in &targets {
    let found = target_violations(root, target, &libraries, &present)?;
    violations.extend(found.into_iter().map(|what| format!("{TARGETS_DIR}/{}.json: {what}", target.name)));
  }

  let sources: Vec<_> =
    present.iter().filter(|path| path.starts_with(PRODUCT_DIR) && path.ends_with(".lean")).collect();
  for path in &sources {
    let code = lean_code(&files::read(&root.join(path))?);
    for word in FORBIDDEN {
      violations.extend(lines_with_word(&code, word).iter().map(|line| format!("{path}:{line}: `{word}`")));
    }
  }

  Error::from_violations("lean-verify check-isolation", &violations)?;
  println!("lean-verify check-isolation: {} targets, {} Lean files", targets.len(), sources.len());
  Ok(())
}

fn target_violations(root: &Path, target: &Target, libraries: &[String], present: &[String]) -> Result<Vec<String>> {
  let mut found = Vec::new();
  let file = &target.file;
  if !libraries.contains(&target.name) {
    found.push(format!("{PRODUCT_DIR}/{}.lean is missing", target.name));
  }
  if format!("{LEAN_DIR}/{}", file.src_dir) != PRODUCT_DIR {
    found.push(format!("src_dir must be the directory of {PRODUCT_DIR}"));
  }
  if file.rust_paths.is_empty() || file.extract.generated_files.is_empty() {
    found.push("rust_paths and generated_files must not be empty".to_owned());
  }
  let committed = file.extract.generated_files.iter().map(|generated| &generated.committed);
  for path in file.rust_paths.iter().chain(committed) {
    if !root.join(path).is_file() {
      found.push(format!("{path} is missing"));
    }
  }
  for path in &file.lean_paths {
    let matches = match path.strip_suffix('*') {
      | Some(prefix) => present.iter().any(|file| file.starts_with(prefix)),
      | None => root.join(path).is_file(),
    };
    if !matches {
      found.push(format!("{path} matches no file"));
    }
  }
  let axioms_path = target.axioms_path(root);
  if !axioms_path.is_file() {
    found.push(format!("{} is missing", file.axioms_file));
  } else if axioms::requested(&lean_code(&files::read(&axioms_path)?)) == 0 {
    found.push(format!("{} holds no `#print axioms`", file.axioms_file));
  }
  Ok(found)
}

#[cfg(test)]
mod tests {
  use std::{fs, path::PathBuf, process::Command};

  use super::{super::target::tests::TARGET_JSON, *};
  use crate::process;

  fn repository(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("xtask-lean-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [
      ("tools/lean/targets/ConfigA.json", TARGET_JSON),
      ("tools/lean/product/ConfigA.lean", "import ConfigA.Funs\n"),
      ("tools/lean/product/ConfigA/Funs.lean", "def f := 1 -- no sorry\n"),
      ("tools/lean/product/ConfigA/Template.lean", "\n"),
      ("tools/lean/product/ConfigA/Axioms.lean", "import ConfigA\n#print axioms f\n"),
      ("crates/config/domain/src/a.rs", "\n"),
    ] {
      let path = root.join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, text).unwrap();
    }
    process::run(Command::new("git").args(["init", "--quiet"]).arg(&root)).unwrap();
    root
  }

  #[test]
  fn a_complete_target_passes() {
    let root = repository("complete");
    check(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn every_gap_is_reported() {
    let breakages = [
      ("rust", "crates/config/domain/src/a.rs", None, "a.rs is missing"),
      ("generated", "tools/lean/product/ConfigA/Template.lean", None, "Template.lean is missing"),
      ("axioms", "tools/lean/product/ConfigA/Axioms.lean", None, "Axioms.lean is missing"),
      ("empty", "tools/lean/product/ConfigA/Axioms.lean", Some("-- #print axioms f\n"), "holds no `#print axioms`"),
      (
        "sorry",
        "tools/lean/product/ConfigA/Funs.lean",
        Some("theorem a : 1 = 2 := by\n  sorry\n"),
        "Funs.lean:2: `sorry`",
      ),
      ("sorry-ax", "tools/lean/product/ConfigA/Funs.lean", Some("def a := sorryAx False\n"), "Funs.lean:1: `sorryAx`"),
      ("axiom", "tools/lean/product/ConfigA/Funs.lean", Some("private axiom a : 1 = 2\n"), "Funs.lean:1: `axiom`"),
      ("target", "tools/lean/product/ConfigB.lean", Some("\n"), "targets/ConfigB.json is missing"),
    ];
    for (name, path, content, message) in breakages {
      let root = repository(name);
      match content {
        | Some(content) => fs::write(root.join(path), content).unwrap(),
        | None => fs::remove_file(root.join(path)).unwrap(),
      }
      let error = check(&root).unwrap_err().to_string();
      assert!(error.contains(message), "{name}: {error}");
      fs::remove_dir_all(root).unwrap();
    }
  }
}
