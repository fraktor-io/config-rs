// SPDX-License-Identifier: Apache-2.0

//! Dual-mode (`live` / `cache`) Quint MBT replay of `config_layered_omission_contract.qnt` against
//! `Config::resolve_with_env` (#3).
//!
//! Every step resolves one document, with a variable for each entry or without any.

use std::collections::BTreeSet;

use fraktor_config_kernel::{resolve::ResolveOptions, value::ConfigValue, Config, ConfigError};
use fraktor_config_port::{EnvError, EnvProvider};

use crate::mbt_support_test::{cached_traces, extract_states, field_str, run_mbt, Walks};

const SPEC: &str = "specs/interface/config_layered_omission_contract.qnt";
const SAMPLES: usize = 60;

const fn walks(step: &'static str) -> Walks {
  Walks { main: "config_layered_omission_contract", init: "init", step, samples: SAMPLES }
}

/// An environment with the same variables for every document, or with none.
struct Variables {
  has_any: bool,
}

const NAMES: [&str; 4] = ["a.x", "b.x", "g.c", "g.d"];

impl EnvProvider for Variables {
  fn get(&self, name: &str) -> Result<Option<String>, EnvError> {
    Ok((self.has_any && NAMES.contains(&name)).then(|| "variable".to_owned()))
  }

  fn names_with_prefix(&self, prefix: &str) -> Result<Vec<String>, EnvError> {
    let names = NAMES.iter().filter(|name| self.has_any && name.starts_with(prefix));
    Ok(names.map(|name| (*name).to_owned()).collect())
  }
}

/// One resolved document, with what the spec and the resolver say about it.
#[derive(Debug, PartialEq, Eq)]
struct Replay {
  document: String,
  expected: String,
  actual: String,
}

fn member<'a>(value: &'a ConfigValue, key: &str) -> &'a ConfigValue {
  let ConfigValue::Object(object) = value else {
    panic!("expected an object with `{key}`, got {value:?}");
  };
  object.get(key).unwrap_or_else(|| panic!("no `{key}` in {value:?}"))
}

/// A text of the spec, and the path that its reader is written at.
fn document_text(text: &ConfigValue) -> (&'static str, &'static str) {
  match (field_str(text, "tag"), field_str(member(text, "value"), "tag")) {
    | ("Lost", "Apart") => ("g = ${?unset}, g.c = ${?g.d}, g.d = ${?unset}", "g.c"),
    | ("Lost", "InOneObject") => ("g = ${?unset}, g = {c = ${?g.d}, d = ${?unset}}", "g.c"),
    | ("Lost", "DefinedBelow") => ("g = {d = ${?unset}}, g = ${?unset}, g = {c = ${?g.d}}, g = {d = ${?unset}}", "g.c"),
    | ("Lost", "ReadBefore") => ("a = ${?g.d}, g = ${?unset}, g.c = ${?g.d}, g.d = ${?unset}", "g.c"),
    | ("Lost", "ReadByReference") => ("g = ${?unset}, g.q.x = ${?g.d}, g.d = ${?unset}, g = ${?g.q}", "g.q.x"),
    | ("Cycled", "NoObject") => ("g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", "h"),
    | ("Cycled", "EmptyBelow") => ("g = {}, g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", "h"),
    | ("Cycled", "EmptyAbove") => ("g = ${?unset}, g = {c = ${?g.c}}, g = {}, h = ${?g.c}", "h"),
    | ("Cycled", "EntryBelow") => ("g = {x = 1}, g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c}", "h"),
    | ("Cycled", "EntryAbove") => ("g = ${?unset}, g = {c = ${?g.c}}, g = {x = 1}, h = ${?g.c}", "h"),
    | ("Cycled", "ReadBeside") => ("g = ${?unset}, g.d = ${?g.c}, g.c = ${?g.c}, h = ${?g.c}", "h"),
    | ("Replaced", "Unset") => ("g = ${?unset}, g.c = ${?g.c}", "g.c"),
    | ("Replaced", "Referenced") => ("g = ${?n}, n = 1, g.c = ${?g.c}", "g.c"),
    | ("Replaced", "UnderReference") => ("g = 1, g = ${?unset}, g.c = ${?g.c}", "g.c"),
    | ("Replaced", "ReferencedObject") => ("g = ${?n}, n = {x = 1}, g.c = ${?g.c}", "g.c"),
    | ("Required", "AtTheTarget") => ("a = ${?b} z, b = ${a}", "b"),
    | ("Required", "AtTheReference") => ("b = ${?a} z, a = ${b}", "a"),
    | ("Required", "Outside") => ("c = ${?b} z, b = ${c}, a = ${?c}", "b"),
    | ("LooksBack", "Alone") => ("g.c = ${?m}, m = ${g.c}", "g.c"),
    | ("LooksBack", "AboveNothing") => ("g.c = ${?unset}, g.c = ${?m}, m = ${g.c}", "g.c"),
    | ("LooksBack", "AboveOneReference") => ("g.c = ${?g.c}, g.c = ${?m}, m = ${g.c}", "g.c"),
    | ("LooksBack", "AboveTwoReferences") => ("g.c = ${?g.c}, g.c = ${?g.c}, g.c = ${?m}, m = ${g.c}", "g.c"),
    | ("LooksBack", "BelowNothing") => ("g.c = ${?m}, g.c = ${?unset}, m = ${g.c}", "g.c"),
    | ("LooksBack", "BelowAReference") => ("g.c = ${?m}, g.c = ${?unset}, g.c = ${?g.c}, m = ${g.c}", "g.c"),
    | ("LooksBack", "ThroughTheObject") => ("g.c = ${g.c}, g.c = ${?g.d}, g.d = ${?g}", "g.c"),
    | ("LeadsBack", "NoValue") => ("a.x = ${?b.x}, b = ${?a}", "a.x"),
    | ("LeadsBack", "LowerValue") => ("a.x = ${?b.x}, b.x = 1, b = ${?a}", "a.x"),
    | ("LeadsBack", "Concatenated") => ("a.x = ${?b.x}, b.x = 1, b = ${?a} {y = 1}", "a.x"),
    | other => panic!("unknown text {other:?}"),
  }
}

/// What the field at `path` has, in the words of the spec.
fn reading(document: &str, has_variables: bool, path: &str) -> String {
  let env = Variables { has_any: has_variables };
  let config = Config::parse_str(document).and_then(|config| config.resolve_with_env(ResolveOptions::default(), &env));
  match config.and_then(|config| config.get_value(path)).map(|value| value.render_json()).as_deref() {
    | Ok(r#""variable""#) => "Variable".to_owned(),
    | Ok(_) => "Written".to_owned(),
    | Err(ConfigError::Missing { .. }) => "Missing".to_owned(),
    | Err(ConfigError::UnresolvedSubstitution { .. } | ConfigError::Cycle { .. }) => "Fails".to_owned(),
    | Err(error) => error.to_string(),
  }
}

fn replay_document(state: &ConfigValue) -> Replay {
  let document = member(state, "document");
  let (text, path) = document_text(member(document, "text"));
  let has_variables = matches!(member(document, "env"), ConfigValue::Bool(true, _));
  Replay {
    document: format!("{text} ({})", if has_variables { "with variables" } else { "without variables" }),
    expected: field_str(member(state, "reading"), "tag").to_owned(),
    actual: reading(text, has_variables, path),
  }
}

/// The documents of the walks, or the first one on which the resolver differs from the spec.
fn replay_traces(traces: &[ConfigValue]) -> Result<BTreeSet<String>, Replay> {
  let steps = traces.iter().flat_map(extract_states);
  let resolved = steps.filter(|step| field_str(member(step, "lastAction"), "tag") != "Begin");
  let replays = resolved.map(|step| replay_document(member(step, "state")));
  replays.map(|replay| if replay.actual == replay.expected { Ok(replay.document) } else { Err(replay) }).collect()
}

/// The walks reach every document: 28 texts, with variables and without.
fn matches_every_document(traces: &[ConfigValue]) {
  let seen = replay_traces(traces).expect("the resolver must follow the spec");
  assert_eq!(seen.len(), 56, "{seen:#?}");
}

fn rejects(traces: &[ConfigValue], document: &str, expected: &str, actual: &str) {
  let different = replay_traces(traces).expect_err("the walks of a broken model must diverge");
  let (document, expected, actual) = (document.to_owned(), expected.to_owned(), actual.to_owned());
  assert_eq!(different, Replay { document, expected, actual });
}

fn rejects_a_hidden_lost_entry(traces: &[ConfigValue]) {
  rejects(traces, "g = ${?unset}, g.c = ${?g.d}, g.d = ${?unset} (with variables)", "Missing", "Variable");
}

fn rejects_a_settled_cycle(traces: &[ConfigValue]) {
  rejects(traces, "g = ${?unset}, g = {c = ${?g.c}}, h = ${?g.c} (with variables)", "Missing", "Variable");
}

fn rejects_a_forgotten_replaced_value(traces: &[ConfigValue]) {
  rejects(traces, "g = ${?n}, n = 1, g.c = ${?g.c} (with variables)", "Missing", "Variable");
}

fn rejects_a_forgiven_required_cycle(traces: &[ConfigValue]) {
  rejects(traces, "a = ${?b} z, b = ${a} (with variables)", "Written", "Fails");
}

fn rejects_a_closed_end_of_a_stack(traces: &[ConfigValue]) {
  let document = "g.c = ${?m}, g.c = ${?unset}, g.c = ${?g.c}, m = ${g.c} (with variables)";
  rejects(traces, document, "Fails", "Variable");
}

fn rejects_a_value_below_the_own_entry(traces: &[ConfigValue]) {
  rejects(traces, "a.x = ${?b.x}, b.x = 1, b = ${?a} (with variables)", "Written", "Missing");
}

fn rejects_a_forgotten_read_object(traces: &[ConfigValue]) {
  let document = "g = ${?unset}, g.q.x = ${?g.d}, g.d = ${?unset}, g = ${?g.q} (with variables)";
  rejects(traces, document, "Variable", "Missing");
}

#[test]
fn layered_omissions_match_the_cached_walks() {
  matches_every_document(&cached_traces(SPEC, walks("step")));
}

#[test]
fn layered_omissions_reject_the_cached_mutants() {
  rejects_a_hidden_lost_entry(&cached_traces(SPEC, walks("mutantStepHidesALostEntry")));
  rejects_a_settled_cycle(&cached_traces(SPEC, walks("mutantStepSettlesACycle")));
  rejects_a_forgotten_replaced_value(&cached_traces(SPEC, walks("mutantStepForgetsAReplacedValue")));
  rejects_a_forgiven_required_cycle(&cached_traces(SPEC, walks("mutantStepForgivesARequiredCycle")));
  rejects_a_closed_end_of_a_stack(&cached_traces(SPEC, walks("mutantStepClosesTheEndOfAStack")));
  rejects_a_value_below_the_own_entry(&cached_traces(SPEC, walks("mutantStepReadsBelowItsOwnEntry")));
  rejects_a_forgotten_read_object(&cached_traces(SPEC, walks("mutantStepForgetsAReadObject")));
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_match_quint_spec() {
  let test = "layered_omission_mbt_test::layered_omissions_match_quint_spec";
  run_mbt(SPEC, walks("step"), test, matches_every_document);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_hidden_lost_entry() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_hidden_lost_entry";
  run_mbt(SPEC, walks("mutantStepHidesALostEntry"), test, rejects_a_hidden_lost_entry);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_settled_cycle() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_settled_cycle";
  run_mbt(SPEC, walks("mutantStepSettlesACycle"), test, rejects_a_settled_cycle);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_forgotten_replaced_value() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_forgotten_replaced_value";
  run_mbt(SPEC, walks("mutantStepForgetsAReplacedValue"), test, rejects_a_forgotten_replaced_value);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_forgiven_required_cycle() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_forgiven_required_cycle";
  run_mbt(SPEC, walks("mutantStepForgivesARequiredCycle"), test, rejects_a_forgiven_required_cycle);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_closed_end_of_a_stack() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_closed_end_of_a_stack";
  run_mbt(SPEC, walks("mutantStepClosesTheEndOfAStack"), test, rejects_a_closed_end_of_a_stack);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_value_below_the_own_entry() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_value_below_the_own_entry";
  run_mbt(SPEC, walks("mutantStepReadsBelowItsOwnEntry"), test, rejects_a_value_below_the_own_entry);
}

#[test]
#[ignore = "runs quint for model-based testing; executed by the quint CI job"]
fn layered_omissions_reject_a_forgotten_read_object() {
  let test = "layered_omission_mbt_test::layered_omissions_reject_a_forgotten_read_object";
  run_mbt(SPEC, walks("mutantStepForgetsAReadObject"), test, rejects_a_forgotten_read_object);
}
