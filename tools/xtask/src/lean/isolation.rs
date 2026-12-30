// SPDX-License-Identifier: Apache-2.0

//! The parts of the Lean setup that can be checked without Lean.

use std::path::Path;

use super::{axioms, target::Target, LEAN_DIR, SOURCE_DIRS, TARGETS_DIR};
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

  for dir in SOURCE_DIRS {
    for library in files::stems(&root.join(LEAN_DIR).join(dir), "lean")? {
      if !targets.iter().any(|target| target.name == library && target.file.src_dir == dir) {
        violations.push(format!("{LEAN_DIR}/{dir}/{library}.lean: no {TARGETS_DIR}/{library}.json with this src_dir"));
      }
    }
  }
  for target in &targets {
    let found = target_violations(root, target, &present)?;
    violations.extend(found.into_iter().map(|what| format!("{TARGETS_DIR}/{}.json: {what}", target.name)));
  }

  let sources: Vec<_> = present.iter().filter(|path| is_proof_source(path)).collect();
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

fn is_proof_source(path: &str) -> bool {
  let inside = path.strip_prefix(LEAN_DIR).and_then(|path| path.strip_prefix('/'));
  let dir = inside.and_then(|path| path.split_once('/')).map(|(dir, _)| dir);
  dir.is_some_and(|dir| SOURCE_DIRS.contains(&dir)) && path.ends_with(".lean")
}

fn target_violations(root: &Path, target: &Target, present: &[String]) -> Result<Vec<String>> {
  let mut found = Vec::new();
  let file = &target.file;
  if !SOURCE_DIRS.contains(&file.src_dir.as_str()) {
    found.push(format!("src_dir must be one of {}", SOURCE_DIRS.join(", ")));
  }
  let library = format!("{LEAN_DIR}/{}/{}.lean", file.src_dir, target.name);
  if !root.join(&library).is_file() {
    found.push(format!("{library} is missing"));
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

  /// Adds a target whose proofs are in `tools/lean/tooling` to a [`repository`].
  fn add_tooling_target(root: &Path) {
    let json = TARGET_JSON.replace("product", "tooling").replace("ConfigA", "ToolB");
    fs::write(root.join("tools/lean/targets/ToolB.json"), json).unwrap();
    let copy = root.join("tools/lean/tooling");
    fs::create_dir_all(copy.join("ToolB")).unwrap();
    fs::write(copy.join("ToolB.lean"), "import ToolB.Funs\n").unwrap();
    for file in ["Funs.lean", "Template.lean", "Axioms.lean"] {
      let _ = fs::copy(root.join("tools/lean/product/ConfigA").join(file), copy.join("ToolB").join(file)).unwrap();
    }
  }

  #[test]
  fn a_complete_target_passes() {
    let root = repository("complete");
    check(&root).unwrap();
    add_tooling_target(&root);
    check(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn the_tooling_proofs_follow_the_same_rules() {
    let breakages = [
      ("tooling-sorry", "tools/lean/tooling/ToolB/Funs.lean", "theorem a : 1 = 2 := sorry\n", "Funs.lean:1: `sorry`"),
      ("tooling-orphan", "tools/lean/tooling/ToolC.lean", "\n", "tooling/ToolC.lean: no tools/lean/targets/ToolC.json"),
      (
        "tooling-twin",
        "tools/lean/tooling/ConfigA.lean",
        "\n",
        "tooling/ConfigA.lean: no tools/lean/targets/ConfigA.json",
      ),
    ];
    for (name, path, content, message) in breakages {
      let root = repository(name);
      add_tooling_target(&root);
      fs::write(root.join(path), content).unwrap();
      let error = check(&root).unwrap_err().to_string();
      assert!(error.contains(message), "{name}: {error}");
      fs::remove_dir_all(root).unwrap();
    }
  }

  #[test]
  fn a_target_must_be_in_a_known_directory_and_have_its_library_there() {
    for (src_dir, message) in [("examples", "src_dir must be one of"), ("tooling", "tooling/ConfigA.lean is missing")] {
      let root = repository(&format!("src-dir-{src_dir}"));
      let json = TARGET_JSON.replace(r#""src_dir": "product""#, &format!(r#""src_dir": "{src_dir}""#));
      fs::write(root.join("tools/lean/targets/ConfigA.json"), json).unwrap();
      let error = check(&root).unwrap_err().to_string();
      assert!(error.contains(message), "{src_dir}: {error}");
      fs::remove_dir_all(root).unwrap();
    }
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
      ("target", "tools/lean/product/ConfigB.lean", Some("\n"), "no tools/lean/targets/ConfigB.json"),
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
