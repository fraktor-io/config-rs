// SPDX-License-Identifier: Apache-2.0

//! HTTPS requests through `curl`, so that the tool needs no TLS stack of its own.

use std::{
  fs::{self, File},
  path::Path,
  process::Command,
  time::{SystemTime, UNIX_EPOCH},
};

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

/// Sends a GET request with `headers` and returns the body in memory.
pub fn get(url: &str, headers: &[&str]) -> Result<Response> {
  // curl can take back the body of a failed attempt only from a file, not from its standard output.
  let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
  let path = std::env::temp_dir().join(format!("xtask-http-{}-{nanos}", std::process::id()));
  // Never write through a file or a link that somebody else put there.
  drop(File::create_new(&path).map_err(|error| Error::at_path(&path, error))?);
  let result = request(url, headers, &path).and_then(|response| {
    let body = fs::read(&path).map_err(|error| Error::at_path(&path, error))?;
    Ok(Response { body, ..response })
  });
  let _ = fs::remove_file(&path);
  result
}

fn request(url: &str, headers: &[&str], output: &Path) -> Result<Response> {
  let mut command = Command::new("curl");
  let _ = command.args(["--silent", "--show-error", "--proto", "=https", "--tlsv1.2", "--user-agent", USER_AGENT]);
  let _ = command.args(["--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60"]);
  let _ = command.args(["--retry", "3", "--write-out", "%{http_code} %{redirect_url}"]);
  for header in headers {
    let _ = command.args(["--header", header]);
  }
  let _ = command.arg("--output").arg(output).args(["--", url]);
  parse(&process::capture_text(&mut command)?).ok_or_else(|| Error::new(format!("{url}: unreadable curl output")))
}

/// Reads what `--write-out` prints.
fn parse(line: &str) -> Option<Response> {
  let (status, redirect) = line.split_once(' ')?;
  let redirect = (!redirect.is_empty()).then(|| redirect.to_owned());
  Some(Response { status: status.parse().ok()?, redirect, body: Vec::new() })
}

/// Downloads `url` to `output`. Only the first host receives `headers`.
///
/// GHCR redirects a blob request to signed storage, and that storage rejects a request that also carries
/// `Authorization`.
pub fn download(url: &str, headers: &[&str], output: &Path) -> Result<()> {
  let mut response = request(url, headers, output)?;
  for _ in 0..5 {
    let Some(target) = response.redirect.take() else { break };
    response = request(&target, &[], output)?;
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
  fn reads_the_status_and_the_redirect() {
    assert_eq!(parse("200 "), Some(Response { status: 200, redirect: None, body: Vec::new() }));
    let response = parse("307 https://storage.test/x?sig=1").unwrap();
    assert_eq!(response.redirect.as_deref(), Some("https://storage.test/x?sig=1"));
    assert_eq!(parse("garbage"), None);
  }
}
