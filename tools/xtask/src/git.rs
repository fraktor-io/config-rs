// SPDX-License-Identifier: Apache-2.0

//! The facts that the checks read from Git.

use std::{
  collections::BTreeMap,
  io::ErrorKind,
  path::{Path, PathBuf},
  process::Command,
};

use crate::{
  error::{Error, Result},
  process,
};

/// A Git working tree.
#[derive(Debug, Clone)]
pub struct Git {
  root: PathBuf,
}

impl Git {
  pub fn new(root: &Path) -> Self {
    Self { root: root.to_path_buf() }
  }

  fn command(&self, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    let _ = command.arg("-C").arg(&self.root).args(["-c", "core.quotepath=false"]).args(args);
    command
  }

  pub fn text(&self, args: &[&str]) -> Result<String> {
    process::capture_text(&mut self.command(args))
  }

  /// Every file that is tracked, or that is untracked and not ignored. Paths that no longer exist are left out.
  pub fn present_files(&self) -> Result<Vec<String>> {
    let listed = self.text(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?;
    let mut files = Vec::new();
    for path in listed.split('\0').filter(|path| !path.is_empty()) {
      match self.root.join(path).symlink_metadata() {
        | Ok(_) => files.push(path.to_owned()),
        | Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {},
        | Err(error) => return Err(Error::at_path(Path::new(path), error)),
      }
    }
    files.sort();
    files.dedup();
    Ok(files)
  }

  /// The paths of the working tree that differ from `HEAD`, untracked files included.
  pub fn changed_files(&self) -> Result<Vec<String>> {
    let tracked = self.text(&["diff", "--name-only", "--no-renames", "-z", "HEAD"])?;
    let untracked = self.text(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    let changed = tracked.split('\0').chain(untracked.split('\0'));
    Ok(changed.filter(|path| !path.is_empty()).map(str::to_owned).collect())
  }

  pub fn commit(&self, revision: &str) -> Result<String> {
    let spec = format!("{revision}^{{commit}}");
    let sha = self
      .text(&["rev-parse", "--verify", "--quiet", "--end-of-options", &spec])
      .map_err(|_| Error::new(format!("`{revision}` is not a commit of this repository")))?;
    Ok(sha.trim().to_owned())
  }

  /// The first parent of `commit`, or `None` for a root commit.
  pub fn parent(&self, commit: &str) -> Result<Option<String>> {
    let line = self.text(&["rev-list", "--parents", "--max-count=1", commit])?;
    Ok(line.split_whitespace().nth(1).map(str::to_owned))
  }

  pub fn is_ancestor(&self, commit: &str, of: &str) -> Result<bool> {
    let _ = self.commit(of)?;
    process::succeeds(&mut self.command(&["merge-base", "--is-ancestor", commit, of]))
  }

  pub fn files_changed_between(&self, before: &str, after: &str) -> Result<Vec<String>> {
    let listed = self.text(&["diff-tree", "-r", "--name-only", "--no-renames", "-z", before, after])?;
    Ok(listed.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
  }

  /// The content of `path` at `commit`, or `None` when the commit has no such file.
  pub fn file_at(&self, commit: &str, path: &str) -> Result<Option<String>> {
    if self.text(&["ls-tree", "--name-only", commit, "--", path])?.is_empty() {
      return Ok(None);
    }
    self.text(&["show", &format!("{commit}:{path}")]).map(Some)
  }

  /// The commit of every tag on `origin`.
  pub fn remote_tags(&self) -> Result<RemoteTags> {
    Ok(RemoteTags::parse(&self.text(&["ls-remote", "--tags", "origin"])?))
  }
}

/// The tags of a remote, each with the commit that it points at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteTags(BTreeMap<String, String>);

impl RemoteTags {
  /// Reads the output of `git ls-remote --tags`. The peeled `^{}` line of an annotated tag names its commit.
  pub fn parse(ls_remote: &str) -> Self {
    let mut tags = BTreeMap::new();
    for line in ls_remote.lines() {
      let Some((sha, reference)) = line.split_once('\t') else { continue };
      let name = reference.trim().trim_start_matches("refs/tags/");
      match name.strip_suffix("^{}") {
        | Some(peeled) => {
          let _ = tags.insert(peeled.to_owned(), sha.to_owned());
        },
        | None => {
          let _ = tags.entry(name.to_owned()).or_insert_with(|| sha.to_owned());
        },
      }
    }
    Self(tags)
  }

  pub fn commit_of(&self, tag: &str) -> Option<&str> {
    self.0.get(tag).map(String::as_str)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_annotated_tag_resolves_to_its_commit() {
    let tags = RemoteTags::parse("aaa\trefs/tags/v0.1.0\nbbb\trefs/tags/v0.2.0\nccc\trefs/tags/v0.2.0^{}\n");
    assert_eq!(tags.commit_of("v0.1.0"), Some("aaa"));
    assert_eq!(tags.commit_of("v0.2.0"), Some("ccc"));
    assert_eq!(tags.commit_of("v0.3.0"), None);
  }
}
