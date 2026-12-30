// SPDX-License-Identifier: Apache-2.0

//! HTTPS requests through `curl`, so that the tool needs no TLS stack of its own.

use std::{path::Path, process::Command};

use crate::{
  error::{Error, Result},
  fail, process,
};

const USER_AGENT: &str = "xtask-release/1";

/// An answer of a server, whatever its status is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
  pub status: u16,
  /// The target of a redirect. Redirects are never followed on their own.
  pub redirect: Option<String>,
  /// Empty when the body went to a file.
  pub body: Vec<u8>,
}

/// Sends a GET request with `headers`, and writes the body to `output` when it is given.
pub fn get(url: &str, headers: &[&str], output: Option<&Path>) -> Result<Response> {
  let mut command = Command::new("curl");
  command.args(["--silent", "--show-error", "--proto", "=https", "--tlsv1.2", "--user-agent", USER_AGENT]);
  command.args(["--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60"]);
  command.args(["--retry", "3", "--write-out", "\n%{http_code} %{redirect_url}"]);
  for header in headers {
    command.args(["--header", header]);
  }
  if let Some(path) = output {
    command.arg("--output").arg(path);
  }
  parse(process::capture(command.args(["--", url]))?)
    .ok_or_else(|| Error::new(format!("{url}: unreadable curl output")))
}

/// Splits the line that `--write-out` adds from the body.
fn parse(mut stdout: Vec<u8>) -> Option<Response> {
  let line_start = stdout.iter().rposition(|&b| b == b'\n')?;
  let line = String::from_utf8(stdout.split_off(line_start)).ok()?;
  let (status, redirect) = line.trim_start().split_once(' ')?;
  let redirect = (!redirect.is_empty()).then(|| redirect.to_owned());
  Some(Response { status: status.parse().ok()?, redirect, body: stdout })
}

/// Downloads `url` to `output`. Only the first host receives `headers`.
///
/// GHCR redirects a blob request to signed storage, and that storage rejects a request that also carries
/// `Authorization`.
pub fn download(url: &str, headers: &[&str], output: &Path) -> Result<()> {
  let mut response = get(url, headers, Some(output))?;
  for _ in 0..5 {
    let Some(target) = response.redirect.take() else { break };
    response = get(&target, &[], Some(output))?;
  }
  if response.status != 200 {
    fail!("{url}: HTTP status {}", response.status);
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn separates_the_body_from_the_status_line() {
    let response = parse(b"{\n}\n\n200 ".to_vec()).unwrap();
    assert_eq!(response, Response { status: 200, redirect: None, body: b"{\n}\n".to_vec() });
    let response = parse(b"\n307 https://storage.test/x?sig=1".to_vec()).unwrap();
    assert_eq!(response.redirect.as_deref(), Some("https://storage.test/x?sig=1"));
    assert_eq!(parse(b"garbage".to_vec()), None);
  }
}
