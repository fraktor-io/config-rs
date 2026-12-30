// SPDX-License-Identifier: Apache-2.0

//! Source rules that neither rustc nor Clippy enforces for the whole repository.

use std::{collections::BTreeSet, path::Path};

use crate::{
  error::{Error, Result},
  files,
  git::Git,
  packaging::python_files,
  source_text::{lines_with_word, rust_code, without_test_items},
};

const LICENSE_HEADER: &str = "// SPDX-License-Identifier: Apache-2.0";
const LIBRARIES: &str = "crates/config/";
const NO_STD_CRATES: [&str; 3] = ["domain", "port", "kernel"];
const UNFINISHED: [&str; 3] = ["todo!", "unimplemented!", "dbg!"];

pub fn check(root: &Path) -> Result<()> {
  let paths = Git::new(root).present_files()?;
  let mut sources = Vec::new();
  for path in &paths {
    if path.ends_with(".rs") && (path.starts_with(LIBRARIES) || path.starts_with("tools/xtask/")) {
      sources.push(Source { path: path.clone(), text: files::read(&root.join(path))? });
    }
  }
  let mut violations = violations(&sources);
  violations.extend(python_files(&paths));
  Error::from_violations("syn-check", &violations)?;
  println!("syn-check: {} Rust files follow the source rules", sources.len());
  Ok(())
}

struct Source {
  path: String,
  text: String,
}

impl Source {
  /// The crate directory below `crates/config/` when this is a file of its `src/`.
  fn library_crate(&self) -> Option<&str> {
    let (name, inside) = self.path.strip_prefix(LIBRARIES)?.split_once('/')?;
    inside.starts_with("src/").then_some(name)
  }

  /// The files that this one includes only for tests, as `#[cfg(test)]` and `#[path = "..."]` on a module.
  fn test_modules(&self) -> impl Iterator<Item = String> + '_ {
    let dir = self.path.rsplit_once('/').map_or("", |(dir, _)| dir);
    self.text.lines().zip(self.text.lines().skip(1)).filter_map(move |(attribute, next)| {
      let file = next.trim().strip_prefix("#[path = \"")?.strip_suffix("\"]")?;
      (attribute.trim() == "#[cfg(test)]").then(|| format!("{dir}/{file}"))
    })
  }
}

fn violations(sources: &[Source]) -> Vec<String> {
  let test_files: BTreeSet<String> = sources.iter().flat_map(Source::test_modules).collect();
  let mut found = Vec::new();
  for source in sources {
    let path = &source.path;
    if source.text.lines().next() != Some(LICENSE_HEADER) {
      found.push(format!("{path}:1: the first line must be `{LICENSE_HEADER}`"));
    }
    let Some(name) = source.library_crate() else { continue };
    if test_files.contains(path) {
      continue;
    }
    let code = without_test_items(&rust_code(&source.text));
    for word in UNFINISHED {
      for line in lines_with_word(&code, word) {
        found.push(format!("{path}:{line}: `{word}` must not reach a library"));
      }
    }
    if NO_STD_CRATES.contains(&name) {
      for line in lines_with_word(&code, "std") {
        found.push(format!("{path}:{line}: `std` must not be used in a `no_std` crate; use `core` or `alloc`"));
      }
    }
  }
  for name in NO_STD_CRATES {
    let lib = format!("{LIBRARIES}{name}/src/lib.rs");
    match sources.iter().find(|source| source.path == lib) {
      | Some(source) if rust_code(&source.text).lines().any(|line| line.trim() == "#![no_std]") => {},
      | Some(_) => found.push(format!("{lib}: `#![no_std]` is missing")),
      | None => found.push(format!("{lib}: the file is missing")),
    }
  }
  found
}

#[cfg(test)]
mod tests {
  use super::*;

  fn source(path: &str, body: &str) -> Source {
    Source { path: path.to_owned(), text: format!("{LICENSE_HEADER}\n{body}") }
  }

  fn no_std_roots() -> Vec<Source> {
    NO_STD_CRATES.map(|name| source(&format!("{LIBRARIES}{name}/src/lib.rs"), "#![no_std]\n")).into()
  }

  #[test]
  fn std_is_allowed_only_where_the_crate_has_it() {
    let mut sources = no_std_roots();
    sources.push(source("crates/config/adaptor-std/src/lib.rs", "use std::fs;\n"));
    sources.push(source("crates/config/domain/tests/a_test.rs", "use std::fs;\n"));
    sources.push(source("crates/config/domain/src/a.rs", "// std::fs\n#[cfg(test)]\nmod t { use std::fs; }\n"));
    sources.push(source("crates/config/domain/src/b.rs", "#[cfg(test)]\n#[path = \"b_test.rs\"]\nmod tests;\n"));
    sources.push(source("crates/config/domain/src/b_test.rs", "use std::fs;\n"));
    assert_eq!(violations(&sources), Vec::<String>::new());

    sources.push(source("crates/config/kernel/src/c.rs", "use core::fmt;\nuse std::{fs, io};\n"));
    sources.push(source("crates/config/port/src/d_test.rs", "extern crate std;\n"));
    let found = violations(&sources);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("crates/config/kernel/src/c.rs:3:"), "{found:?}");
    assert!(found[1].starts_with("crates/config/port/src/d_test.rs:2:"), "{found:?}");
  }

  #[test]
  fn a_library_without_no_std_is_reported() {
    let mut sources = no_std_roots();
    sources[1].text = format!("{LICENSE_HEADER}\n// #![no_std]\n");
    let _ = sources.pop();
    let found = violations(&sources);
    assert_eq!(found.len(), 2, "{found:?}");
  }

  #[test]
  fn unfinished_macros_and_missing_headers_are_reported() {
    let mut sources = no_std_roots();
    sources.push(source("crates/config/bundle/src/lib.rs", "fn f() { todo!() }\nfn g() { dbg!(1); }\n"));
    sources.push(Source { path: "tools/xtask/src/main.rs".to_owned(), text: "fn main() { todo!() }\n".to_owned() });
    let found = violations(&sources);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|what| what.starts_with("tools/xtask/src/main.rs:1:")));
  }
}
