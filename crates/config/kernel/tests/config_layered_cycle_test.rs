// SPDX-License-Identifier: Apache-2.0

//! Cycles that end in the merge stack of an entry, where the variable of the entry may answer (#3).
//!
//! `HOCON.md:839-853` makes a reference missing that neither lazy evaluation nor looking back can resolve, and leaves
//! open which reference of a cycle that is. The expected values were observed on the published
//! `com.typesafe:config:1.4.9`.

mod support;

use fraktor_config_kernel::{
  include::IncludeOptions, resolve::ResolveOptions, value::ConfigValue, Config, ConfigError,
};
use fraktor_config_port::{ConfigSource, IncludeError, IncludeOutcome, IncludeRequest, IncludeResolver, SourceSyntax};

use support::{assert_outcomes, NamedAfterPaths};

/// The documents of `layered_cycles.txt`. A line that starts with `=` has the value of those below it.
const GENERATED: &str = include_str!("layered_cycles.txt");

/// The environment has a variable for each of these paths.
const VARIABLES: NamedAfterPaths =
  NamedAfterPaths(&["a.x", "b.x", "c.x", "g.c", "g.d", "h.c", "h.d", "h.x", "p.x", "p.y", "p.q.x", "v"]);

/// An empty environment with no variables set.
const EMPTY_ENV: NamedAfterPaths = NamedAfterPaths(&[]);

fn outcome(result: Result<Config, ConfigError>) -> String {
  match result {
    | Ok(config) => config.to_string(),
    | Err(ConfigError::UnresolvedSubstitution { .. } | ConfigError::Cycle { .. }) => "unresolved".to_owned(),
    | Err(error) => error.to_string(),
  }
}

fn with_env(hocon: &str) -> String {
  let config = Config::parse_str(hocon);
  outcome(config.and_then(|config| config.resolve_with_env(ResolveOptions::default(), &VARIABLES)))
}

fn with_empty_env(hocon: &str) -> String {
  let config = Config::parse_str(hocon);
  outcome(config.and_then(|config| config.resolve_with_env(ResolveOptions::default(), &EMPTY_ENV)))
}

fn without_env(hocon: &str) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with(ResolveOptions::default())))
}

#[test]
fn the_generated_documents_have_the_values_of_the_jar() {
  let mut rows = Vec::new();
  let mut expected = "";
  for line in GENERATED.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
    match line.strip_prefix("= ") {
      | Some(value) => expected = value,
      | None => rows.push((line, expected)),
    }
  }
  assert_eq!(rows.len(), 95);
  assert_outcomes(with_env, &rows);
}

/// `${?h}` leads to `${g.c}`, which looks back below its layer. One layer there has nothing below itself, and the cycle
/// stays closed. Of several layers, the last one is the end of the stack, and the variable answers.
#[test]
fn a_required_reference_reads_the_variable_below_a_stack_of_layers() {
  let from_variable = r#"{"g":{"c":"GC"},"m":"GC"}"#;
  let unresolved = "unresolved";
  assert_outcomes(
    with_env,
    &[
      ("g.c = ${?m}, m = ${g.c}", unresolved),
      ("g.c = ${?u}, g.c = ${?m}, m = ${g.c}", unresolved),
      ("g.c = ${?g.c}, g.c = ${?m}, m = ${g.c}", unresolved),
      ("g.c = ${?m}, g.c = ${?m}, m = ${g.c}", unresolved),
      ("g.c = ${?m}, g.c = ${?u}, m = ${g.c}", from_variable),
      ("g.c = ${?u}, g.c = ${?u}, g.c = ${?m}, m = ${g.c}", unresolved),
      ("g.c = ${?u}, g.c = ${?m}, g.c = ${?u}, m = ${g.c}", unresolved),
      ("g.c = ${?m}, g.c = ${?u}, g.c = ${?u}, m = ${g.c}", from_variable),
      ("g.c = ${?g.c}, g.c = ${?g.c}, g.c = ${?m}, m = ${g.c}", from_variable),
      ("g.c = ${?m}, g.c = ${?u}, g.c = ${g.c}, m = ${g.c}", from_variable),
      ("g.c = 1, g.c = ${?m}, m = ${g.c}", r#"{"g":{"c":1},"m":1}"#),
    ],
  );
}

/// `${?g}` reads the object around `g.c` once more, and `g.d` is another entry of that object.
#[test]
fn a_reference_to_the_object_around_an_entry_keeps_its_cycle_closed() {
  assert_outcomes(
    with_env,
    &[
      ("g.c = ${g.c}, g.c = ${?g.d}, g.d = ${?g}", r#"{"g":{"c":"GC"}}"#),
      ("g.c = ${g.c}, g.c = ${?g.d}, g.d = ${?g.c}", "unresolved"),
      ("g.c = ${g.c}, g.c = ${?g.d}, g.d = ${?g}, g.d = ${?g}", "unresolved"),
      ("g = {c = ${?g.d}, d = ${?g}}", r#"{"g":{}}"#),
    ],
  );
}

/// `b = ${?a}` gives `b.x` the entry `a.x`, so `${?b.x}` in `a.x` leads back to the field that it stands in. The layers
/// below `b` do not answer for that field.
#[test]
fn a_path_that_leads_back_to_its_own_entry_closes_the_cycle() {
  let rows = [
    ("a.x = ${?b.x}, b.x = 1, b = ${?a}", r#"{"a":{},"b":{"x":1}}"#),
    ("a.x = ${b.x}, b.x = 1, b = ${?a}", "unresolved"),
    ("a.x = ${?b.x}, b = ${?a}", r#"{"a":{},"b":{}}"#),
    ("a.x = ${b.x}, b = ${a}", "unresolved"),
    ("a.x = ${?b.x}, b = ${a}, b = {y = 1}", r#"{"a":{},"b":{"y":1}}"#),
    // The path goes on after `${?b.y}`, so that reference is the missing one, and a required one fails.
    ("a.y = ${?b.x}, b = ${a}, b.x = {}, b = ${?b.y}", r#"{"a":{"y":{}},"b":{"x":{},"y":{}}}"#),
    ("a.y = ${?b.x}, b = ${a}, b.x = {}, b = ${b.y}", "unresolved"),
    ("a.y = ${?b.x}, b.x = ${a}, b = ${b.x}, b.x = {}, b = ${b.y}", "unresolved"),
    // The higher layer has to be resolved first.
    ("a.x = ${?b.x}, b.x = {y = 1}, b = ${?a}, b.x = {z = ${?u}}", r#"{"a":{},"b":{"x":{"y":1}}}"#),
    // A concatenation has a value only as a whole.
    ("a.x = ${?b.x}, b.x = 1, b = ${?a} {y = 1}", r#"{"a":{"x":1},"b":{"x":1,"y":1}}"#),
    ("a.x = ${?b.x}, b.x = [1], b = ${?a}, b.x = ${?u} [2]", r#"{"a":{"x":[2]},"b":{"x":[2]}}"#),
    // Here the concatenation is a layer of `b.x`, and the entry is no part of it.
    ("a.x = ${?b.x}, b.x = ${?u} [2], b.x = ${?u}, b = ${?a}", r#"{"a":{},"b":{"x":[2]}}"#),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

/// A cycle through an object does not take away what the layers have that are left to read. The rows are the shortest
/// documents of their kind.
#[test]
fn a_cycle_through_an_object_leaves_the_values_that_can_still_be_read() {
  let rows = [
    // `p.x` is missing only while `p.q.x` is evaluated.
    ("b.x = 3, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"x":3},"p":{"q":{},"x":3}}"#),
    // `p.q` refers to the object around it.
    ("p.q.x = 1, p.q = ${p}, p.x = ${p.q.x}", r#"{"p":{"q":{"q":{"x":1},"x":1},"x":1}}"#),
    ("c.x = ${p}, p.q.x = 1, p.q = ${?c}, p.q.x = 1", r#"{"c":{"x":{"q":{"x":1}}},"p":{"q":{"x":1}}}"#),
    ("p.q.x = 1, p.q.x = ${?p}, p.q.x = ${?p.q}", r#"{"p":{"q":{"x":{"q":{"x":1},"x":{"q":{"x":1}}}}}}"#),
    // The entry is a concatenation, and its own reference closes the cycle.
    ("c.x = ${?p.z} {y = 1}, a = ${c}, p = ${a.x}", r#"{"a":{"x":{"y":1}},"c":{"x":{"y":1}},"p":{"y":1}}"#),
  ];
  assert_outcomes(with_env, &rows);
  assert_outcomes(without_env, &rows);
}

/// `${?p.q}` reads the object `p.q` while `p.y` still hides its variable. The layer that writes `p.q` keeps that value.
#[test]
fn an_object_that_a_reference_has_read_keeps_its_value_in_the_stack() {
  assert_outcomes(
    with_env,
    &[
      ("p = ${?u}, p.q.x = ${?p.y}, p.y = ${?u}, p = ${?p.q}", r#"{"p":{"q":{}}}"#),
      // A higher layer has lost another entry.
      ("p = ${?u}, p.q.x = ${?p.y}, p.y = ${?u}, p = ${?p.q}, p.z = ${?u}", r#"{"p":{"q":{}}}"#),
      // `${?p}` evaluates the lower layers as a stack of its own.
      ("p = ${p.q}, p.q.x = ${?p.y}, p = ${?p}, p = ${?p.q}", r#"{"p":{"q":{"x":"PY"},"x":"PY"}}"#),
      // Without the reader, nothing is kept.
      ("p = ${?u}, p.q.x = ${?p.y}, p.y = ${?u}", r#"{"p":{"q":{"x":"PY"}}}"#),
      ("p.q.x = ${?p.y}, p.y = 1, p = ${?p.q}", r#"{"p":{"q":{"x":1},"x":1,"y":1}}"#),
    ],
  );
}

struct Includes(&'static str);

impl IncludeResolver for Includes {
  fn resolve(&self, request: &IncludeRequest) -> Result<IncludeOutcome, IncludeError> {
    Ok(IncludeOutcome::Found(vec![ConfigSource::new(request.target(), SourceSyntax::Conf, self.0)]))
  }
}

/// The included `${c}` looks back below its layer of `g.c`, where a stack of two is left.
#[test]
fn an_included_reference_that_finds_the_end_of_a_stack_goes_on_to_the_root() {
  let root = "g { include \"f\" }, c = 1, g.c = ${?g.c}";
  let source = ConfigSource::new("root", SourceSyntax::Conf, root);
  let config = Config::parse_source(&source, &Includes("c = ${c}, c = ${?u}"), IncludeOptions::default());
  let resolved = config.and_then(|config| config.resolve_with(ResolveOptions::default()));
  assert_eq!(outcome(resolved), r#"{"c":1,"g":{"c":1}}"#);
}

/// Unresolved lower layers below an entry-lookback cycle keep the omission open identically with no environment,
/// an empty environment, and a populated environment (#10).
#[test]
fn unresolved_lower_layers_below_entry_lookback_match_across_env_modes() {
  let rows = [
    ("b.x = 1, b.x = ${?u}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"x":1},"p":{"q":{},"x":1}}"#),
    ("c = 3, b.x = ${c}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"x":3},"c":3,"p":{"q":{},"x":3}}"#),
    (
      "b = ${?d}, d.x = 1, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}",
      r#"{"b":{"x":1},"d":{"x":1},"p":{"q":{},"x":1}}"#,
    ),
    ("b = ${?a}, a.y = ${?c.y}, a = {}, b.y = {}, c.y = ${?b.y}", r#"{"a":{},"b":{"y":{}},"c":{"y":{}}}"#),
    // Repeated and nested lookback layers still expose lower definitions (R1, R1-3x, R2, R3).
    ("b.x = 3, b = ${?p.q}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"x":3},"p":{"q":{},"x":3}}"#),
    (
      "b.x = 3, b = ${?p.q}, b = ${?p.q}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}",
      r#"{"b":{"x":3},"p":{"q":{},"x":3}}"#,
    ),
    (
      "b = ${?d}, d.x = 1, d = ${?p.q}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}",
      r#"{"b":{"x":1},"d":{"x":1},"p":{"q":{},"x":1}}"#,
    ),
    (
      "b = ${?d}, d = ${?e}, e.x = 1, d = ${?p.q}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}",
      r#"{"b":{"x":1},"d":{"x":1},"e":{"x":1},"p":{"q":{},"x":1}}"#,
    ),
    ("b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{},"p":{"q":{}}}"#),
    ("b = { y = 1 }, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"y":1},"p":{"q":{}}}"#),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
  let mutual =
    [("b = ${?d}, d = ${?b}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{},"d":{},"p":{"q":{}}}"#)];
  assert_outcomes(without_env, &mutual);
  assert_outcomes(with_empty_env, &mutual);
  assert_outcomes(
    with_env,
    &[
      ("b.x = ${?v}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}", r#"{"b":{"x":"V"},"p":{"q":{},"x":"V"}}"#),
      (
        "b = ${?d}, d = ${?b}, b = ${?p.q}, p.x = ${?b.x}, p.q.x = ${?p.x}",
        r#"{"b":{"x":"BX"},"d":{"x":"BX"},"p":{"q":{},"x":"BX"}}"#,
      ),
    ],
  );
}

/// `Config::with_fallback` keeps the hidden value as well as the parser does, and the entries stay readable before the
/// resolve.
#[test]
fn an_unresolved_object_keeps_the_value_that_it_hides_in_a_fallback() {
  let merge = |winner: &str, fallback: &str| {
    Config::parse_str(winner).unwrap().with_fallback(&Config::parse_str(fallback).unwrap())
  };
  let rows = [
    ("p.c.y = ${?u}, p.c.y = ${p.c}", "p = 1", "unresolved"),
    ("a = ${c.m}, c.m.y = ${?u}, c.m.y = ${c.m}", "c = 1", "unresolved"),
    ("p.c.y = ${?u}, p.c.y = ${p.c}", "p = {}", r#"{"p":{"c":{"y":{}}}}"#),
    ("p.c = ${?u}, p.z = 2", "p = 1", r#"{"p":{"z":2}}"#),
    ("c.y = ${?u}, c.y = ${c}", "c = 1", r#"{"c":{"y":{}}}"#),
  ];
  for (winner, fallback, expected) in rows {
    let config = merge(winner, fallback);
    assert_eq!(outcome(config.resolve_with(ResolveOptions::default())), expected, "{winner} over {fallback}");
    assert_eq!(outcome(config.resolve_with_env(ResolveOptions::default(), &VARIABLES)), expected);
  }
  let config = merge("p.c = ${?u}, p.z = 2", "p = 1");
  assert_eq!(config.has_path("p.z"), Ok(true));
  assert_eq!(config.get_int("p.z"), Ok(2));
}

/// An object that stands above a value of another kind ignores later fallbacks, also when it is read before the resolve.
#[test]
fn an_unresolved_object_above_a_hidden_value_ignores_fallbacks_once_it_is_read() {
  let fallback = Config::parse_str("k = 9").unwrap();
  let read = |hocon: &str| {
    let config = Config::parse_str(hocon).unwrap();
    assert_eq!(config.has_path("p"), Ok(true));
    let sub_config = config.get_config("p").unwrap();
    assert_eq!(config.get_value("p"), config.get_object("p").map(ConfigValue::Object));
    outcome(sub_config.with_fallback(&fallback).resolve_with(ResolveOptions::default()))
  };
  assert_eq!(read("p = 1, p.c = ${?u}, p.z = 2"), r#"{"z":2}"#);
  assert_eq!(read("p = 1, p { c = ${?u}, z = 2 }"), r#"{"z":2}"#);
  assert_eq!(read("p.c = ${?u}, p.z = 2"), r#"{"k":9,"z":2}"#);
  // A reference that may add entries leaves the object incomplete.
  let config = Config::parse_str("p = ${?h}, p.c = ${?u}, p.z = 2").unwrap();
  assert_eq!(config.get_config("p"), Err(ConfigError::NotResolved { path: "p".to_owned() }));
}

/// The layers of `y` stand in one object here, so the reference reads the end of the stack of `y`. The value that this
/// object hides stands in the field that the reference names, and not around it.
#[test]
fn a_value_hidden_by_the_whole_object_leaves_the_cycle_open() {
  let rows = [
    ("c = 1, c { y = ${?u}, y = ${c} }", r#"{"c":{"y":{}}}"#),
    ("c = 1, c = { y = ${?u}, y = ${c} }", r#"{"c":{"y":{}}}"#),
    ("c = 1, c { y = ${?u}, y = ${?c} }", r#"{"c":{"y":{}}}"#),
    ("c = ${?h}, h = 1, c { y = ${?u}, y = ${c} }", r#"{"c":{"y":{}},"h":1}"#),
    ("p = ${?u}, p { c = 1, c { y = ${?u}, y = ${p.c} } }", r#"{"p":{"c":{"y":{}}}}"#),
    ("p = { c = 1 }, p = ${?u}, p { c.y = ${?u}, c.y = ${p.c} }", r#"{"p":{"c":{"y":{}}}}"#),
    // Written as two layers of `c`, the same entries close the cycle.
    ("c = 1, c.y = ${?u}, c.y = ${c}", "unresolved"),
    ("p = ${?u}, p { c = 1, c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
}

/// A closed object, or a value of another kind, ends the stack of the entry. A hidden value below it does not count.
#[test]
fn a_layer_that_ends_the_stack_of_an_entry_covers_the_hidden_value_below_it() {
  let rows = [
    (
      "p = { c = 1 }, p = ${?u}, p { c.m = 1, c.m = {}, c.m.y = ${?u}, c.m.y = ${p.c.m} }",
      r#"{"p":{"c":{"m":{"y":{}}}}}"#,
    ),
    ("p = ${?u}, p = {c = 1}, p.c.m = 1, p { c.m.y = ${?u}, c.m.y = ${p.c.m} }", r#"{"p":{"c":{"m":{"y":{}}}}}"#),
    ("p = 1, p = ${?h}, p { c.y = ${?u}, c.y = ${p.c} }, h = {c = 1}", r#"{"h":{"c":1},"p":{"c":{"y":{}}}}"#),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
}

/// The concatenation resolves `g`, after which the variable `g.c` can answer. `d.x` was read before that.
#[test]
fn a_variable_that_shows_during_a_lookup_leaves_the_value_that_was_read() {
  let hocon = "g.c = ${?unset}, b = ${?g.c}, d = { x = 99 }, d = ${?b}, d = { k = ${?g} } { m = 1 }, d = ${?b}, \
               a = ${?d.x}, a = ${?unset}";
  assert_eq!(with_env(hocon), r#"{"a":99,"d":{"k":{},"m":1},"g":{}}"#);
  assert_eq!(without_env(hocon), r#"{"a":99,"d":{"k":{},"m":1,"x":99},"g":{}}"#);
}

/// A list with a reference that has no value fails the resolve below an object that still has references to resolve. An
/// object without references takes the place of the list before the resolve starts.
#[test]
fn an_unresolved_object_keeps_the_list_that_it_hides() {
  let rows = [
    ("p = [${missing}], p.c = ${?u}", "unresolved"),
    ("p = [${p}], p.c = ${?u}", "unresolved"),
    ("p = [${missing}], p.c = ${p.d}, p.d = 2", "unresolved"),
    ("p = [${missing}], p = {c = 1}", r#"{"p":{"c":1}}"#),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
}

/// `p = ${p.z}` reads the entry below its own layer, and `${?p}` in that entry leads back to the object there. An entry
/// with one definition has nothing else to read, so the cycle is closed and the required reference has no value (#10).
#[test]
fn an_entry_that_leads_back_to_the_object_below_its_reader_closes_the_cycle() {
  let rows = [
    ("p.z = ${?p}, p = ${p.z}", "unresolved"),
    ("p.z = ${?p}, p.k = 1, p = ${p.z}", "unresolved"),
    ("p.z = ${?q}, q = ${?p}, p = ${p.z}", "unresolved"),
    ("p.z = ${?p}, p = ${?u}, p = ${p.z}", "unresolved"),
    ("p = {}, p.z = ${?p}, p = ${p.z}", "unresolved"),
    ("p.z = ${?p}, p = ${?p.z}", r#"{"p":{}}"#),
    // A second definition answers, and an object that is written there is a value of its own.
    ("p.z = ${?u}, p.z = ${?p}, p = ${p.z}", r#"{"p":{"z":{}}}"#),
    ("p.z = {k = 1}, p.z = ${?p}, p = ${p.z}", r#"{"p":{"k":1,"z":{"k":1,"z":{"k":1}}}}"#),
    ("p.z = {m = ${?p}}, p = ${p.z}", r#"{"p":{"z":{}}}"#),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
}

/// `b01 = ${?b02}, b01 = ${?b02}, ...` down to two layers that refer to `end`, and the objects of all levels, which have
/// the fields of `object`. Every name stands below `prefix`.
fn two_layers_at_each_level(levels: usize, prefix: &str, end: &str, object: &str) -> (String, String) {
  let names: Vec<String> = (1..=levels).map(|level| format!("b{level:02}")).collect();
  let targets = names.iter().skip(1).map(|name| format!("{prefix}{name}")).chain([end.to_owned()]);
  let layer = |(name, to): (&String, String)| format!("{prefix}{name} = ${{?{to}}}, ").repeat(2);
  let objects: Vec<String> = names.iter().map(|name| format!(r#""{name}":{object}"#)).collect();
  (names.iter().zip(targets).map(layer).collect(), objects.join(","))
}

/// The layers end at `${?p.q}`, where `p.x` and `p.q.x` close a cycle through all levels.
fn repeated_layers(levels: usize) -> (String, String) {
  let (layers, objects) = two_layers_at_each_level(levels, "", "p.q", "{}");
  (format!("{layers}p.x = ${{?b01.x}}, p.q.x = ${{?p.x}}"), format!(r#"{{{objects},"p":{{"q":{{}}}}}}"#))
}

/// The layers end at `e`, whose entry refers to an object with an entry that has no value.
fn repeated_layers_above_an_omission(levels: usize) -> (String, String) {
  let (layers, objects) = two_layers_at_each_level(levels, "", "e", r#"{"k":{"z":{}}}"#);
  (
    format!("{layers}e = {{ k = ${{?g}} }}, g.c = ${{?u}}, g.z = {{}}"),
    format!(r#"{{{objects},"e":{{"k":{{"z":{{}}}}}},"g":{{"z":{{}}}}}}"#),
  )
}

/// The same layers below `c`, and a reader that enters them at the first level. The fields of the other document are
/// resolved in the order of their hashes, which may begin near the last level.
fn read_layers_above_an_omission(levels: usize) -> (String, String) {
  let (layers, objects) = two_layers_at_each_level(levels, "c.", "e", r#"{"k":{"z":{}}}"#);
  (
    format!("a = ${{?c.b01}}, {layers}e = {{ k = ${{?g}} }}, g.c = ${{?u}}, g.z = {{}}"),
    format!(r#"{{"a":{{"k":{{"z":{{}}}}}},"c":{{{objects}}},"e":{{"k":{{"z":{{}}}}}},"g":{{"z":{{}}}}}}"#),
  )
}

/// Each level has two equal layers. Following both of them to the end would double the steps at each level, and take
/// more than the default limit of 100,000 from 12 levels on (#10).
#[test]
fn repeated_optional_layers_do_not_double_the_steps_at_each_level() {
  for levels in [2, 12, 15, 20] {
    let (hocon, expected) = repeated_layers(levels);
    for resolve in [without_env, with_empty_env, with_env] {
      assert_eq!(resolve(&hocon), expected, "{levels} levels");
    }
  }
}

/// The search for `b01.k.c` goes through the layers of `b02.k`, which were read before, and asks there for `b03.k` again.
/// That answer does not depend on `b02.k`. To look it up anew would double the steps at each level, and take more than
/// the default limit from 21 to 34 levels, and from 12 to 25 levels below `c` (#10).
#[test]
fn repeated_layers_above_an_omission_do_not_double_the_steps_at_each_level() {
  for levels in [1, 2, 12, 18, 21, 25, 30, 34, 40, 50] {
    for document in [repeated_layers_above_an_omission, read_layers_above_an_omission] {
      let (hocon, expected) = document(levels);
      for resolve in [without_env, with_empty_env, with_env] {
        assert_eq!(resolve(&hocon), expected, "{levels} levels of {hocon}");
      }
    }
  }
}

#[test]
fn the_steps_of_repeated_optional_layers_stay_far_below_the_limit() {
  let cycles = [(5, 500), (10, 1000), (20, 3000)].map(|(levels, steps)| (steps, repeated_layers(levels)));
  let omissions = [(8, 1000), (20, 2000), (30, 5000), (40, 5000)]
    .map(|(levels, steps)| (steps, repeated_layers_above_an_omission(levels)));
  let readers =
    [(10, 1500), (20, 5000), (40, 5000)].map(|(levels, steps)| (steps, read_layers_above_an_omission(levels)));
  for (max_steps, (hocon, expected)) in cycles.into_iter().chain(omissions).chain(readers) {
    let options = ResolveOptions::default().with_max_steps(max_steps);
    let resolved = Config::parse_str(&hocon).and_then(|config| config.resolve_with_env(options, &VARIABLES));
    assert_eq!(outcome(resolved), expected, "{max_steps} steps for {hocon}");
  }
}

/// The lookup of `d` reads `d.x` for a reader that has met the field again, and for one that has not. Only the second is
/// led back by `Resolver::visit_of_entry`, so the two have different answers, and none may stand for the other. A
/// resolution that keeps no answers gives these values.
///
/// `com.typesafe:config:1.4.9` gives `{"k":42}` for `d`, where the re-entry rule of `visit_of_entry` gives 42. That rule is
/// open in #10.
#[test]
fn a_reader_that_has_met_its_field_again_does_not_share_its_answers() {
  let expected = r#"{"a":{"k":{"x":42}},"b":{"k":{"x":42}},"c":{"k":42},"d":42,"f":{"x":42}}"#;
  let fields = "a.k = ${?f}, f = { x = ${?d} }, d = { k = 42 }, d = ${?b}, d = ${?c.k}";
  for hocon in [
    [fields, ", e = ${?d.sub}, c = ${?d}, c = ${?b}, c = ${?e}, c = { k = ${?u} }, b = ${?a}"].concat(),
    [fields, ", c = ${?d}, c = ${?b}, c = { k = ${?u} }, b = ${?a}"].concat(),
  ] {
    for resolve in [without_env, with_empty_env] {
      assert_eq!(resolve(&hocon), expected, "{hocon}");
    }
  }
}

/// Re-entering a field with a multi-layer merge stack while resolving its enclosing object yields omission rather than
/// closing a cycle, unless the layer is a single-layer stack, reached by lookback, or stands above a value that an
/// object around it hides (#10).
#[test]
fn reentering_a_multi_layer_field_resolves_its_enclosing_object() {
  let rows = [
    ("c.y = ${?u}, c.y = ${?c}", r#"{"c":{"y":{}}}"#),
    ("c.y = ${?u}, c.y = ${c}", r#"{"c":{"y":{}}}"#),
    ("c.y = ${c}, c.y = ${?u}", r#"{"c":{"y":{}}}"#),
    ("c.y = ${?c}, c.y = ${c}", r#"{"c":{"y":{}}}"#),
    ("c.y = ${c}, c.y = ${?c}", "unresolved"),
    ("c.y = ${c}, c.y = ${c}", "unresolved"),
    ("c.y = ${?u}, c.y = ${c}, c.y = ${c}", r#"{"c":{"y":{"y":{}}}}"#),
    ("c.y = ${c}, c.y = ${c}, c.y = ${?u}", "unresolved"),
    ("c = 1, c.y = ${?u}, c.y = ${?c}", r#"{"c":{}}"#),
    ("c = 1, c.y = ${?u}, c.y = ${c}", "unresolved"),
    ("p = ${?u}, p { c = 1, c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
    ("p = ${?u}, p { c = 1, c.y = ${?u}, c.y = ${?p.c} }", r#"{"p":{"c":{}}}"#),
    ("a = ${?u}, a { p = ${?u}, p { c = 1, c.y = ${?u}, c.y = ${a.p.c} } }", "unresolved"),
    // The object that is merged on top keeps hiding the value below it, one level up or behind another layer.
    ("a = ${c.m}, c = 1, c.m.y = ${?u}, c.m.y = ${c.m}", "unresolved"),
    ("c = 1, c.m.y = ${?u}, c.m.y = ${c.m}, a = ${c.m}", "unresolved"),
    ("c = 1, c.m.y = ${?u}, c.m.y = ${c.m}", "unresolved"),
    ("c = 1, c.m.y = ${?u}, c.m.y = ${?c.m}", r#"{"c":{"m":{}}}"#),
    ("p = 1, p = ${?u}, p { c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
    ("p = 1, p = ${?u}, p { c.y = ${?u}, c.y = ${?p.c} }", r#"{"p":{"c":{}}}"#),
    ("p = 1, p { c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
    ("p = 1, p = ${?q}, q = {z = 1}, p { c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
    ("p = ${?h}, h = 1, p { c.y = ${?u}, c.y = ${p.c} }", "unresolved"),
    // The hidden value stands in an object below the entry.
    ("p = ${?u}, p = {c = 1}, p { c.m.y = ${?u}, c.m.y = ${p.c.m} }", "unresolved"),
    ("p = {c = 1}, p = ${?u}, p { c.m.y = ${?u}, c.m.y = ${p.c.m} }", "unresolved"),
    ("p = {c = 1}, p = ${?u}, p.c = ${?u}, p { c.m.y = ${?u}, c.m.y = ${p.c.m} }", "unresolved"),
    ("p = ${?u}, p { c = 1, c = ${?u}, c.m.y = ${?u}, c.m.y = ${p.c.m} }", "unresolved"),
    // Without a hidden value, or with a resolved object in between, the reference reads the end of the stack.
    ("a = ${c.m}, c.m.y = ${?u}, c.m.y = ${c.m}", r#"{"a":{"y":{}},"c":{"m":{"y":{}}}}"#),
    ("a = ${c.m}, c = 1, c = {}, c.m.y = ${?u}, c.m.y = ${c.m}", r#"{"a":{"y":{}},"c":{"m":{"y":{}}}}"#),
    ("p = ${?u}, p { c.y = ${?u}, c.y = ${p.c} }", r#"{"p":{"c":{"y":{}}}}"#),
    ("p = 1, p = {}, p { c.y = ${?u}, c.y = ${p.c} }", r#"{"p":{"c":{"y":{}}}}"#),
    ("p = 1, p = {}, p = ${?u}, p { c.y = ${?u}, c.y = ${p.c} }", r#"{"p":{"c":{"y":{}}}}"#),
    ("p = ${?u}, p { c = 1, c.y = 2, c.y = ${p.c} }", r#"{"p":{"c":{"y":{"y":2}}}}"#),
    (
      "p = { c = 1, c.z = 2 }, p = ${?q}, q = { c = { y = ${?u}, y = ${p.c} } }",
      r#"{"p":{"c":{"y":{"z":2},"z":2}},"q":{"c":{"y":{"z":2}}}}"#,
    ),
    ("c = {}, b.y = ${?b}, c = ${?b}, b = ${?b}, b = ${?c.y}", r#"{"b":{},"c":{}}"#),
    ("a = ${?b.y}, a.y = ${?a}, b = ${?c.y}, a = ${?b.y}, b = ${?a.y}", r#"{"a":{}}"#),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);

  for included in ["c = ${?u}, c = ${?h}", "c = ${?h}, c = ${?u}"] {
    let source = ConfigSource::new("root", SourceSyntax::Conf, "h { include \"f\" }, g = ${?h}");
    let config = Config::parse_source(&source, &Includes(included), IncludeOptions::default());
    let resolved = config.and_then(|config| config.resolve_with(ResolveOptions::default()));
    assert_eq!(outcome(resolved), r#"{"g":{"c":{}},"h":{"c":{}}}"#, "{included}");
  }
}

/// When a path continues beyond a substitution whose target leads back to itself, that substitution closes the cycle
/// and leaves lower layers readable (#10).
#[test]
fn continuing_past_a_cyclic_substitution_leaves_lower_layers_readable() {
  let rows = [
    ("b.y = 1, b.y = ${?c}, c.y = ${?b.y}, b = ${?c.y}, a = ${?c}", r#"{"a":{"y":1},"b":1,"c":{"y":1}}"#),
    ("b.y = 1, b.y = ${?c}, c.y = ${b.y}, b = ${?c.y}, a = ${?c}", r#"{"a":{"y":1},"b":1,"c":{"y":1}}"#),
    ("b.y = 1, b.y = ${?c}, c.y = ${?b.y}, b = ${c.y}, a = ${?c}", "unresolved"),
  ];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
  assert_outcomes(with_env, &rows);
}
