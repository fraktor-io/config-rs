// SPDX-License-Identifier: Apache-2.0

//! The entries of a configuration before, during and after the resolve (#10).
//!
//! The expected values were observed with `entrySet` of the published `com.typesafe:config:1.4.9`, which fails with
//! `NotResolved` where an object must merge with the layers below it first.

use std::borrow::Cow;

use fraktor_config_kernel::{resolve::ResolveOptions, Config, ConfigError};

/// Separates documents. The first one wins.
const FALLBACK: &str = " ||| ";

fn merged(documents: &str) -> Config {
  let configs = documents.split(FALLBACK).map(|hocon| Config::parse_str(hocon).expect("a document"));
  configs.reduce(|above, below| above.with_fallback(&below)).expect("at least one document")
}

/// The path and the text of each entry, or the path that the error names.
fn outcome(config: &Config) -> String {
  match config.entries() {
    | Ok(entries) => {
      let texts = entries.into_iter().map(|(path, value)| {
        assert!(matches!(value, Cow::Borrowed(_)), "{path} is a value of the tree");
        format!("{path} = {}", value.render_json())
      });
      texts.collect::<Vec<_>>().join("; ")
    },
    | Err(ConfigError::NotResolved { path }) => format!("NotResolved at {path}"),
    | Err(error) => error.to_string(),
  }
}

fn entries(documents: &str) -> String {
  outcome(&merged(documents))
}

fn entries_after_a_partial_resolve(documents: &str) -> String {
  let options = ResolveOptions::default().with_allow_unresolved(true);
  outcome(&merged(documents).resolve_with(options).expect("a partial resolve"))
}

fn assert_outcomes(read: fn(&str) -> String, rows: &[(&str, &str)]) {
  for &(documents, expected) in rows {
    assert_eq!(read(documents), expected, "{documents}");
  }
}

#[test]
fn a_resolved_configuration_lists_its_leaves() {
  assert_outcomes(
    entries,
    &[
      (
        "a { b = 1, c { d = x, e = true } }, l = [1, {k = 2}], n = null, o = {}",
        r#"a.b = 1; a.c.d = "x"; a.c.e = true; l = [1,{"k":2}]"#,
      ),
      ("only = { n = null, e = {} }", ""),
      (r#""a.b"."c d" = 1"#, r#""a.b"."c d" = 1"#),
      ("p = 1, p.z = 2", "p.z = 2"),
      ("p = 1, p = [2], p.c = 1", "p.c = 1"),
    ],
  );
}

#[test]
fn a_value_that_waits_for_the_resolve_is_one_entry() {
  assert_outcomes(
    entries,
    &[
      ("a = ${?u}", "a = ${?u}"),
      ("a = ${u}", "a = ${u}"),
      ("p.c = ${?u}, p.z = 2", "p.c = ${?u}; p.z = 2"),
      ("p = { l = [${?u}] }", "p.l = [${?u}]"),
      ("p = ${?h} {a = 1}", r#"p = ${?h}{"a":1}"#),
      ("p = {a = 1} ${?h}", r#"p = {"a":1}${?h}"#),
      ("p = {a = 1} {b = ${?h}}", "p.a = 1; p.b = ${?h}"),
      ("p = ${?h} [1]", "p = ${?h}[1]"),
      ("p = ${?h}x", r#"p = ${?h}"x""#),
      ("p += 1", "p = ${?p}[1]"),
    ],
  );
}

#[test]
fn a_merge_with_a_reference_on_top_is_one_entry() {
  assert_outcomes(
    entries,
    &[
      ("p.z = 2, p = ${?u}", r#"p = {"z":2},${?u}"#),
      ("p = {}, p = ${?u}", "p = {},${?u}"),
      ("p = 1, p.c = ${?u}, p = ${?w}", r#"p = 1,{"c":${?u}},${?w}"#),
      ("p = ${?w}, p = ${?v}", "p = ${?w},${?v}"),
      ("p.c.x = 1, p.c = ${?v}", r#"p.c = {"x":1},${?v}"#),
      ("p.c = ${?v}, p.c.x = 1, p.c = ${?w}", r#"p.c = ${?v},{"x":1},${?w}"#),
      ("p = 1, p = {a = 1} ${?h}", r#"p = 1,{"a":1}${?h}"#),
      ("p = [0], p += 1", "p = [0],${?p}[1]"),
    ],
  );
}

#[test]
fn a_merge_with_an_object_on_top_is_not_resolved() {
  assert_outcomes(
    entries,
    &[
      ("p = ${?u}, p.z = 2", "NotResolved at p"),
      ("p = ${?u}, p = {}", "NotResolved at p"),
      ("p = ${?u}, p = { q = {} }", "NotResolved at p"),
      ("p.c = ${?v}, p.c.x = 1", "NotResolved at p.c"),
      ("p = 1, p.c = ${?u}, p.z = 2", "NotResolved at p"),
      ("p = 1, p { c = ${?u}, z = 2 }", "NotResolved at p"),
      ("p = [1], p.c = ${?u}", "NotResolved at p"),
      ("p = null, p.c = ${?u}", "NotResolved at p"),
      ("p = 1, p.c = [${?u}]", "NotResolved at p"),
      ("p = 1, p { a = ${?x}, c = 5 }, p.c = ${?v}", "NotResolved at p"),
      ("p { c = 1, c.d = ${?u} }, a = 3", "NotResolved at p.c"),
      (r#""p.q" = 1, "p.q".c = ${?u}"#, r#"NotResolved at "p.q""#),
    ],
  );
}

#[test]
fn a_value_that_hides_every_layer_below_it_needs_no_resolve() {
  assert_outcomes(
    entries,
    &[
      ("p = ${?w}, p = [1]", "p = [1]"),
      ("p = ${?w}, p = null", ""),
      ("p = 1, p.c = ${?u}, p = 2", "p = 2"),
      ("p = 1, p.c = ${?u}, p = null", ""),
      ("p = ${?w}, p = [${?u}], p = 3", "p = 3"),
    ],
  );
}

/// A list with a reference in it waits for the resolve like the reference, and keeps the layers below it.
#[test]
fn a_list_with_a_reference_keeps_the_layers_below_it() {
  assert_outcomes(
    entries,
    &[
      ("p = 1, p = [${?u}]", "p = 1,[${?u}]"),
      ("p = {a = 1}, p = [${?u}]", r#"p = {"a":1},[${?u}]"#),
      ("p = ${?w}, p = [${?u}]", "p = ${?w},[${?u}]"),
      ("p = [${?u}], p.c = 1", "p.c = 1"),
      ("p = 1, p = [${?u}], p.c = 1", "NotResolved at p"),
      ("p = {a = 1}, p = [{b = ${?u}}], p.c = 1", "NotResolved at p"),
      ("p = [${?u}] ||| p = 1", "p = 1,[${?u}]"),
      ("p = [${?u}] ||| p = {a = 1}", r#"p = {"a":1},[${?u}]"#),
      ("p.c = 1 ||| p = [${?u}] ||| p = 2", "p.c = 1"),
      ("p.c = 1 ||| p.c = [${?u}]", "p.c = 1"),
      ("p.c = {k = 1} ||| p.c = [${?u}]", "p.c.k = 1"),
      ("p.c = {k = ${?v}} ||| p.c = [${?u}]", "NotResolved at p.c"),
    ],
  );
}

#[test]
fn a_fallback_is_one_more_layer() {
  assert_outcomes(
    entries,
    &[
      ("p.c = ${?u}, p.z = 2 ||| p.k = 3", "p.c = ${?u}; p.k = 3; p.z = 2"),
      ("p.c = ${?u} ||| p.c.k = 5", r#"p.c = {"k":5},${?u}"#),
      ("p = ${?u} ||| p.z = 2", r#"p = {"z":2},${?u}"#),
      ("p = 1 ||| p = ${?u}", "p = 1"),
      ("p.c = ${?u}, p.z = 2 ||| p = 1", "NotResolved at p"),
      ("p.c = ${?u}, p.z = 2 ||| p = 1 ||| p.k = 3", "NotResolved at p"),
      ("p.c = ${?u} ||| p = 1, p { c = ${?v}, k = 3 }", "NotResolved at p"),
      ("p.c.k = 5 ||| p.c = ${?u}", "NotResolved at p.c"),
      ("p.z = 2 ||| p = ${?u}", "NotResolved at p"),
      ("p = {} ||| p = ${?u}", "NotResolved at p"),
      ("a = 1 ||| p = 1, p.c = ${?u}", "NotResolved at p"),
    ],
  );
}

#[test]
fn a_partial_resolve_leaves_entries_or_an_open_object() {
  assert_outcomes(
    entries_after_a_partial_resolve,
    &[
      ("p.c = ${u}, p.z = ${two}, two = 2", "p.c = ${u}; p.z = 2; two = 2"),
      ("p = ${?u}, p.z = 2, q = ${w}", "p.z = 2; q = ${w}"),
      ("p = ${u} {a = 1}, q = ${p}", r#"p = ${u}{"a":1}; q = ${u}{"a":1}"#),
      ("q = ${p}, p.z = 2, p = ${u}", r#"p = {"z":2},${u}; q = {"z":2},${u}"#),
      ("l = [${u}]", "l = [${u}]"),
      ("p = ${u}, p.z = 2", "NotResolved at p"),
      ("p = 1, p.c = ${u}, p.z = ${two}, two = 2, q = ${p}", "NotResolved at p"),
      ("q = ${p.k}, p.k = 1, p.k.c = ${u}", "NotResolved at p.k"),
    ],
  );
}
