// SPDX-License-Identifier: Apache-2.0

//! The order in which the crates can be published.

use std::collections::{BTreeMap, BTreeSet};

use crate::{error::Result, fail, workspace::Metadata};

/// Crates in topological layers: each crate needs only crates of earlier layers.
pub type Layers = Vec<Vec<String>>;

type Graph<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;

/// Derives the layers from the normal and build dependencies.
///
/// Inside a layer, a crate follows its dev-dependencies. `cargo publish` resolves them too, because they state a
/// version, so `fraktor-config-kernel` has to be on crates.io before `fraktor-config-adaptor-std`.
pub fn layers(metadata: &Metadata) -> Result<Layers> {
  let names: BTreeSet<&str> = metadata.packages.iter().map(|package| package.name.as_str()).collect();
  let mut needs: Graph<'_> = BTreeMap::new();
  let mut test_needs: Graph<'_> = BTreeMap::new();
  for package in &metadata.packages {
    let (needed, needed_by_tests) =
      (needs.entry(&package.name).or_default(), test_needs.entry(&package.name).or_default());
    for dependency in package.dependencies.iter().filter(|dependency| names.contains(dependency.name.as_str())) {
      if !dependency.is_dev() {
        let _ = needed.insert(&dependency.name);
      } else if dependency.req != "*" {
        // Cargo drops a dev-dependency that has only a path from the published manifest.
        let _ = needed_by_tests.insert(&dependency.name);
      }
    }
  }

  let mut published = BTreeSet::new();
  let mut layers = Layers::new();
  while published.len() < names.len() {
    let is_ready = |name: &&str| !published.contains(name) && needs[name].is_subset(&published);
    let mut waiting: Vec<&str> = names.iter().copied().filter(|name| is_ready(name)).collect();
    if waiting.is_empty() {
      let stuck: Vec<&str> = names.difference(&published).copied().collect();
      fail!("dependency cycle among {}", stuck.join(", "));
    }
    let mut layer = Vec::new();
    while !waiting.is_empty() {
      let Some(next) = waiting.iter().position(|name| test_needs[name].is_subset(&published)) else {
        fail!("{} cannot follow their dev-dependencies", waiting.join(", "));
      };
      let name = waiting.remove(next);
      let _ = published.insert(name);
      layer.push(name.to_owned());
    }
    layers.push(layer);
  }
  Ok(layers)
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Name, kind, and requirement of each dependency.
  type Dependencies<'a> = &'a [(&'a str, &'a str, &'a str)];

  fn metadata(packages: &[(&str, Dependencies<'_>)]) -> Metadata {
    let packages: Vec<_> = packages
      .iter()
      .map(|(name, dependencies)| {
        let dependencies: Vec<_> = dependencies
          .iter()
          .map(|(name, kind, req)| {
            let kind = if *kind == "normal" { serde_json::Value::Null } else { (*kind).into() };
            serde_json::json!({"name": name, "req": req, "kind": kind, "path": "/x"})
          })
          .collect();
        serde_json::json!({
          "name": name, "version": "0.1.0", "manifest_path": "/x/Cargo.toml", "dependencies": dependencies,
        })
      })
      .collect();
    Metadata::parse(&serde_json::json!({ "packages": packages }).to_string()).unwrap()
  }

  #[test]
  fn dependencies_make_layers_and_dev_dependencies_order_a_layer() {
    let metadata = metadata(&[
      ("adaptor", &[("port", "normal", "^0.1"), ("kernel", "dev", "^0.1")]),
      ("bundle", &[("kernel", "normal", "^0.1"), ("adaptor", "normal", "^0.1")]),
      ("domain", &[("serde", "normal", "^1")]),
      ("kernel", &[("domain", "build", "^0.1"), ("port", "normal", "^0.1")]),
      ("port", &[("kernel", "dev", "*")]),
    ]);
    assert_eq!(layers(&metadata).unwrap(), [vec!["domain", "port"], vec!["kernel", "adaptor"], vec!["bundle"]]);
  }

  #[test]
  fn cycles_are_errors() {
    assert!(layers(&metadata(&[("a", &[("b", "normal", "^0.1")]), ("b", &[("a", "normal", "^0.1")])])).is_err());
    assert!(layers(&metadata(&[("a", &[("b", "dev", "^0.1")]), ("b", &[("a", "normal", "^0.1")])])).is_err());
  }
}
