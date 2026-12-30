// SPDX-License-Identifier: Apache-2.0

//! Which commit may become a release, and under which tag.

use std::{collections::BTreeSet, path::Path};

use serde::Serialize;

use crate::{
  cargo_files::{
    require_locked_version, with_locked_version, with_version, workspace_version, BUMP_FILES, FUZZ_LOCK, MANIFEST,
    ROOT_LOCK,
  },
  error::{Error, Result},
  fail, files,
  git::{Git, RemoteTags},
  version::Version,
  workspace::Metadata,
};

/// The contents of the three files that hold the lockstep version.
#[derive(Debug, Clone, PartialEq, Eq)]
struct VersionFiles {
  manifest: String,
  root_lock: String,
  fuzz_lock: String,
}

impl VersionFiles {
  fn in_worktree(root: &Path) -> Result<Self> {
    Ok(Self {
      manifest: files::read(&root.join(MANIFEST))?,
      root_lock: files::read(&root.join(ROOT_LOCK))?,
      fuzz_lock: files::read(&root.join(FUZZ_LOCK))?,
    })
  }

  fn at(git: &Git, commit: &str) -> Result<Self> {
    let read = |path| git.file_at(commit, path)?.ok_or_else(|| Error::new(format!("commit {commit} has no {path}")));
    Ok(Self { manifest: read(MANIFEST)?, root_lock: read(ROOT_LOCK)?, fuzz_lock: read(FUZZ_LOCK)? })
  }

  fn bumped_to(&self, version: Version) -> Result<Self> {
    Ok(Self {
      manifest: with_version(&self.manifest, version)?,
      root_lock: with_locked_version(&self.root_lock, version).map_err(|error| error.within(ROOT_LOCK))?,
      fuzz_lock: with_locked_version(&self.fuzz_lock, version).map_err(|error| error.within(FUZZ_LOCK))?,
    })
  }

  /// Requires every file to record `version`.
  fn require_version(&self, version: Version) -> Result<()> {
    let found = workspace_version(&self.manifest)?;
    if found != version {
      fail!("the workspace version is {found}, not {version}");
    }
    require_locked_version(&self.root_lock, version).map_err(|error| error.within(ROOT_LOCK))?;
    require_locked_version(&self.fuzz_lock, version).map_err(|error| error.within(FUZZ_LOCK))
  }
}

/// Requires `after` to be `before` with every lockstep version raised to `version`, and nothing else changed.
fn require_exact_bump(before: &VersionFiles, after: &VersionFiles, changed: &[String], version: Version) -> Result<()> {
  let changed: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
  if changed != BTreeSet::from(BUMP_FILES) {
    let listed: Vec<&str> = changed.into_iter().collect();
    fail!("a version bump changes exactly {}, but this one changes: {}", BUMP_FILES.join(", "), listed.join(", "));
  }
  let previous = workspace_version(&before.manifest)?;
  if version <= previous {
    fail!("version {version} is not greater than {previous}");
  }
  let expected = before.bumped_to(version)?;
  for (path, expected, actual) in [
    (MANIFEST, &expected.manifest, &after.manifest),
    (ROOT_LOCK, &expected.root_lock, &after.root_lock),
    (FUZZ_LOCK, &expected.fuzz_lock, &after.fuzz_lock),
  ] {
    if expected != actual {
      fail!("{path} does not hold exactly the lockstep version {version}, or it changes something else");
    }
  }
  Ok(())
}

/// Requires `next` to be a release that can follow the current workspace version.
pub fn check_next(manifest: &str, next: Version, tags: &RemoteTags) -> Result<()> {
  let current = workspace_version(manifest)?;
  if next <= current {
    fail!("{next} is not greater than the workspace version {current}");
  }
  if let Some(commit) = tags.commit_of(&next.tag()) {
    fail!("tag {} already exists on the remote at {commit}", next.tag());
  }
  Ok(())
}

pub fn set_version(root: &Path, version: Version) -> Result<()> {
  let path = root.join(MANIFEST);
  files::write_atomic(&path, with_version(&files::read(&path)?, version)?.as_bytes())
}

pub fn update_lockfiles(root: &Path, version: Version) -> Result<()> {
  for lock in [ROOT_LOCK, FUZZ_LOCK] {
    let path = root.join(lock);
    let updated = with_locked_version(&files::read(&path)?, version).map_err(|error| error.within(lock))?;
    files::write_atomic(&path, updated.as_bytes())?;
  }
  Ok(())
}

/// Requires the working tree to be `HEAD` plus the bump to `version`.
pub fn verify_bump(root: &Path, version: Version) -> Result<()> {
  let git = Git::new(root);
  let before = VersionFiles::at(&git, "HEAD")?;
  require_exact_bump(&before, &VersionFiles::in_worktree(root)?, &git.changed_files()?, version)?;
  let metadata = Metadata::load(&root.join(MANIFEST))?;
  let expected = version.to_string();
  let skewed: Vec<String> = metadata
    .packages
    .iter()
    .filter(|package| package.version != expected)
    .map(|package| format!("{} is at {}, not {version}", package.name, package.version))
    .collect();
  Error::from_violations("verify-bump", &skewed)
}

/// A commit that may be tagged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
  pub sha: String,
  pub tag: String,
}

/// The result of a range scan.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scan {
  /// The commits to tag, oldest first.
  pub releases: Vec<Release>,
  /// Why a commit that changes the version is not a release.
  pub rejected: Vec<String>,
}

/// Finds every release among the first-parent commits of `before..head`, or in `head` alone when `before` is empty or
/// all zeros, as GitHub sends it for a new branch.
///
/// One push of a merge queue carries several squash commits, so the bump need not be the last one.
pub fn scan_range(git: &Git, before: &str, head: &str, main_ref: &str, tags: &RemoteTags) -> Result<Scan> {
  let head = git.commit(head)?;
  let commits = if before.bytes().all(|b| b == b'0') {
    vec![head]
  } else {
    let range = format!("{}..{head}", git.commit(before)?);
    git.text(&["rev-list", "--first-parent", "--reverse", &range])?.lines().map(str::to_owned).collect()
  };

  let mut scan = Scan::default();
  for sha in commits {
    match release_of(git, &sha, main_ref, tags) {
      | Ok(Some(version)) => scan.releases.push(Release { sha, tag: version.tag() }),
      | Ok(None) => {},
      | Err(error) => scan.rejected.push(format!("{sha}: {error}")),
    }
  }
  Ok(scan)
}

/// The version that `commit` releases, or `None` when it does not change the version or already has its tag.
fn release_of(git: &Git, commit: &str, main_ref: &str, tags: &RemoteTags) -> Result<Option<Version>> {
  let Some(parent) = git.parent(commit)? else { return Ok(None) };
  let changed = git.files_changed_between(&parent, commit)?;
  if !changed.iter().any(|path| path == MANIFEST) {
    return Ok(None);
  }
  let (Some(old), Some(new)) = (git.file_at(&parent, MANIFEST)?, git.file_at(commit, MANIFEST)?) else {
    return Ok(None);
  };
  let version = workspace_version(&new)?;
  if workspace_version(&old)? == version {
    return Ok(None);
  }

  require_exact_bump(&VersionFiles::at(git, &parent)?, &VersionFiles::at(git, commit)?, &changed, version)?;
  if !git.is_ancestor(commit, main_ref)? {
    fail!("the commit is not on {main_ref}");
  }
  match tags.commit_of(&version.tag()) {
    | Some(tagged) if tagged == commit => Ok(None),
    | Some(tagged) => Err(Error::new(format!("tag {} already exists on the remote at {tagged}", version.tag()))),
    | None => Ok(Some(version)),
  }
}

/// Requires `tag` to name the version that the workspace has at `commit`, a commit of `main_ref`.
pub fn verify_release(git: &Git, tag: &str, commit: &str, main_ref: &str) -> Result<Version> {
  let version = Version::from_tag(tag).ok_or_else(|| Error::new(format!("`{tag}` is not a release tag (vX.Y.Z)")))?;
  let commit = git.commit(commit)?;
  if !git.is_ancestor(&commit, main_ref)? {
    fail!("commit {commit} is not on {main_ref}");
  }
  VersionFiles::at(git, &commit)?
    .require_version(version)
    .map_err(|error| error.within(format!("{tag} at {commit}")))?;
  Ok(version)
}
