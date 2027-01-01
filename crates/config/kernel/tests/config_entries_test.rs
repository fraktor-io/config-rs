// SPDX-License-Identifier: Apache-2.0

//! The entries of a configuration that still has references to resolve (#10).
//!
//! An intended difference, see `docs/pekko-differences/10-config-unresolved-entries.yaml`. `entrySet` of the published
//! `com.typesafe:config:1.4.9` fails with `NotResolved` as soon as a merge that waits for the resolve has an object on
//! top. `Config::entries` lists the fields of every object that `Config::get_object` can read, so the rows below
//! say what this library gives, and name the jar where both agree.

use fraktor_config_kernel::{resolve::ResolveOptions, value::ConfigValue, Config, ConfigError};

/// The first of `documents` wins.
fn merged(documents: &[&str]) -> Config {
  let parse = |hocon: &&str| Config::parse_str(hocon).expect("a document");
  let configs = documents.iter().map(parse);
  configs.reduce(|above, below| above.with_fallback(&below)).expect("at least one document")
}

fn listed(config: &Config) -> Vec<(String, String)> {
  config.entries().into_iter().map(|(path, value)| (path, value.render_json())).collect()
}

/// Some documents, the first of which wins, and the path and the text of each entry.
type Row<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)]);

fn assert_entries(rows: &[Row<'_>]) {
  for (documents, expected) in rows {
    let config = merged(documents);
    let expected: Vec<_> = expected.iter().map(|&(path, value)| (path.to_owned(), value.to_owned())).collect();
    assert_eq!(listed(&config), expected, "{documents:?}");
    for (path, value) in config.entries() {
      let read = match *value {
        | ConfigValue::Unresolved(_) => Err(ConfigError::NotResolved { path: path.clone() }),
        | _ => Ok(value.render_json()),
      };
      assert_eq!(config.get_value(&path).map(|value| value.render_json()), read, "{path} of {documents:?}");
    }
    if let Ok(object) = config.get_config("p") {
      let below: Vec<_> = listed(&object).into_iter().map(|(path, value)| (format!("p.{path}"), value)).collect();
      let own: Vec<_> = listed(&config).into_iter().filter(|(path, _)| path.starts_with("p.")).collect();
      assert_eq!(own, below, "get_config of {documents:?}");
    }
  }
}

#[test]
fn an_object_above_a_hidden_value_lists_its_fields() {
  assert_entries(&[
    (&["p = 1, p.c = ${?u}, p.z = 2"], &[("p.c", "${?u}"), ("p.z", "2")]),
    (&["p = 1, p { c = ${?u}, z = 2 }"], &[("p.c", "${?u}"), ("p.z", "2")]),
    (&["p = [1], p.c = ${?u}"], &[("p.c", "${?u}")]),
    (&["p = 1, p.c = [${?u}]"], &[("p.c", "[${?u}]")]),
    (&["p = null, p.c = ${?u}, p.z = null, p.e = {}"], &[("p.c", "${?u}")]),
    (&["p { c = 1, c.d = ${?u} }, a = 3"], &[("a", "3"), ("p.c.d", "${?u}")]),
    (&["p = 1, p { c = 1, c { d = ${?u}, e = [2] } }"], &[("p.c.d", "${?u}"), ("p.c.e", "[2]")]),
    (&["p = 1, \"p\".\"c.d\" = ${?u}"], &[("p.\"c.d\"", "${?u}")]),
    // A value below the hidden one does not show.
    (&["p { k = 3 }, p = 1, p.c = ${?u}"], &[("p.c", "${?u}")]),
  ]);
}

#[test]
fn a_fallback_that_an_object_hides_lists_the_same_fields() {
  assert_entries(&[
    (&["p.c = ${?u}, p.z = 2", "p = 1"], &[("p.c", "${?u}"), ("p.z", "2")]),
    (&["p.c = ${?u}, p.z = 2", "p = 1", "p.k = 3"], &[("p.c", "${?u}"), ("p.z", "2")]),
    (&["p.c = ${?u}", "p = 1, p { c = ${?v}, k = 3 }"], &[("p.c", "${?v},${?u}"), ("p.k", "3")]),
    // The jar lists these as well, because no value is hidden.
    (&["p.c = ${?u}, p.z = 2", "p.k = 3"], &[("p.c", "${?u}"), ("p.k", "3"), ("p.z", "2")]),
  ]);
}

/// Each layer of `p` has a part of the value of `p.c`, and no layer has all of it.
#[test]
fn a_field_that_several_layers_define_has_its_complete_value() {
  assert_entries(&[
    (&["p = 1, p.c = ${?u}, p.c = ${?v}"], &[("p.c", "${?u},${?v}")]),
    (&["p = 1, p { a = ${?x}, c = 5 }, p.c = ${?v}"], &[("p.a", "${?x}"), ("p.c", "5,${?v}")]),
    (&["p = 1, p.c = ${?v}, p.c.x = 1"], &[("p.c", "${?v},{\"x\":1}")]),
    (&["p = 1, p.c = ${?v}, p.c = 5"], &[("p.c", "5")]),
    (&["p = 1, p.c.x = ${?v}, p.c.y = 1"], &[("p.c.x", "${?v}"), ("p.c.y", "1")]),
  ]);
}

/// A reference may add fields to the object, so there is no complete list of them. The jar also gives one entry when the
/// reference stands on top.
#[test]
fn an_object_that_a_reference_may_extend_stays_one_entry() {
  assert_entries(&[
    (&["p = ${?u}"], &[("p", "${?u}")]),
    (&["p.z = 2, p = ${?u}"], &[("p", "{\"z\":2},${?u}")]),
    (&["p = 1, p.c = ${?u}, p = ${?w}"], &[("p", "1,{\"c\":${?u}},${?w}")]),
    (&["p = {c = 1} ${?u}"], &[("p", "{\"c\":1}${?u}")]),
    (&["p = ${?u}, p.z = 2"], &[("p", "${?u},{\"z\":2}")]),
    (&["p.z = 2", "p = ${?u}"], &[("p", "${?u},{\"z\":2}")]),
    (&["p = 1, p.c = ${?u}, p.c.z = 2"], &[("p.c", "${?u},{\"z\":2}")]),
  ]);
}

#[test]
fn a_partial_resolve_lists_the_fields_that_are_left() {
  let config = merged(&["p = 1, p.c = ${u}, p.z = ${two}, two = 2, q = ${p}"]);
  let partial = config.resolve_with(ResolveOptions::default().with_allow_unresolved(true)).expect("a partial resolve");
  let paths: Vec<_> = listed(&partial).into_iter().map(|(path, _)| path).collect();
  assert_eq!(paths, ["p.c", "p.z", "q.c", "q.z", "two"]);
}
