// SPDX-License-Identifier: Apache-2.0

//! Running other programs.

use std::process::{Command, Output, Stdio};

use crate::{
  error::{Error, Result},
  fail,
};

fn describe(command: &Command) -> String {
  let program = command.get_program().to_string_lossy();
  let first_args: Vec<_> = command.get_args().take(3).map(|arg| arg.to_string_lossy()).collect();
  format!("{program} {}", first_args.join(" "))
}

fn output(command: &mut Command) -> Result<Output> {
  command.output().map_err(|error| Error::new(format!("could not run `{}`: {error}", describe(command))))
}

/// Runs `command` with the output of this process, and requires it to succeed.
pub fn run(command: &mut Command) -> Result<()> {
  let status =
    command.status().map_err(|error| Error::new(format!("could not run `{}`: {error}", describe(command))))?;
  if !status.success() {
    fail!("`{}` failed ({status})", describe(command));
  }
  Ok(())
}

/// Runs `command`, requires it to succeed, and returns its standard output.
pub fn capture(command: &mut Command) -> Result<Vec<u8>> {
  let output = output(command.stdin(Stdio::null()))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr);
    fail!("`{}` failed ({}): {}", describe(command), output.status, stderr.trim());
  }
  Ok(output.stdout)
}

pub fn capture_text(command: &mut Command) -> Result<String> {
  String::from_utf8(capture(command)?)
    .map_err(|error| Error::new(format!("`{}` did not print UTF-8: {error}", describe(command))))
}

/// Whether `command` succeeds. Its output is discarded.
pub fn succeeds(command: &mut Command) -> Result<bool> {
  Ok(output(command.stdin(Stdio::null()))?.status.success())
}

/// Runs `command`, echoes what it wrote to either stream, and returns that text with its success.
pub fn capture_combined(command: &mut Command) -> Result<(bool, String)> {
  let output = output(command.stdin(Stdio::null()))?;
  let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
  text.push_str(&String::from_utf8_lossy(&output.stderr));
  print!("{text}");
  Ok((output.status.success(), text))
}
