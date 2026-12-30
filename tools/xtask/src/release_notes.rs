// SPDX-License-Identifier: Apache-2.0

//! Release notes from the Conventional Commits since the previous release.

use std::fmt::Write as _;

use crate::{
  error::{Error, Result},
  git::Git,
  version::{latest_stable, Version},
};

const BREAKING: &str = "Breaking Changes";
const OTHER: &str = "Other Changes";

/// The section of each commit type, in the order of the notes.
const SECTIONS: [(&str, &[&str]); 9] = [
  (BREAKING, &[]),
  ("Features", &["feat"]),
  ("Bug Fixes", &["fix"]),
  ("Performance", &["perf"]),
  ("Refactoring", &["refactor"]),
  ("Documentation", &["docs"]),
  ("Tests and Verification", &["test"]),
  ("Build and CI", &["build", "ci", "chore", "style"]),
  (OTHER, &[]),
];

/// A commit message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
  pub subject: String,
  pub body: String,
}

impl Commit {
  fn section_and_line(&self) -> (&'static str, String) {
    let conventional = self.subject.split_once(": ").and_then(|(head, description)| {
      let (head, bang) = head.strip_suffix('!').map_or((head, false), |head| (head, true));
      let (kind, scope) = match head.strip_suffix(')').and_then(|head| head.split_once('(')) {
        | Some((kind, scope)) => (kind, Some(scope)),
        | None => (head, None),
      };
      let is_type = !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_lowercase());
      is_type.then_some((kind, scope, bang, description))
    });
    let Some((kind, scope, bang, description)) = conventional else {
      return (OTHER, self.subject.clone());
    };
    let line = scope.map_or_else(|| description.to_owned(), |scope| format!("**{scope}**: {description}"));
    let footer = |line: &str| line.starts_with("BREAKING CHANGE: ") || line.starts_with("BREAKING-CHANGE: ");
    if bang || self.body.lines().any(footer) {
      return (BREAKING, line);
    }
    let section = SECTIONS.iter().find(|(_, kinds)| kinds.contains(&kind)).map_or(OTHER, |(title, _)| title);
    (section, line)
  }

  fn is_version_bump(&self) -> bool {
    self.subject.starts_with("chore(release): ")
  }
}

/// The Markdown notes of the release `tag`, for the `commits` since `previous`, oldest first.
pub fn render(repository: &str, tag: &str, previous: Option<&str>, commits: &[Commit]) -> String {
  let entries: Vec<_> =
    commits.iter().filter(|commit| !commit.is_version_bump()).map(Commit::section_and_line).collect();
  let mut notes = format!("# {tag}\n");
  for (title, _) in SECTIONS {
    let lines: Vec<_> = entries.iter().filter(|(section, _)| *section == title).collect();
    if !lines.is_empty() {
      let _ = write!(notes, "\n## {title}\n\n");
      for (_, line) in lines {
        let _ = writeln!(notes, "- {line}");
      }
    }
  }
  if entries.is_empty() {
    notes.push_str("\nNo changes since the previous release.\n");
  }
  let (label, target) = match previous {
    | Some(previous) => ("Full changelog", format!("compare/{previous}...{tag}")),
    | None => ("All commits", format!("commits/{tag}")),
  };
  let _ = writeln!(notes, "\n**{label}**: {repository}/{target}");
  notes
}

/// Reads the first-parent commits between the previous stable tag, or the root commit, and `tag`.
pub fn collect(git: &Git, repository: &str, tag: &str) -> Result<String> {
  let version = Version::from_tag(tag).ok_or_else(|| Error::new(format!("`{tag}` is not a release tag (vX.Y.Z)")))?;
  let commit = git.commit(&format!("refs/tags/{tag}"))?;
  let reachable = git.text(&["tag", "--list", "v*", "--merged", &commit])?;
  let earlier = reachable.lines().filter(|name| Version::from_tag(name).is_some_and(|other| other < version));
  let previous = latest_stable(earlier).map(Version::tag);

  let range = previous.as_ref().map_or_else(|| commit.clone(), |previous| format!("refs/tags/{previous}..{commit}"));
  let log = git.text(&["log", "--first-parent", "--reverse", "--format=%s%x1f%b%x1e", &range])?;
  let commits: Vec<Commit> = log
    .split('\u{1e}')
    .filter_map(|record| record.trim_start().split_once('\u{1f}'))
    .map(|(subject, body)| Commit { subject: subject.to_owned(), body: body.to_owned() })
    .collect();
  Ok(render(repository, tag, previous.as_deref(), &commits))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn commit(subject: &str, body: &str) -> Commit {
    Commit { subject: subject.to_owned(), body: body.to_owned() }
  }

  #[test]
  fn groups_commits_by_type_and_leaves_out_the_bump() {
    let commits = [
      commit("fix(kernel): read a `+=` entry once (#4)", ""),
      commit("feat: add lists (#5)", ""),
      commit("feat(port)!: rename EnvProvider (#6)", ""),
      commit("refactor(domain): split units (#7)", "BREAKING CHANGE: MemoryUnit moved"),
      commit("Tidy: things", ""),
      commit("chore(release): bump workspace version to v0.2.0 (#8)", ""),
    ];
    let expected = "\
# v0.2.0

## Breaking Changes

- **port**: rename EnvProvider (#6)
- **domain**: split units (#7)

## Features

- add lists (#5)

## Bug Fixes

- **kernel**: read a `+=` entry once (#4)

## Other Changes

- Tidy: things

**Full changelog**: https://example.test/r/compare/v0.1.0...v0.2.0
";
    assert_eq!(render("https://example.test/r", "v0.2.0", Some("v0.1.0"), &commits), expected);
  }

  #[test]
  fn the_first_release_links_its_commits() {
    let notes = render("https://example.test/r", "v0.1.0", None, &[]);
    assert!(notes.contains("No changes since the previous release."));
    assert!(notes.ends_with("**All commits**: https://example.test/r/commits/v0.1.0\n"));
  }
}
