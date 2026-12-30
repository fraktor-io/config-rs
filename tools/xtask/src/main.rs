// SPDX-License-Identifier: Apache-2.0

use std::process::ExitCode;

fn main() -> ExitCode {
  let args: Vec<String> = std::env::args().skip(1).collect();
  match xtask::command::run(&args) {
    | Ok(()) => ExitCode::SUCCESS,
    | Err(error) => {
      eprintln!("error: {error}");
      if std::env::var_os("GITHUB_ACTIONS").is_some() {
        let summary = error.to_string();
        eprintln!("::error::{}", summary.replace('%', "%25").replace('\n', "%0A"));
      }
      ExitCode::FAILURE
    },
  }
}
