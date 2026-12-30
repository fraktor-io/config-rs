// SPDX-License-Identifier: Apache-2.0

//! The one error type of the tool: a message for the person who ran it.

use std::{fmt, path::Path};

/// Why a command failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

/// The result of every fallible function of the tool.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
  pub fn new(message: impl Into<String>) -> Self {
    Self(message.into())
  }

  /// Joins the `violations` of a check into one error, or succeeds when there are none.
  pub fn from_violations(check: &str, violations: &[String]) -> Result<()> {
    if violations.is_empty() {
      return Ok(());
    }
    Err(Self(format!("{check} found {} violation(s):\n  - {}", violations.len(), violations.join("\n  - "))))
  }

  /// Puts `context` in front of the message.
  #[must_use]
  pub fn within(self, context: impl fmt::Display) -> Self {
    Self(format!("{context}: {}", self.0))
  }

  pub fn at_path(path: &Path, cause: impl fmt::Display) -> Self {
    Self(format!("{}: {cause}", path.display()))
  }
}

impl fmt::Display for Error {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&self.0)
  }
}

impl std::error::Error for Error {}

/// Returns early with a formatted [`Error`].
#[macro_export]
macro_rules! fail {
  ($($arg:tt)*) => {
    return Err($crate::error::Error::new(format!($($arg)*)))
  };
}
