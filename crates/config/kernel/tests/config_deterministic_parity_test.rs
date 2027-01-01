// SPDX-License-Identifier: Apache-2.0

//! Documents for which the published `com.typesafe:config:1.4.9` gives one outcome, whatever the fields are called (#10).
//!
//! The expected outcomes were observed on that jar for 24 namings of the fields of each document.

mod support;

use fraktor_config_kernel::{include::IncludeOptions, resolve::ResolveOptions, Config, ConfigError};
use fraktor_config_port::{ConfigSource, IncludeError, IncludeOutcome, IncludeRequest, IncludeResolver, SourceSyntax};

use support::{assert_outcomes, NamedAfterPaths};

const VARIABLES: NamedAfterPaths = NamedAfterPaths(&["a.k", "a.x", "b.x", "b.y", "c.k", "c.y", "d", "v"]);

const NO_VARIABLES: NamedAfterPaths = NamedAfterPaths(&[]);

fn outcome(result: Result<Config, ConfigError>) -> String {
  match result {
    | Ok(config) => config.to_string(),
    | Err(ConfigError::UnresolvedSubstitution { .. }) => "unresolved".to_owned(),
    | Err(ConfigError::WrongType { .. }) => "wrong type".to_owned(),
    | Err(error) => error.to_string(),
  }
}

fn without_env(hocon: &str) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve()))
}

fn with_empty_env(hocon: &str) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with_env(ResolveOptions::default(), &NO_VARIABLES)))
}

fn with_env(hocon: &str) -> String {
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with_env(ResolveOptions::default(), &VARIABLES)))
}

fn in_two_steps(hocon: &str) -> String {
  let partial = ResolveOptions::default().with_allow_unresolved(true);
  outcome(Config::parse_str(hocon).and_then(|config| config.resolve_with(partial)).and_then(|config| config.resolve()))
}

fn in_two_steps_with_env(hocon: &str) -> String {
  let partial = ResolveOptions::default().with_allow_unresolved(true);
  let config = Config::parse_str(hocon).and_then(|config| config.resolve_with_env(partial, &VARIABLES));
  outcome(config.and_then(|config| config.resolve_with_env(ResolveOptions::default(), &VARIABLES)))
}

struct Included(&'static str);

impl IncludeResolver for Included {
  fn resolve(&self, request: &IncludeRequest) -> Result<IncludeOutcome, IncludeError> {
    Ok(IncludeOutcome::Found(vec![ConfigSource::new(request.target(), SourceSyntax::Conf, self.0)]))
  }
}

fn parse_included(root: &str, included: &'static str) -> Result<Config, ConfigError> {
  let source = ConfigSource::new("root", SourceSyntax::Conf, root);
  Config::parse_source(&source, &Included(included), IncludeOptions::default())
}

fn assert_included(rows: &[(&NamedAfterPaths, &str, &'static str, &str)]) {
  for (variables, root, included, expected) in rows {
    let resolved =
      parse_included(root, included).and_then(|config| config.resolve_with_env(ResolveOptions::default(), *variables));
    assert_eq!(outcome(resolved), *expected, "{root} with {included}");
  }
}

/// The whitespace between a missing operand and the first value is a string, which does not join an object or a list.
#[test]
fn whitespace_after_a_missing_operand_is_text() {
  assert_outcomes(
    without_env,
    &[
      ("b.k = 1, a = ${?u} ${?b}", "wrong type"),
      ("b.k = 1, a = ${?u} ${b}", "wrong type"),
      ("b = [1], a = ${?u} ${?b}", "wrong type"),
      ("b.k = 1, a = ${?u}${?u} ${?b}", "wrong type"),
      ("b.k = 1, a = ${?u} ${?u}${?b}", "wrong type"),
      ("a = ${?u} ${?u} {k = 2}", "wrong type"),
      ("b.k = 1, a = [${?u} ${?b}]", "wrong type"),
      ("b.k = 1, a = 1, a = ${?u} ${?b}", "wrong type"),
    ],
  );
  assert_outcomes(in_two_steps, &[("b.k = ${?w}, a = ${?u} ${?b}", "wrong type")]);
}

/// After an object or a list, and next to a literal one, the whitespace has no meaning.
#[test]
fn whitespace_counts_as_text_only_before_the_first_value() {
  assert_outcomes(
    without_env,
    &[
      ("b.k = 1, a = ${?b} ${?u}", r#"{"a":{"k":1},"b":{"k":1}}"#),
      ("b.k = 1, a = ${?u}${?b}", r#"{"a":{"k":1},"b":{"k":1}}"#),
      ("a = ${?u} {k = 1}", r#"{"a":{"k":1}}"#),
      ("a = ${?u} [2]", r#"{"a":[2]}"#),
      ("b.k = 1, a = {} ${?u} ${?b}", r#"{"a":{"k":1},"b":{"k":1}}"#),
      ("b = [1], a = [] ${?u} ${?b}", r#"{"a":[1],"b":[1]}"#),
      ("b.k = 1, a = ${?u} ${?b}, a = 1", r#"{"a":1,"b":{"k":1}}"#),
    ],
  );
}

#[test]
fn literal_operands_join_before_any_reference_is_read() {
  assert_outcomes(
    without_env,
    &[
      ("b = ${?a} 1 [], b = 1", "wrong type"),
      ("b = ${?a} {} [], b = 1", "wrong type"),
      ("b = ${?a} [${u}] {k = 1}, b = 1", "wrong type"),
      (r#"b = ${?a} {k = 1} "", b = 1"#, "wrong type"),
      ("b = ${?a} t {}, b = 1", "wrong type"),
      ("b = ${?a} [] 1, b = 1", "wrong type"),
      ("b = ${?a} [] ${?c} {}, b = 1", r#"{"b":1}"#),
      ("b = ${?a} [] t, b = 1", r#"{"b":1}"#),
      (r#"b = ${?a} {k = 1} {"0" = 2} [3]"#, r#"{"b":[2,3]}"#),
      ("b = ${?c} {k = ${a}} {k = 1}, c.k = 1", r#"{"b":{"k":1},"c":{"k":1}}"#),
    ],
  );
}

#[test]
fn a_hidden_entry_is_evaluated_unless_the_object_above_hides_all_of_its_layer() {
  assert_outcomes(
    without_env,
    &[
      ("b.k = ${u}, b.y = 1, b = ${?c}, c.k = 1", "unresolved"),
      ("b.k = ${u}, b.y = 1, b = ${?c}, b.k = 1", "unresolved"),
      ("b.k = [${u}], b.y = 1, b = ${?c}, c.k = 1", "unresolved"),
      ("b.k.k = ${u}, b = ${?c}, c.k.k = 1", "unresolved"),
      ("c.x = ${c.y}, c.k = 1, c = ${?b}, b.x = 1", "unresolved"),
      ("b.k = ${u}, b = ${?c}, c.k = 1", r#"{"b":{"k":1},"c":{"k":1}}"#),
      (
        "b.k = ${u}, b.y = 1, b = ${?c}, c = {k = 1, y = 2, z = 3}",
        r#"{"b":{"k":1,"y":2,"z":3},"c":{"k":1,"y":2,"z":3}}"#,
      ),
      ("b.k.k = ${u}, b.k.y = 1, b = ${?c}, c.k = 1", r#"{"b":{"k":1},"c":{"k":1}}"#),
      ("b.k = ${u}, b = ${?c}, b.k = 1", r#"{"b":{"k":1}}"#),
      ("b.k = ${u}, b.k = 1", r#"{"b":{"k":1}}"#),
      ("b = ${u}, b = ${?c}, c = 1", r#"{"b":1,"c":1}"#),
      ("b.k = ${u}, c.k = 1, b = {k = 1}", r#"{"b":{"k":1},"c":{"k":1}}"#),
    ],
  );
}

#[test]
fn a_reference_in_a_hidden_entry_reads_the_value_that_hides_it() {
  assert_outcomes(
    without_env,
    &[
      ("c.x = ${c.x}, c.k = 1, c = ${?b}, b.x = 1", r#"{"b":{"x":1},"c":{"k":1,"x":1}}"#),
      ("c.x = [${c.x}], c.k = 1, c = ${?b}, b.x = 1", r#"{"b":{"x":1},"c":{"k":1,"x":1}}"#),
      ("c.x = ${c.x}, c.k = 1, c = {x = 1} ${?b}", r#"{"c":{"k":1,"x":1}}"#),
      ("a = 1, a = {y = 1, x.k = ${a.x}}, a.x = 1", r#"{"a":{"x":1,"y":1}}"#),
      ("a = [], a = {y = 1, x = [{k = ${a.x}}]}, a.x = 1", r#"{"a":{"x":1,"y":1}}"#),
    ],
  );
}

/// That holds for the layers below the value as well, down to the first one that hides the rest. Entries that are not on
/// the path stay unread.
#[test]
fn a_path_through_a_merge_stack_resolves_every_reference_in_it() {
  assert_outcomes(
    without_env,
    &[
      ("c = ${b}, c = [${?c.x}]", "unresolved"),
      ("a = ${u}, a.x = 1, a = ${?a.x}", "unresolved"),
      ("a = ${u}, a.x = 1, a = [${?a.x}]", "unresolved"),
      ("a = ${u}, a = [${?v}], a = ${?a.x}", "unresolved"),
      ("a.x = ${u}, a.x = ${?b}, a = [${?a.x.y}], b.y = 1", "unresolved"),
      ("a = ${a}, a.x = 1, a = ${?a.x}", "unresolved"),
      ("c = ${?a} 1, c = [${?c.x}], a.k = 1", "wrong type"),
    ],
  );
  assert_outcomes(with_env, &[("c += 1, c = [${?c.k}]", "wrong type")]);
  assert_outcomes(
    without_env,
    &[
      ("c = ${b}, c = [${?c}]", r#"{"c":[]}"#),
      ("c = ${b}, c = 1, c = [${?c.x}]", r#"{"c":[]}"#),
      ("a = ${u}, a = ${?b}, a.x = 1, a = ${?a.x}, b = 1", r#"{"a":1,"b":1}"#),
      ("a.y = ${u}, a = ${?b}, a.x = 1, a = ${?a.x}", r#"{"a":1}"#),
      ("a = [${u}], a.x = 1, a = ${?a.x}", r#"{"a":1}"#),
      ("b = ${u}, b = [${?a}], b = [${?b.k}]", "unresolved"),
      ("b = ${u}, b = [${?a}], k = ${?b.k}, b.k = 1", r#"{"b":{"k":1},"k":1}"#),
      ("a = ${c}, a = [${?a.k}], a.y = 1", r#"{"a":{"y":1}}"#),
      ("a = ${c}, a = [${?v}], a = {k = 1, y = ${?a.x}}", "unresolved"),
    ],
  );
}

#[test]
fn a_concatenation_on_the_way_of_a_path_is_read_once() {
  assert_outcomes(
    without_env,
    &[
      ("c.y += 1, c = ${?c.y.y}", r#"{"c":{"y":[1]}}"#),
      ("c.y = 1 ${?c.y}, c = ${?d}, d = ${?c.y.y}", r#"{"c":{"y":"1 "}}"#),
      ("c.y = ${?c.k} 1, c.k = ${?c.y}, c = ${?c.y.y}", r#"{"c":{"k":" 1","y":" 1"}}"#),
      ("d += ${?a}, a = 1, a = ${?d.x}", r#"{"a":1,"d":[1]}"#),
    ],
  );
  assert_outcomes(
    with_empty_env,
    &[
      ("d = ${?b} 1, b.x = ${?d.y}", "wrong type"),
      ("d += ${?b}, b.x = ${?d.y}", r#"{"b":{},"d":[{}]}"#),
      ("d = {k = 1} ${?b.x}, b.x = ${?d.k}", r#"{"b":{"x":1},"d":{"k":1}}"#),
    ],
  );
  assert_outcomes(
    without_env,
    &[
      ("b = 1, d += ${b}, b = ${?d.x}", r#"{"b":1,"d":[1]}"#),
      ("b.k = 1, d += ${b}, b.k = ${?d.x}", r#"{"b":{"k":1},"d":[{"k":1}]}"#),
      ("b.y = ${?c}, b.k = 1, a = 1 ${?b}, a = ${?b}", "wrong type"),
    ],
  );
}

#[test]
fn a_reference_from_inside_an_object_reads_the_whole_field() {
  assert_outcomes(
    without_env,
    &[
      ("a = {y = 1, y = {y = 1, y = ${?a}}}", r#"{"a":{"y":{"y":{"y":{"y":1}}}}}"#),
      ("a.z = 1, a = ${?c} {y = ${?a}}", r#"{"a":{"y":{"z":1},"z":1}}"#),
      ("d.k = ${?d}, a = ${?d}, c = ${?a.k}", r#"{"a":{},"d":{}}"#),
      ("c.k = ${?a}, y = ${?c.k}, a = ${?c}", r#"{"a":{},"c":{}}"#),
      ("c = ${a.k.k}, a.k = 1, a.k = ${?a}", r#"{"a":{"k":{"k":1}},"c":1}"#),
      ("c = ${?a.k.k}, a.k.z = 1, a.k = ${?a}", r#"{"a":{"k":{"k":{"z":1},"z":1}},"c":{"z":1}}"#),
    ],
  );
  assert_outcomes(with_env, &[("a = ${a}, a.y = ${?a.k}", r#"{"a":{"k":"AK","x":"AX","y":"AK"}}"#)]);
}

/// Another layer or operand can then hide the entry that waits.
#[test]
fn a_partial_resolve_joins_objects_and_lists_that_wait() {
  assert_outcomes(
    in_two_steps,
    &[
      ("b = ${?u} {k = ${a}}, b.k = 1", r#"{"b":{"k":1}}"#),
      ("b = {k = ${a}} ${?c}, c.k = 1", r#"{"b":{"k":1},"c":{"k":1}}"#),
      ("d += ${b}, d.k = 1", r#"{"d":{"k":1}}"#),
      ("d = {}, d += ${b}", "wrong type"),
    ],
  );
  assert_outcomes(in_two_steps_with_env, &[("b = {k = ${u}} ${?c}", r#"{"b":{"k":"CK","y":"CY"}}"#)]);
  assert_outcomes(
    in_two_steps,
    &[
      ("b = {k = ${a}} ${?c}, c.x = 1", "unresolved"),
      ("b = {k = ${d}} ${?c}, c.k = 1, d = 1", r#"{"b":{"k":1},"c":{"k":1},"d":1}"#),
      ("d = [${a}], d += 1, d.x = 1", r#"{"d":{"x":1}}"#),
      ("d = [${a}], d = ${?d}, d.x = 1", r#"{"d":{"x":1}}"#),
      ("d = 1, d = [${a}], d = ${?d}, d.x = 1", "unresolved"),
      ("d = [${a}], d = ${?d}, d.x = ${w}", "unresolved"),
      ("d = [${a}], d = ${?d}, d.x = ${?w}", r#"{"d":{}}"#),
    ],
  );
}

/// The object has replaced the list, so nothing merges with it after the first step, just as in a single one.
#[test]
fn a_partial_resolve_closes_an_object_above_a_list_that_waits() {
  assert_outcomes(
    in_two_steps,
    &[("d = [${a}], d = ${?d}, d.x = 1, f.z = 2, f = ${?d}", r#"{"d":{"x":1},"f":{"x":1}}"#)],
  );
  let partial = ResolveOptions::default().with_allow_unresolved(true);
  let closed = Config::parse_str("d = [${a}], d = ${?d}, d.x = 1").and_then(|config| config.resolve_with(partial));
  let below = Config::parse_str("d.z = 2");
  let merged = closed.and_then(|closed| Ok(closed.with_fallback(&below?)));
  assert_eq!(outcome(merged.and_then(|config| config.resolve())), r#"{"d":{"x":1}}"#);
}

#[test]
fn a_partial_resolve_keeps_an_optional_reference_into_a_required_cycle() {
  assert_outcomes(
    in_two_steps_with_env,
    &[("b = ${?d}, d = ${b}", "unresolved"), ("c = ${b.x}, b.x = ${?c}", "unresolved"), ("b = ${?d}, d = ${?b}", "{}")],
  );
}

#[test]
fn a_list_in_a_replacing_object_reads_the_variable_of_its_own_field() {
  assert_outcomes(
    with_env,
    &[
      ("a = 1, a.x = [${?a.x}]", r#"{"a":{"x":["AX"]}}"#),
      ("a = 1, a.x = [1] [${?a.x}]", r#"{"a":{"x":[1,"AX"]}}"#),
      ("a = 1, a.x = [{k = ${?a.x}}]", r#"{"a":{"x":[{"k":"AX"}]}}"#),
      ("a = 1, a.x = 2, a.x = [${?a.x}]", r#"{"a":{"x":[]}}"#),
      ("a.x = [${?a.x}]", r#"{"a":{"x":[]}}"#),
    ],
  );
}

#[test]
fn a_self_reference_in_an_included_file_looks_back_at_its_own_place() {
  assert_included(&[
    (&VARIABLES, r#"a = {include "f"}"#, "b = ${?b.y} 1", r#"{"a":{"b":" 1"}}"#),
    (&NO_VARIABLES, r#"a = {include "f"}, b.y = 1"#, "b = ${?b.y} 1", r#"{"a":{"b":" 1"},"b":{"y":1}}"#),
    (&VARIABLES, r#"a = {include "f"}"#, "b = ${b.y} 1", "unresolved"),
    (&VARIABLES, r#"a = {include "f"}"#, "b += ${?b.y}", r#"{"a":{"b":[]}}"#),
    (&NO_VARIABLES, r#"a = {include "f"}, b.y = 1"#, "b = [${?b.y}]", r#"{"a":{"b":[1]},"b":{"y":1}}"#),
    (&NO_VARIABLES, r#"a = {include "f"}, b.y = 1"#, "b.z = 1, b = ${?b.y} 1", r#"{"a":{"b":"1 1"},"b":{"y":1}}"#),
  ]);
}

/// Only the field that is being evaluated ends the lookup at the place of the `include` statement.
#[test]
fn an_included_path_into_a_field_without_a_value_goes_on_to_the_root() {
  assert_included(&[
    (&NO_VARIABLES, r#"a = {include "f"}, b.y = 1"#, "b = ${?b}, c = ${?b.y}", r#"{"a":{"c":1},"b":{"y":1}}"#),
    (
      &NO_VARIABLES,
      r#"a = {include "f"}, b.y = 1, e = ${?e}, a = ${?e}"#,
      "c = ${b.y}",
      r#"{"a":{"c":1},"b":{"y":1}}"#,
    ),
    (&NO_VARIABLES, r#"a = {include "f"}, a = {} ${?a}, d = 1"#, "c = ${d}", r#"{"a":{"c":1},"d":1}"#),
    (&NO_VARIABLES, r#"a = ${?a}, a = {include "f"}, d = 1"#, "y = ${?d}", r#"{"a":{"y":1},"d":1}"#),
  ]);
}

#[test]
fn an_included_reference_goes_on_to_the_root_when_its_object_has_replaced_a_value() {
  assert_included(&[
    (&NO_VARIABLES, r#"a = 1, d = 1, a = {include "f"}"#, "d = ${?d}", r#"{"a":{"d":1},"d":1}"#),
    (&NO_VARIABLES, r#"a = 1, b = ${?c}, c = 2, a = {include "f"}"#, "b = ${?b}", r#"{"a":{"b":2},"b":2,"c":2}"#),
    (&NO_VARIABLES, r#"a = 1, d = 1, a = {include "f"}"#, "d = ${d}", r#"{"a":{"d":1},"d":1}"#),
    (&NO_VARIABLES, r#"a = 1, x = 1, a = {include "f"}"#, "x = [${x}]", r#"{"a":{"x":[1]},"x":1}"#),
    (&NO_VARIABLES, r#"a = 1, x = 1, a = {include "f"}"#, "x = [${?x}]", r#"{"a":{"x":[1]},"x":1}"#),
    (&VARIABLES, r#"a = 1, d = 1, a = {include "f"}"#, "d = ${?d}", r#"{"a":{"d":1},"d":1}"#),
    (&VARIABLES, r#"a = 1, a = {include "f"}"#, "d = ${d}", r#"{"a":{"d":"D"}}"#),
    (&VARIABLES, r#"b = 1, b = {include "f"}"#, "x = ${?x}", r#"{"b":{}}"#),
    (&VARIABLES, r#"b = 1, b = {include "f"}"#, "y = ${?c.k}, c.k = ${?u}", r#"{"b":{"c":{},"y":"CK"}}"#),
    (&VARIABLES, r#"b = 1, b = {include "f"}"#, "b = ${?b}", r#"{"b":{}}"#),
  ]);
}

/// An included reference can go on to the root without an environment as well, so the outcome is the one with an empty
/// environment. In the first document, the hash order of the jar decides whether `p.a` exists. It does not for these
/// names.
#[test]
fn an_included_reference_to_an_omitted_entry_goes_on_to_the_root_without_an_environment() {
  for (root, included, expected) in [
    (
      r#"p = {include "f"}, g.c = 1"#,
      "g.c = ${?unset}, a = ${?m}, a = ${?unset}, m = ${?g.c}",
      r#"{"g":{"c":1},"p":{"g":{},"m":1}}"#,
    ),
    (r#"p = {include "f"}, p = {g.c = ${?unset}}, g.c = 1"#, "m = ${?g.c}", r#"{"g":{"c":1},"p":{"g":{},"m":1}}"#),
  ] {
    let without_env = parse_included(root, included).and_then(|config| config.resolve());
    assert_eq!(outcome(without_env), expected, "{root} with {included}, without an environment");
    assert_included(&[(&NO_VARIABLES, root, included, expected)]);
  }
}

#[test]
fn a_merge_stack_keeps_track_of_lost_entries_without_an_environment() {
  let rows = [("c = ${?a.k}, a.k.k = ${?c}, a = ${?c}", r#"{"a":{"k":{}},"c":{}}"#)];
  assert_outcomes(without_env, &rows);
  assert_outcomes(with_empty_env, &rows);
}

/// The reference goes on to the root because its object has replaced a value. It is the same reference there, so it
/// leaves the same value behind and reads it once.
#[test]
fn an_included_reference_copies_a_value_from_the_root_once() {
  let partial = ResolveOptions::default().with_allow_unresolved(true);
  for value in ["[${u}]", "{k = [${u}]}"] {
    let in_place = Config::parse_str(&format!("a = 1, d = {value}, a = {{d = ${{d}}}}")).expect("the root parses");
    let included = parse_included(&format!(r#"a = 1, d = {value}, a = {{include "f"}}"#), "d = ${d}");
    let included = included.expect("the root and the included document parse");
    assert_eq!(included.resolve_with(partial), in_place.resolve_with(partial), "{value}");
  }
  let text = "x".repeat(100);
  let included = parse_included(&format!(r#"a = 1, d = {text}, a = {{include "f"}}"#), "d = ${?d}");
  let limited = included.and_then(|config| config.resolve_with(ResolveOptions::default().with_max_bytes(150)));
  assert_eq!(outcome(limited), format!(r#"{{"a":{{"d":"{text}"}},"d":"{text}"}}"#));
}
