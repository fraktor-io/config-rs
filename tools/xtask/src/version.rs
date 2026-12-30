// SPDX-License-Identifier: Apache-2.0

//! Release versions and their tags.

use std::{fmt, str::FromStr};

use crate::error::{Error, Result};

/// A release version `X.Y.Z`, without a pre-release or build suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
  pub major: u64,
  pub minor: u64,
  pub patch: u64,
}

impl Version {
  /// The version that a tag `vX.Y.Z` names, or `None` for every other tag.
  pub fn from_tag(tag: &str) -> Option<Self> {
    tag.strip_prefix('v')?.parse().ok()
  }

  pub fn tag(self) -> String {
    format!("v{self}")
  }
}

impl FromStr for Version {
  type Err = Error;

  fn from_str(text: &str) -> Result<Self> {
    let invalid = || Error::new(format!("`{text}` is not a release version (X.Y.Z)"));
    let part = |part: &str| {
      let canonical = part == "0" || (!part.starts_with('0') && part.bytes().all(|b| b.is_ascii_digit()));
      if canonical {
        part.parse::<u64>().ok()
      } else {
        None
      }
    };
    let mut parts = text.split('.');
    let mut next = || parts.next().and_then(part).ok_or_else(invalid);
    let version = Self { major: next()?, minor: next()?, patch: next()? };
    if parts.next().is_some() {
      Err(invalid())
    } else {
      Ok(version)
    }
  }
}

impl fmt::Display for Version {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
  }
}

/// The highest stable `vX.Y.Z` tag of `tags`.
pub fn latest_stable<'a>(tags: impl IntoIterator<Item = &'a str>) -> Option<Version> {
  tags.into_iter().filter_map(|tag| Version::from_tag(tag.trim())).max()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn accepts_only_strict_release_versions() {
    assert_eq!("1.20.3".parse::<Version>().unwrap(), Version { major: 1, minor: 20, patch: 3 });
    for bad in
      ["", "1", "1.2", "1.2.3.4", "01.2.3", "1.2.3-rc.1", "1.2.3+b", "v1.2.3", "1.2.x", " 1.2.3", "+1.2.3", "1..3"]
    {
      assert!(bad.parse::<Version>().is_err(), "{bad}");
    }
  }

  #[test]
  fn latest_tag_compares_numbers_and_ignores_prereleases() {
    let tags = ["v0.9.0", "v0.10.0", "v0.11.0-rc.1", "v0.2.0", "nightly", "0.12.0", "v0.1"];
    assert_eq!(latest_stable(tags).unwrap().tag(), "v0.10.0");
    assert_eq!(latest_stable(["v1.0.0-beta"]), None);
  }
}
