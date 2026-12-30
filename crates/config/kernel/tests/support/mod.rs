// SPDX-License-Identifier: Apache-2.0

//! What the tests of the layered resolution share.

use fraktor_config_port::{EnvError, EnvProvider};

/// An environment with a variable for each of these paths. Its value is the path in capitals and without dots, as `GC`
/// for `g.c`.
pub(crate) struct NamedAfterPaths(pub(crate) &'static [&'static str]);

impl EnvProvider for NamedAfterPaths {
  fn get(&self, name: &str) -> Result<Option<String>, EnvError> {
    Ok(self.0.contains(&name).then(|| name.replace('.', "").to_uppercase()))
  }

  fn names_with_prefix(&self, prefix: &str) -> Result<Vec<String>, EnvError> {
    Ok(self.0.iter().filter(|name| name.starts_with(prefix)).map(|name| (*name).to_owned()).collect())
  }
}

/// Resolves the document of every row, and names all rows with another outcome than the expected one.
pub(crate) fn assert_outcomes<'a>(resolve: fn(&str) -> String, rows: impl IntoIterator<Item = &'a (&'a str, &'a str)>) {
  let different: Vec<_> = rows
    .into_iter()
    .map(|(hocon, expected)| (hocon, expected, resolve(hocon)))
    .filter(|(_, expected, actual)| actual != *expected)
    .map(|(hocon, expected, actual)| format!("{hocon}\n  expected {expected}\n  actual   {actual}"))
    .collect();
  assert!(different.is_empty(), "{}", different.join("\n"));
}
