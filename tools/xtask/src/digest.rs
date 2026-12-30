// SPDX-License-Identifier: Apache-2.0

//! SHA-256 digests in lowercase hex.

use std::{fmt, fs::File, io::Read, path::Path, str::FromStr};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// A SHA-256 digest: exactly 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Sha256Hex(String);

impl Sha256Hex {
  pub fn of_bytes(bytes: &[u8]) -> Self {
    Self::from_hasher(Sha256::new_with_prefix(bytes))
  }

  pub fn of_file(path: &Path) -> Result<Self> {
    let mut file = File::open(path).map_err(|error| Error::at_path(path, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
      let read = file.read(&mut buffer).map_err(|error| Error::at_path(path, error))?;
      if read == 0 {
        return Ok(Self::from_hasher(hasher));
      }
      hasher.update(&buffer[..read]);
    }
  }

  fn from_hasher(hasher: Sha256) -> Self {
    Self(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
  }

  pub fn as_str(&self) -> &str {
    &self.0
  }

  /// Requires the file at `path` to have this digest.
  pub fn verify_file(&self, path: &Path) -> Result<()> {
    let actual = Self::of_file(path)?;
    if actual == *self {
      return Ok(());
    }
    Err(Error::at_path(path, format!("SHA-256 mismatch: expected {self}, got {actual}")))
  }
}

impl FromStr for Sha256Hex {
  type Err = Error;

  fn from_str(text: &str) -> Result<Self> {
    if text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
      return Ok(Self(text.to_owned()));
    }
    Err(Error::new(format!("`{text}` is not a SHA-256 digest in lowercase hex")))
  }
}

impl TryFrom<String> for Sha256Hex {
  type Error = Error;

  fn try_from(text: String) -> Result<Self> {
    text.parse()
  }
}

impl From<Sha256Hex> for String {
  fn from(digest: Sha256Hex) -> Self {
    digest.0
  }
}

impl fmt::Display for Sha256Hex {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&self.0)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hashes_the_published_test_vector() {
    let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(Sha256Hex::of_bytes(b"abc").as_str(), expected);
    assert_eq!(expected.parse::<Sha256Hex>().unwrap(), Sha256Hex::of_bytes(b"abc"));
  }

  #[test]
  fn rejects_uppercase_and_truncated_digests() {
    assert!("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD".parse::<Sha256Hex>().is_err());
    assert!("ba78".parse::<Sha256Hex>().is_err());
  }
}
