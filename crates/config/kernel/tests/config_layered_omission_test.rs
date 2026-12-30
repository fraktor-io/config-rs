// SPDX-License-Identifier: Apache-2.0

//! Fields without a value in the merge stack of an object, and required references that close a cycle (#3).
//!
//! `HOCON.md:839-853` makes a reference missing that neither lazy evaluation nor looking back can resolve, and leaves
//! open when a field without a value hides the variable of its name. The expected values were observed on the published
//! `com.typesafe:config:1.4.9`, except where a test says otherwise.

use fraktor_config_kernel::{include::IncludeOptions, resolve::ResolveOptions, value::Origin, Config, ConfigError};
use fraktor_config_port::{
  ConfigSource, EnvError, EnvProvider, IncludeError, IncludeOutcome, IncludeRequest, IncludeResolver, SourceSyntax,
};

/// The paths that have a variable. Its value is the path in capitals and without dots, as `GC` for `g.c`.
const VARIABLES: [&str; 6] = ["g.c", "g.d", "g.e.c", "p.d", "p.x", "p.q.x"];

struct NamedAfterPaths;

impl EnvProvider for NamedAfterPaths {
  fn get(&self, name: &str) -> Result<Option<String>, EnvError> {
    Ok(VARIABLES.contains(&name).then(|| name.replace('.', "").to_uppercase()))
  }

  fn names_with_prefix(&self, prefix: &str) -> Result<Vec<String>, EnvError> {
    Ok(VARIABLES.iter().filter(|name| name.starts_with(prefix)).map(|name| (*name).to_owned()).collect())
  }
}

fn outcome(result: Result<Config, ConfigError>) -> String {
  match result {
    | Ok(config) => config.to_string(),
    | Err(ConfigError::UnresolvedSubstitution { path, .. }) => format!("unresolved {path}"),
    | Err(ConfigError::WrongType { path, .. }) => format!("wrong type {path}"),
    | Err(error) => error.to_string(),
  }
}

fn with_env(hocon: &str) -> String {
  resolve_with_env(hocon, ResolveOptions::default())
}

fn resolve_with_env(hocon: &str, options: ResolveOptions) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with_env(options, &NamedAfterPaths)))
}

fn without_env(hocon: &str) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with(ResolveOptions::default())))
}

fn assert_outcomes(resolve: fn(&str) -> String, rows: &[(&str, &str)]) {
  let different: Vec<_> = rows
    .iter()
    .map(|(hocon, expected)| (hocon, expected, resolve(hocon)))
    .filter(|(_, expected, actual)| actual != *expected)
    .map(|(hocon, expected, actual)| format!("{hocon}\n  expected {expected}\n  actual   {actual}"))
    .collect();
  assert!(different.is_empty(), "{}", different.join("\n"));
}

#[test]
fn a_lower_layer_reads_the_variable_of_an_entry_that_the_object_above_has_lost() {
  assert_outcomes(
    with_env,
    &[
      ("g = ${?unset}, g.c = ${?g.d}, g.d = ${?unset}", r#"{"g":{"c":"GD"}}"#),
      ("g = ${?unset}, g.e.x = ${?g.e.c}, g.e.c = ${?unset}", r#"{"g":{"e":{"x":"GEC"}}}"#),
      // Both entries stand in one object, which has lost nothing yet.
      ("g = {c = ${?g.d}, d = ${?unset}}", r#"{"g":{}}"#),
      // The lower layer has the entry itself.
      ("g = {c = ${?unset}}, g = ${?unset}, g = {x = ${?g.c}}, g = {c = ${?unset}}", r#"{"g":{}}"#),
      // An earlier reader has settled the path.
      ("a = ${?g.d}, g = ${?unset}, g.c = ${?g.d}, g.d = ${?unset}", r#"{"g":{}}"#),
    ],
  );
}

#[test]
fn a_cycle_settles_an_entry_only_when_objects_merge() {
  assert_outcomes(
    with_env,
    &[
      ("g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", r#"{"g":{},"h":"GC"}"#),
      ("g = {}, g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", r#"{"g":{},"h":"GC"}"#),
      ("g = ${?unset}, g = {c = ${?g.c}}, g = {}, h = ${?g.c}", r#"{"g":{}}"#),
      ("g = {d = 1}, g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", r#"{"g":{"d":1}}"#),
      ("g = ${?unset}, g = {c = ${?g.c}}, g = {d = 1}, h = ${?g.c}", r#"{"g":{"d":1}}"#),
      // Another entry of the object has read it as well.
      ("g = ${?unset}, g.d = ${?g.c}, g.c = ${?g.c}, h = ${?g.c}", r#"{"g":{}}"#),
    ],
  );
}

#[test]
fn an_object_replaces_a_value_that_only_a_reference_has() {
  assert_outcomes(
    with_env,
    &[
      ("p = ${?p.x}, p.q.x = ${?p.q.x}", r#"{"p":{"q":{"x":"PQX"}}}"#),
      ("p = ${?h}, h = 1, p.d = ${?p.d}", r#"{"h":1,"p":{"d":"PD"}}"#),
      ("g = 1, g = ${?unset}, g.c = ${?g.c}", r#"{"g":{"c":"GC"}}"#),
      ("p = ${?h}, h = {z = 1}, p.d = ${?p.d}", r#"{"h":{"z":1},"p":{"z":1}}"#),
      ("p = ${?unset}, p.d = ${?p.d}", r#"{"p":{}}"#),
    ],
  );
}

#[test]
fn an_optional_reference_does_not_take_back_a_required_cycle() {
  let rows = [
    ("g.c = ${?unset}, g.c = ${?h}, h = ${g.c}", "unresolved g.c"),
    ("c = ${?h}x, h = ${c}", "unresolved c"),
    ("a = ${?c}, a = {z = 1}, c = ${a}", "unresolved a"),
    // The optional reference closes the cycle here, because `x` is resolved first.
    ("p.y = ${?p.x} z, p.x = ${p.y}", r#"{"p":{"x":" z","y":" z"}}"#),
    // So it is with a reader outside of the cycle, as `p` is resolved before `h`, but not when that reader comes first.
    ("p.y = ${?p.x} z, p.x = ${p.y}, h = ${?p.y}", r#"{"h":" z","p":{"x":" z","y":" z"}}"#),
    ("c = ${?b} z, b = ${c}, a = ${?c}", "unresolved c"),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

#[test]
fn a_required_reference_reads_the_variable_that_several_lower_layers_leave() {
  assert_outcomes(
    with_env,
    &[
      ("g.c = ${?g.c}, g.c = ${?h}, h = ${g.c}", "unresolved g.c"),
      ("g.c = ${?g.c}, g.c = ${?g.c}, g.c = ${?h}, h = ${g.c}", r#"{"g":{"c":"GC"},"h":"GC"}"#),
    ],
  );
}

/// An intended difference, see `docs/pekko-differences/3-config-object-text-concat.yaml`. The jar drops the text of the
/// first two documents and gives the object.
#[test]
fn an_object_does_not_join_text_on_either_side() {
  let rows = [
    ("w = {c = 1}, x = ${?w}-", "wrong type x"),
    ("w = {c = 1}, x = ${w}-", "wrong type x"),
    ("w = {c = 1}, x = -${?w}", "wrong type x"),
    ("w = {c = 1}, x = - ${w}", "wrong type x"),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

/// An intended difference, see `docs/pekko-differences/3-config-replaced-object-reference.yaml`. The jar reads `g.d` of
/// the first document from the variable `g.c`, and leaves it out without that variable.
#[test]
fn a_reference_reads_an_entry_of_an_object_that_has_replaced_a_value() {
  let rows = [
    ("g = 9, h = 7, g.c = ${?h}, g.d = ${?g.c}", r#"{"g":{"c":7,"d":7},"h":7}"#),
    ("h = 7, g.c = ${?h}, g.d = ${?g.c}", r#"{"g":{"c":7,"d":7},"h":7}"#),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

/// The entries are evaluated a second time once `h` is known. One pass takes about 2000 steps, and only
/// the second one counts.
#[test]
fn an_object_that_is_evaluated_again_stays_in_the_expansion_budget() {
  let entries: String = (0..40).map(|index| format!(", p.a{index} = ${{?p.a{index}}}")).collect();
  let hocon = format!("h = 1, p = ${{?h}}{entries}, p.d = ${{?p.d}}");
  let options = ResolveOptions::default().with_max_steps(3000);
  assert_eq!(resolve_with_env(&hocon, options), r#"{"h":1,"p":{"d":"PD"}}"#);
}

/// The jar stops with an internal error on the first three documents. `HOCON.md:614-622` lets the environment answer only
/// when the configuration has no value.
#[test]
fn a_replacing_object_keeps_the_values_that_the_document_has() {
  let rows = [
    ("p = ${?h}, h = 1, p.d = 2, p.d = ${?p.d}", r#"{"h":1,"p":{"d":2}}"#),
    ("p = ${?h}, h = 1, p = {d = 2}, p = {d = ${?p.d}}", r#"{"h":1,"p":{"d":2}}"#),
    ("p = 1, p = ${?unset}, p.d = 2, p.d = ${?p.d}", r#"{"p":{"d":2}}"#),
    // Here `h` has replaced a value, and `p` has not.
    ("p = ${?h}, h = 1, h = {z = 1}, p.d = ${?p.d}", r#"{"h":{"z":1},"p":{"z":1}}"#),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

/// `h` hides the object below it, so `g.c` has no other definition.
#[test]
fn a_replacing_object_does_not_keep_a_value_that_is_hidden() {
  let rows = [
    ("g = {c = 2}, g = ${?h}, h = 1, g.c = ${?g.c}", r#"{"g":{"c":"GC"},"h":1}"#),
    ("g = {c = 2}, g = ${?h}, h = {z = 1}, g.c = ${?g.c}", r#"{"g":{"c":2,"z":1},"h":{"z":1}}"#),
  ];
  assert_outcomes(with_env, &rows);
}

#[test]
fn an_object_that_is_evaluated_again_forgets_what_its_entries_gave_before() {
  assert_outcomes(
    with_env,
    &[("g = ${?n}, n = 1, g.d = ${?g.c}, g.c = ${?g.c}", r#"{"g":{"c":"GC","d":"GC"},"n":1}"#)],
  );
}

/// A path that leads through a concatenation keeps its value, which the second evaluation must not find again. Whether
/// that happens depends on the field that comes first, and `p` changes this order.
#[test]
fn an_object_that_is_evaluated_again_forgets_its_concatenations() {
  assert_outcomes(
    with_env,
    &[
      ("p = 1, g = ${?p}, g = { c = ${?g.c} } { d = 1 }", r#"{"g":{"c":"GC","d":1},"p":1}"#),
      ("g = ${?h}, g = { c = ${?g.c} } ${?q}, h = 1, p = ${?h}", r#"{"g":{"c":"GC"},"h":1,"p":1}"#),
      ("g = ${?h}, g = { c = ${?g.c} x } ${?q}, h = 1, p = ${?h}", r#"{"g":{"c":"GC x"},"h":1,"p":1}"#),
    ],
  );
}

/// The included document of [`a_cycle_that_only_a_search_of_the_layers_meets_is_not_the_one_of_the_reference`].
struct ReadsD;

impl IncludeResolver for ReadsD {
  fn resolve(&self, request: &IncludeRequest) -> Result<IncludeOutcome, IncludeError> {
    Ok(IncludeOutcome::Found(vec![ConfigSource::new(request.target(), SourceSyntax::Conf, "c = ${?d}")]))
  }
}

/// `${?d}` looks for `a.d` first and for `d` second, but only for `a.d` when it is part of a cycle. The search for `a.d` in
/// the layers of `a` meets the cycle of `a = ${?a}`, and `${?d}` is no part of that.
#[test]
fn a_cycle_that_only_a_search_of_the_layers_meets_is_not_the_one_of_the_reference() {
  let root = "a = ${?a}, a { include \"f\" }, a.d = ${?unset}, d = 1";
  let config =
    Config::parse_source(&ConfigSource::new("root", SourceSyntax::Conf, root), &ReadsD, IncludeOptions::default());
  let resolved = config.and_then(|config| config.resolve_with_env(ResolveOptions::default(), &NamedAfterPaths));
  assert_eq!(outcome(resolved), r#"{"a":{"c":1},"d":1}"#);
  assert_outcomes(with_env, &[("h = ${?h}, g = ${?h}, g.c = ${?g.d}, g.d = ${?unset}", r#"{"g":{"c":"GD"}}"#)]);
}

/// Both references stand at the same line and column, each in a document of its own.
#[test]
fn a_required_cycle_through_two_documents_fails() {
  for fallback in ["h = ${c}", " h = ${c}"] {
    let config = Config::parse_str("c = ${?h}x").expect("a document");
    let config = config.with_fallback(&Config::parse_str(fallback).expect("a document"));
    assert_eq!(outcome(config.resolve_with(ResolveOptions::default())), "unresolved c", "{fallback}");
  }
}

/// The caller may describe several documents with one origin.
#[test]
fn documents_that_share_an_origin_stay_apart() {
  let origin = Origin::new("shared", 1);
  let parse = |hocon: &str| Config::parse_str_with_origin(hocon, &origin).expect("a document");
  let config = parse("c = ${?h}x").with_fallback(&parse("h = ${c}"));
  assert_eq!(outcome(config.resolve_with(ResolveOptions::default())), "unresolved c");
}
