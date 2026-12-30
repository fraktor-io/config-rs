// SPDX-License-Identifier: Apache-2.0

//! `quint-shards` on the registrations of this repository, and the scripts of `quint-verify.yml` that rely on it.

use std::{
  fs,
  path::{Path, PathBuf},
  process::{Command, Output},
};

use quint_shards_domain::{gate_accepts, ShardCount};
use serde_json::Value;

fn root() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn xtask(args: &[&str]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_xtask")).arg("quint-shards").args(args).output().unwrap()
}

/// The `run: |` script of the step `name` in `quint-verify.yml`.
fn step_script(name: &str) -> String {
  let workflow = fs::read_to_string(root().join(".github/workflows/quint-verify.yml")).unwrap();
  let step = workflow.split_once(&format!("- name: {name}\n")).unwrap().1;
  let script = step.split_once("run: |\n").unwrap().1;
  let indent = " ".repeat(10);
  let lines: Vec<&str> =
    script.lines().take_while(|line| line.is_empty() || line.starts_with(&indent)).map(str::trim_end).collect();
  assert!(!lines.is_empty() && !lines.join("\n").contains("${{"), "{name}");
  lines.join("\n")
}

/// Runs a script as the workflow does: bash with `errexit` and `pipefail`.
fn bash(script: &str, env: &[(&str, &str)]) -> bool {
  let mut command = Command::new("bash");
  let _ = command.args(["--noprofile", "--norc", "-eo", "pipefail", "-c", script]).envs(env.iter().copied());
  command.output().unwrap().status.success()
}

#[test]
fn every_allowed_split_covers_this_repository() {
  let output = xtask(&["verify-partition"]);
  assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

  let registered = fs::read_dir(root().join("mbt-replays")).unwrap().count() as u64;
  for count in ShardCount::ALL {
    let output = xtask(&["plan", "--shards", &count.number().to_string()]);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let allocation = plan["allocation"].as_array().unwrap();
    let sum = |key: &str| allocation.iter().map(|shard| shard[key].as_u64().unwrap()).sum::<u64>();
    assert_eq!(plan["matrix"], serde_json::json!((1..=count.number()).collect::<Vec<_>>()));
    assert_eq!(sum("replays"), registered);
    assert_eq!(sum("load"), plan["total_weight"].as_u64().unwrap());
    assert_eq!(output.stdout, xtask(&["plan", "--shards", &count.number().to_string()]).stdout);
  }
}

#[test]
fn an_invalid_shard_count_fails_every_command() {
  for bad in ["0", "3", "5", "32", "abc", ""] {
    assert!(!xtask(&["plan", "--shards", bad]).status.success(), "{bad:?}");
    assert!(!xtask(&["run", "--shard", &format!("1/{bad}")]).status.success(), "{bad:?}");
  }
  assert!(!xtask(&["run", "--shard", "3/2"]).status.success());
  assert!(!xtask(&["plan", "--workers", "0"]).status.success());
}

#[test]
fn the_plan_step_emits_the_matrix_of_an_allowed_count_and_fails_on_any_other() {
  let script = step_script("Plan the Quint shards");
  let output = std::env::temp_dir().join(format!("xtask-quint-plan-{}", std::process::id()));
  let plan = |variable: &str| {
    fs::write(&output, "").unwrap();
    let env = [("QUINT_VERIFY_SHARDS", variable), ("GITHUB_OUTPUT", output.to_str().unwrap())];
    bash(&script, &env).then(|| fs::read_to_string(&output).unwrap())
  };
  assert_eq!(plan("").unwrap(), "shard-count=1\nshards-json=[1]\n");
  for n in 0..=33 {
    let numbers: Vec<String> = (1..=n).map(|number| number.to_string()).collect();
    let expected = ShardCount::of(n).map(|_| format!("shard-count={n}\nshards-json=[{}]\n", numbers.join(",")));
    assert_eq!(plan(&n.to_string()), expected, "{n}");
  }
  for bad in ["abc", "-1", " 1", "1 ", "01", "1|2", "*", "$(echo 1)"] {
    assert_eq!(plan(bad), None, "{bad:?}");
  }
  fs::remove_file(output).unwrap();
}

#[test]
fn the_gate_passes_only_when_every_shard_of_the_planned_matrix_succeeded() {
  let script = step_script("Require every Quint shard");
  let results = ["success", "failure", "cancelled", "skipped", ""];
  let counts = [("0", "[]"), ("1", "[1]"), ("2", "[1,2]"), ("3", "[1,2,3]"), ("4", "[1,2,3,4]"), ("", "")];
  let mut passed = 0;
  for plan in results {
    for quint in results {
      for (count, _) in counts {
        for (_, matrix) in counts {
          let env = [("PLAN_RESULT", plan), ("QUINT_RESULT", quint), ("SHARD_COUNT", count), ("SHARDS_JSON", matrix)];
          let succeeded = plan == "success" && quint == "success";
          let expected = gate_accepts(count.parse().unwrap_or(0), counts.contains(&(count, matrix)), succeeded);
          assert_eq!(bash(&script, &env), expected, "{env:?}");
          passed += u32::from(expected);
        }
      }
    }
  }
  assert_eq!(passed, 3);
}

#[test]
fn the_gate_always_runs_and_waits_for_the_plan_and_the_shards() {
  let workflow = fs::read_to_string(root().join(".github/workflows/quint-verify.yml")).unwrap();
  let gate = workflow.split_once("\n  gate:\n").unwrap().1;
  assert!(gate.contains("\n    needs: [plan, quint]\n    if: ${{ always() }}\n"));
}
