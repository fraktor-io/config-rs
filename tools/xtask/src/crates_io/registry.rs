// SPDX-License-Identifier: Apache-2.0

//! What crates.io says about a crate version, in its sparse index and in its API.

use std::time::Duration;

use serde::Deserialize;

use crate::{
  digest::Sha256Hex,
  error::{Error, Result},
  fail, http,
};

const INDEX: &str = "https://index.crates.io";
const API: &str = "https://crates.io/api/v1/crates";
/// Attempts for one request that fails in a way that may pass.
const ATTEMPTS: u32 = 5;
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// The path of a crate in the sparse index.
pub fn index_path(name: &str) -> String {
  let name = name.to_ascii_lowercase();
  match name.len() {
    | 0..=2 => format!("{}/{name}", name.len()),
    | 3 => format!("3/{}/{name}", &name[..1]),
    | _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
  }
}

/// A crate version whose checksum is known.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
  pub name: &'a str,
  pub version: &'a str,
  pub sha256: &'a Sha256Hex,
}

/// How far crates.io is with a crate version. Every checksum that it serves is the expected one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
  /// Neither the index nor the API knows the version.
  Absent,
  /// Only one of them knows it so far.
  Propagating,
  Published,
}

/// Status code and body of a GET request, or an error when no answer came back.
pub type Get<'a> = &'a dyn Fn(&str) -> Result<(u16, Vec<u8>)>;

/// Read access to crates.io.
pub struct Registry<'a> {
  pub get: Get<'a>,
  pub sleep: &'a dyn Fn(Duration),
  /// A clock that never goes back.
  pub elapsed: &'a dyn Fn() -> Duration,
}

/// The `get` of a [`Registry`] that asks the real crates.io.
pub fn https_get(url: &str) -> Result<(u16, Vec<u8>)> {
  http::get(url, &["Cache-Control: no-cache"]).map(|response| (response.status, response.body))
}

fn pause(attempt: u32) -> Duration {
  Duration::from_secs(5 << attempt.min(4)).min(LONGEST_PAUSE)
}

impl Registry<'_> {
  /// The body of `url`, or `None` when it does not exist.
  fn fetch(&self, url: &str) -> Result<Option<Vec<u8>>> {
    let mut attempt = 0;
    loop {
      let failure = match (self.get)(url) {
        | Ok((200, body)) => return Ok(Some(body)),
        | Ok((404 | 410 | 451, _)) => return Ok(None),
        | Ok((status, _)) if status == 429 || status >= 500 => Error::new(format!("{url}: HTTP status {status}")),
        | Ok((status, _)) => fail!("{url}: HTTP status {status}"),
        | Err(error) => error,
      };
      attempt += 1;
      if attempt == ATTEMPTS {
        return Err(failure);
      }
      (self.sleep)(pause(attempt));
    }
  }

  fn index_checksum(&self, name: &str, version: &str) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Entry {
      vers: String,
      cksum: String,
    }
    let url = format!("{INDEX}/{}", index_path(name));
    let Some(body) = self.fetch(&url)? else { return Ok(None) };
    for line in String::from_utf8_lossy(&body).lines().filter(|line| !line.trim().is_empty()) {
      let entry: Entry = serde_json::from_str(line).map_err(|error| Error::new(format!("{url}: {error}")))?;
      if entry.vers == version {
        return Ok(Some(entry.cksum));
      }
    }
    Ok(None)
  }

  fn api_checksum(&self, name: &str, version: &str) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Body {
      version: Record,
    }
    #[derive(Deserialize)]
    struct Record {
      num: String,
      checksum: String,
    }
    let url = format!("{API}/{name}/{version}");
    let Some(body) = self.fetch(&url)? else { return Ok(None) };
    let Body { version: record } =
      serde_json::from_slice(&body).map_err(|error| Error::new(format!("{url}: {error}")))?;
    if record.num != version {
      fail!("{url}: the answer is about version {}", record.num);
    }
    Ok(Some(record.checksum))
  }

  /// Fails when crates.io serves another package under the same version. No retry can repair that.
  pub fn status(&self, expected: Expected<'_>) -> Result<Status> {
    let Expected { name, version, sha256 } = expected;
    let served =
      [("the sparse index", self.index_checksum(name, version)?), ("the API", self.api_checksum(name, version)?)];
    for (place, checksum) in &served {
      if let Some(checksum) = checksum.as_ref().filter(|checksum| *checksum != sha256.as_str()) {
        fail!("{name} {version}: {place} of crates.io serves SHA-256 {checksum}, expected {sha256}");
      }
    }
    Ok(match served.iter().filter(|(_, checksum)| checksum.is_some()).count() {
      | 0 => Status::Absent,
      | 1 => Status::Propagating,
      | _ => Status::Published,
    })
  }

  /// Waits, for `budget` at most, until the index and the API serve the expected checksum.
  pub fn confirm(&self, expected: Expected<'_>, budget: Duration) -> Result<()> {
    let start = (self.elapsed)();
    let mut attempt = 0;
    loop {
      if self.status(expected)? == Status::Published {
        println!("confirmed {} {} ({})", expected.name, expected.version, expected.sha256);
        return Ok(());
      }
      let next = pause(attempt);
      // The requests and their retries take time too, so the clock decides and not the sum of the pauses.
      let waited = (self.elapsed)().saturating_sub(start);
      if waited + next > budget {
        fail!("{} {} is not visible on crates.io after {waited:?}", expected.name, expected.version);
      }
      (self.sleep)(next);
      attempt += 1;
    }
  }
}

#[cfg(test)]
pub mod tests {
  use std::cell::{Cell, RefCell};

  use super::*;

  pub fn index_line(version: &str, sha256: &Sha256Hex) -> String {
    format!("{{\"name\":\"x\",\"vers\":\"{version}\",\"cksum\":\"{sha256}\",\"deps\":[]}}\n")
  }

  pub fn api_body(version: &str, sha256: &Sha256Hex) -> String {
    format!("{{\"version\":{{\"num\":\"{version}\",\"checksum\":\"{sha256}\"}}}}")
  }

  #[test]
  fn index_paths_follow_the_cargo_layout() {
    assert_eq!(index_path("a"), "1/a");
    assert_eq!(index_path("ab"), "2/ab");
    assert_eq!(index_path("abc"), "3/a/abc");
    assert_eq!(index_path("Fraktor-config"), "fr/ak/fraktor-config");
  }

  #[test]
  fn status_needs_both_the_index_and_the_api() {
    let sha = Sha256Hex::of_bytes(b"crate");
    let expected = Expected { name: "fraktor-config", version: "0.1.0", sha256: &sha };
    let other = Sha256Hex::of_bytes(b"other");
    let status = |index: Option<String>, api: Option<String>| {
      let get = |url: &str| {
        let body = if url.starts_with(INDEX) { &index } else { &api };
        Ok(body.as_ref().map_or((404, Vec::new()), |body| (200, body.clone().into_bytes())))
      };
      Registry { get: &get, sleep: &|_| {}, elapsed: &|| Duration::ZERO }.status(expected)
    };
    let index = Some(index_line("0.0.9", &other) + &index_line("0.1.0", &sha));
    let api = Some(api_body("0.1.0", &sha));
    assert_eq!(status(None, None).unwrap(), Status::Absent);
    assert_eq!(status(Some(index_line("0.0.9", &other)), None).unwrap(), Status::Absent);
    assert_eq!(status(index.clone(), None).unwrap(), Status::Propagating);
    assert_eq!(status(index.clone(), api.clone()).unwrap(), Status::Published);
    assert!(status(Some(index_line("0.1.0", &other)), api).is_err());
    assert!(status(index, Some(api_body("0.1.0", &other))).is_err());
  }

  #[test]
  fn transient_failures_are_retried_and_others_are_not() {
    let answers = RefCell::new(vec![(200, b"ok".to_vec()), (503, Vec::new()), (429, Vec::new())]);
    let sleeps = Cell::new(0);
    let get = |_: &str| Ok(answers.borrow_mut().pop().unwrap());
    let registry = Registry { get: &get, sleep: &|_| sleeps.set(sleeps.get() + 1), elapsed: &|| Duration::ZERO };
    assert_eq!(registry.fetch("u").unwrap(), Some(b"ok".to_vec()));
    assert_eq!(sleeps.get(), 2);

    let calls = Cell::new(0);
    let get = |_: &str| {
      calls.set(calls.get() + 1);
      Ok((403, Vec::new()))
    };
    assert!(Registry { get: &get, sleep: &|_| {}, elapsed: &|| Duration::ZERO }.fetch("u").is_err());
    assert_eq!(calls.get(), 1);
  }

  #[test]
  fn confirm_gives_up_after_its_budget() {
    let sha = Sha256Hex::of_bytes(b"crate");
    let expected = Expected { name: "fraktor-config", version: "0.1.0", sha256: &sha };
    let clock = Cell::new(Duration::ZERO);
    let pass = |time: Duration| clock.set(clock.get() + time);
    let slow_get = |_: &str| {
      pass(Duration::from_secs(20));
      Ok((404, Vec::new()))
    };
    let registry = Registry { get: &slow_get, sleep: &pass, elapsed: &|| clock.get() };
    assert!(registry.confirm(expected, Duration::from_secs(100)).is_err());
    // Three checks of 40 seconds each, with pauses of 5 and 10 seconds between them.
    assert_eq!(clock.get(), Duration::from_secs(135));
  }
}
