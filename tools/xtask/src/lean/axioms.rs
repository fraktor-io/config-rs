// SPDX-License-Identifier: Apache-2.0

//! The output of `#print axioms`.

const STANDARD_AXIOMS: [&str; 3] = ["propext", "Classical.choice", "Quot.sound"];
const DEPENDS: &str = "' depends on axioms: [";
const CLEAN: &str = "' does not depend on any axioms";

/// The number of theorems that an `Axioms.lean` file, without its comments, asks about.
pub fn requested(code: &str) -> usize {
  code.lines().filter(|line| line.trim_start().starts_with("#print axioms ")).count()
}

/// What is wrong with the `output` of a file that asks about `requested` theorems.
pub fn violations(output: &str, requested: usize) -> Vec<String> {
  // Lean wraps a long list over several lines.
  let text = output.split_whitespace().collect::<Vec<_>>().join(" ");
  let mut found = Vec::new();
  let mut reported = text.matches(CLEAN).count();
  for (at, _) in text.match_indices(DEPENDS) {
    reported += 1;
    let theorem = text[..at].rsplit(' ').next().unwrap_or_default().trim_start_matches('\'');
    let list = &text[at + DEPENDS.len()..];
    let Some(end) = list.find(']') else {
      found.push(format!("{theorem}: the list of axioms does not end"));
      continue;
    };
    for axiom in list[..end].split(',').map(str::trim) {
      if !STANDARD_AXIOMS.contains(&axiom) {
        found.push(format!("{theorem}: depends on the axiom `{axiom}`"));
      }
    }
  }
  if reported != requested || requested == 0 {
    found.push(format!("{requested} theorem(s) requested, but Lean reported {reported}"));
  }
  found
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn standard_axioms_pass_even_when_the_list_wraps() {
    let output = "'m.a' does not depend on any axioms\n'm.b'' depends on axioms: [propext,\n Classical.choice,\n Quot.sound]\n'm.c' depends on axioms: [propext]\n";
    assert_eq!(violations(output, 3), Vec::<String>::new());
  }

  #[test]
  fn other_axioms_are_named_with_their_theorem() {
    let output = "'m.a' depends on axioms: [propext, sorryAx]\n'm.b' depends on axioms: [Lean.ofReduceBool]\n";
    assert_eq!(
      violations(output, 2),
      ["m.a: depends on the axiom `sorryAx`", "m.b: depends on the axiom `Lean.ofReduceBool`"]
    );
  }

  #[test]
  fn a_missing_report_is_a_violation() {
    assert_eq!(violations("'m.a' does not depend on any axioms\n", 2).len(), 1);
    assert_eq!(violations("", 0).len(), 1);
    assert_eq!(requested("import A\n#print axioms a\n  #print axioms b\n#eval 1\n"), 2);
  }
}
