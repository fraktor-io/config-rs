// SPDX-License-Identifier: Apache-2.0

//! File access whose errors name the path.

use std::{fs, path::Path};

use serde::de::DeserializeOwned;

use crate::error::{Error, Result};

pub fn read(path: &Path) -> Result<String> {
  fs::read_to_string(path).map_err(|error| Error::at_path(path, error))
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
  serde_json::from_str(&read(path)?).map_err(|error| Error::at_path(path, error))
}

pub fn create_dir(path: &Path) -> Result<()> {
  fs::create_dir_all(path).map_err(|error| Error::at_path(path, error))
}

pub fn copy(from: &Path, to: &Path) -> Result<()> {
  fs::copy(from, to).map(drop).map_err(|error| Error::new(format!("{} -> {}: {error}", from.display(), to.display())))
}

/// Writes `content` beside `path` and renames it into place, so that no reader sees half a file.
pub fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
  let name = path.file_name().ok_or_else(|| Error::at_path(path, "not a file path"))?.to_string_lossy();
  if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
    create_dir(parent)?;
  }
  let partial = path.with_file_name(format!(".{name}.{}.partial", std::process::id()));
  let written = fs::write(&partial, content).and_then(|()| fs::rename(&partial, path));
  if written.is_err() {
    let _ = fs::remove_file(&partial);
  }
  written.map_err(|error| Error::at_path(path, error))
}

/// The names of the entries of `dir`, sorted. A missing directory has none.
pub fn entry_names(dir: &Path) -> Result<Vec<String>> {
  if !dir.exists() {
    return Ok(Vec::new());
  }
  let mut names = Vec::new();
  for entry in fs::read_dir(dir).map_err(|error| Error::at_path(dir, error))? {
    let entry = entry.map_err(|error| Error::at_path(dir, error))?;
    names.push(entry.file_name().to_string_lossy().into_owned());
  }
  names.sort();
  Ok(names)
}

/// The stems of the files of `dir` with `extension`, sorted.
pub fn stems(dir: &Path, extension: &str) -> Result<Vec<String>> {
  let suffix = format!(".{extension}");
  Ok(entry_names(dir)?.iter().filter_map(|name| name.strip_suffix(&suffix).map(str::to_owned)).collect())
}
