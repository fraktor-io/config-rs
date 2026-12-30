// SPDX-License-Identifier: Apache-2.0

//! `--flag value` parsing for the subcommands.

use std::{collections::BTreeMap, path::PathBuf};

use crate::{
  error::{Error, Result},
  fail,
};

/// The arguments that follow a subcommand.
#[derive(Debug)]
pub struct Args {
  flags: BTreeMap<String, String>,
  positional: Option<String>,
}

impl Args {
  /// Accepts only the `allowed` flags, each at most once, and no positional argument.
  pub fn flags(raw: &[String], allowed: &[&str]) -> Result<Self> {
    let args = Self::parse(raw, allowed)?;
    match args.positional {
      | Some(extra) => Err(Error::new(format!("unexpected argument `{extra}`"))),
      | None => Ok(args),
    }
  }

  /// Accepts one positional argument besides the `allowed` flags.
  pub fn with_positional(raw: &[String], name: &str, allowed: &[&str]) -> Result<(String, Self)> {
    let mut args = Self::parse(raw, allowed)?;
    let positional = args.positional.take().ok_or_else(|| Error::new(format!("missing <{name}>")))?;
    Ok((positional, args))
  }

  fn parse(raw: &[String], allowed: &[&str]) -> Result<Self> {
    let mut flags = BTreeMap::new();
    let mut positional = None;
    let mut rest = raw.iter();
    while let Some(arg) = rest.next() {
      let Some(flag) = arg.strip_prefix("--") else {
        if positional.replace(arg.clone()).is_some() {
          fail!("unexpected argument `{arg}`");
        }
        continue;
      };
      let (name, value) = match flag.split_once('=') {
        | Some((name, value)) => (name, value.to_owned()),
        | None => {
          let value = rest.next().ok_or_else(|| Error::new(format!("--{flag} needs a value")))?;
          (flag, value.clone())
        },
      };
      if !allowed.contains(&name) {
        fail!("unknown flag --{name}");
      }
      if flags.insert(name.to_owned(), value).is_some() {
        fail!("--{name} is given more than once");
      }
    }
    Ok(Self { flags, positional })
  }

  pub fn optional(&self, name: &str) -> Option<&str> {
    self.flags.get(name).map(String::as_str)
  }

  pub fn required(&self, name: &str) -> Result<&str> {
    self.optional(name).ok_or_else(|| Error::new(format!("--{name} is required")))
  }

  pub fn path(&self, name: &str) -> Result<PathBuf> {
    self.required(name).map(PathBuf::from)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn raw(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
  }

  #[test]
  fn reads_both_flag_forms_and_empty_values() {
    let args = Args::flags(&raw(&["--before", "", "--head=abc"]), &["before", "head"]).unwrap();
    assert_eq!(args.required("before").unwrap(), "");
    assert_eq!(args.required("head").unwrap(), "abc");
    assert!(args.required("tag").is_err());
  }

  #[test]
  fn rejects_what_a_typo_would_produce() {
    for bad in [&["--haed", "x"][..], &["--head"], &["--head", "x", "--head", "y"], &["stray"]] {
      assert!(Args::flags(&raw(bad), &["head"]).is_err(), "{bad:?}");
    }
  }

  #[test]
  fn takes_exactly_one_positional() {
    assert_eq!(Args::with_positional(&raw(&["1.2.3"]), "version", &[]).unwrap().0, "1.2.3");
    assert!(Args::with_positional(&raw(&[]), "version", &[]).is_err());
    assert!(Args::with_positional(&raw(&["1.2.3", "4"]), "version", &[]).is_err());
  }
}
