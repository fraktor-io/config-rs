// SPDX-License-Identifier: Apache-2.0

//! The command line: one function per command group.

use std::{
  io::Read as _,
  path::{Path, PathBuf},
  time::{Duration, Instant},
};

use crate::{
  cli::Args,
  crates_io::{
    manifest::{copy_lock, ReleaseManifest},
    plan,
    publish::{self, ReleaseSource, CONFIRM_BUDGET},
    registry::{https_get, Expected, Registry},
  },
  error::{Error, Result},
  fail, files,
  git::{Git, RemoteTags},
  lean, packaging, quint, quint_shards, release_gate, release_notes, syn_check,
  version::{latest_stable, Version},
  workspace::Metadata,
};

const USAGE: &str = "\
usage: cargo xtask <command>

  check-packaging
  syn-check
  release-gate check-next <X.Y.Z> [--remote-tags <file>]
  release-gate set-version <X.Y.Z>
  release-gate update-lockfiles --version <X.Y.Z>
  release-gate verify-bump --version <X.Y.Z>
  release-gate scan-range --before <sha> --head <sha> [--format json|tsv] [--main-ref <ref>] [--remote-tags <file>]
  release-gate verify-release --tag <vX.Y.Z> --sha <sha> [--main-ref <ref>]
  release-gate latest-tag [--before <vX.Y.Z>]                      reads tags from stdin
  release-notes --tag <vX.Y.Z> --notes-file <path>
  crates-io plan [--format json|lines]
  crates-io record-manifest --version <X.Y.Z> --lockfile <path> --crates-dir <dir> --output <path>
  crates-io verify-crates --manifest <path> --crates-dir <dir> [--manifest-path <Cargo.toml>]
  crates-io copy-lock --from <dir> --to <path> (--sha256 <hex> | --manifest <path>)
  crates-io publish-loop --manifest <path> --sha <sha> --crates-dir <dir> --manifest-path <Cargo.toml> --lockfile <path>
  crates-io confirm --crate <name> --version <X.Y.Z> --sha256 <hex>
  crates-io confirm-all --manifest <path>
  quint-check typecheck
  quint-check mbt-replays-check
  quint-shards plan [--shards 1|2|4|8|16] [--workers <n>] [--budget <seconds>] [--format json|text]
  quint-shards verify-partition
  quint-shards run --shard <K/N>
  lean-verify check-isolation
  lean-verify fetch-aeneas --download-dir <dir> --aeneas-dir <dir> [--arch x86_64|aarch64]
  lean-verify install-charon-toolchain --aeneas-dir <dir>
  lean-verify extract --out-dir <dir> --aeneas-dir <dir>
  lean-verify diff --out-dir <dir> [--diff-file <path>]
  lean-verify sync-generated --out-dir <dir>
  lean-verify build
  lean-verify verify-axioms

`--root <dir>` before the command selects another repository.";

const MAIN_REF: &str = "origin/main";

/// Runs the command that `args`, without the program name, describe.
pub fn run(args: &[String]) -> Result<()> {
  let (root, args) = split_root(args)?;
  let words: Vec<&str> = args.iter().take(2).map(String::as_str).collect();
  let after = |count: usize| args.get(count..).unwrap_or_default();
  match words.as_slice() {
    | ["check-packaging", ..] => Args::flags(after(1), &[]).and_then(|_| packaging::check(&root)),
    | ["syn-check", ..] => Args::flags(after(1), &[]).and_then(|_| syn_check::check(&root)),
    | ["release-notes", ..] => release_notes_command(&root, after(1)),
    | ["release-gate", command] => release_gate_command(&root, command, after(2)),
    | ["crates-io", command] => crates_io_command(&root, command, after(2)),
    | ["quint-check", command] => quint_command(&root, command, after(2)),
    | ["quint-shards", command] => quint_shards_command(&root, command, after(2)),
    | ["lean-verify", command] => lean_command(&root, command, after(2)),
    | ["help" | "--help" | "-h", ..] => {
      println!("{USAGE}");
      Ok(())
    },
    | _ => Err(Error::new(format!("unknown command `{}`\n\n{USAGE}", words.join(" ")))),
  }
}

/// Splits `--root <dir>` from the rest. Without it, the root is the repository that this tool was built in.
///
/// Some commands start programs in another directory, so the root is always absolute.
fn split_root(args: &[String]) -> Result<(PathBuf, &[String])> {
  let (root, rest) = match args {
    | [flag, root, rest @ ..] if flag == "--root" => (PathBuf::from(root), rest),
    | _ => (Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), args),
  };
  let root = root.canonicalize().map_err(|error| Error::at_path(&root, error))?;
  Ok((root, rest))
}

fn unknown<T>(group: &str, command: &str) -> Result<T> {
  Err(Error::new(format!("unknown command `{group} {command}`\n\n{USAGE}")))
}

fn remote_tags(root: &Path, args: &Args) -> Result<RemoteTags> {
  match args.optional("remote-tags") {
    | Some(path) => files::read(Path::new(path)).map(|text| RemoteTags::parse(&text)),
    | None => Git::new(root).remote_tags(),
  }
}

fn release_gate_command(root: &Path, command: &str, rest: &[String]) -> Result<()> {
  match command {
    | "check-next" => {
      let (version, args) = Args::with_positional(rest, "X.Y.Z", &["remote-tags"])?;
      let version = version.parse()?;
      release_gate::check_next(&files::read(&root.join("Cargo.toml"))?, version, &remote_tags(root, &args)?)?;
      println!("{version} can be the next release");
    },
    | "set-version" => {
      let (version, _) = Args::with_positional(rest, "X.Y.Z", &[])?;
      release_gate::set_version(root, version.parse()?)?;
    },
    | "update-lockfiles" => {
      let args = Args::flags(rest, &["version"])?;
      release_gate::update_lockfiles(root, args.required("version")?.parse()?)?;
    },
    | "verify-bump" => {
      let args = Args::flags(rest, &["version"])?;
      let version = args.required("version")?.parse()?;
      release_gate::verify_bump(root, version)?;
      println!("the working tree holds exactly the version bump to {version}");
    },
    | "scan-range" => {
      let args = Args::flags(rest, &["before", "head", "format", "main-ref", "remote-tags"])?;
      let tags = remote_tags(root, &args)?;
      let main_ref = args.optional("main-ref").unwrap_or(MAIN_REF);
      let (before, head) = (args.required("before")?, args.required("head")?);
      let scan = release_gate::scan_range(&Git::new(root), before, head, main_ref, &tags)?;
      for rejected in &scan.rejected {
        eprintln!("::warning::Not a release: {}", rejected.replace('\n', " "));
      }
      match args.optional("format").unwrap_or("json") {
        | "json" => {
          println!("{}", serde_json::to_string(&scan.releases).map_err(|error| Error::new(error.to_string()))?);
        },
        | "tsv" => scan.releases.iter().for_each(|release| println!("{}\t{}", release.sha, release.tag)),
        | other => fail!("unknown format `{other}`"),
      }
    },
    | "verify-release" => {
      let args = Args::flags(rest, &["tag", "sha", "main-ref"])?;
      let (tag, sha) = (args.required("tag")?, args.required("sha")?);
      let _ = release_gate::verify_release(&Git::new(root), tag, sha, args.optional("main-ref").unwrap_or(MAIN_REF))?;
      println!("{tag} matches the workspace and the lockfiles at {sha}");
    },
    | "latest-tag" => {
      let args = Args::flags(rest, &["before"])?;
      let before = args.optional("before").filter(|tag| !tag.is_empty());
      let limit = match before {
        | Some(tag) => Some(Version::from_tag(tag).ok_or_else(|| Error::new(format!("`{tag}` is not a release tag")))?),
        | None => None,
      };
      let mut stdin = String::new();
      let _ = std::io::stdin().read_to_string(&mut stdin).map_err(|error| Error::new(format!("stdin: {error}")))?;
      let is_earlier = |tag: &&str| limit.is_none_or(|limit| Version::from_tag(tag.trim()).is_some_and(|v| v < limit));
      if let Some(version) = latest_stable(stdin.lines().filter(is_earlier)) {
        println!("{}", version.tag());
      }
    },
    | other => return unknown("release-gate", other),
  }
  Ok(())
}

fn release_notes_command(root: &Path, rest: &[String]) -> Result<()> {
  let args = Args::flags(rest, &["tag", "notes-file"])?;
  let notes = release_notes::collect(&Git::new(root), packaging::REPOSITORY, args.required("tag")?)?;
  files::write_atomic(&args.path("notes-file")?, notes.as_bytes())
}

fn crates_io_command(root: &Path, command: &str, rest: &[String]) -> Result<()> {
  let start = Instant::now();
  let registry = Registry { get: &https_get, sleep: &std::thread::sleep, elapsed: &|| start.elapsed() };
  let load_manifest = |args: &Args| ReleaseManifest::load(&args.path("manifest")?);
  match command {
    | "plan" => {
      let args = Args::flags(rest, &["format"])?;
      let layers = plan::layers(&Metadata::load(&root.join("Cargo.toml"))?)?;
      match args.optional("format").unwrap_or("json") {
        | "json" => println!("{}", serde_json::json!({ "layers": layers })),
        | "lines" => layers.iter().flatten().for_each(|name| println!("{name}")),
        | other => fail!("unknown format `{other}`"),
      }
    },
    | "record-manifest" => {
      let args = Args::flags(rest, &["version", "lockfile", "crates-dir", "output"])?;
      let metadata = Metadata::load(&root.join("Cargo.toml"))?;
      let version = args.required("version")?.parse()?;
      let manifest = ReleaseManifest::record(&metadata, version, &args.path("lockfile")?, &args.path("crates-dir")?)?;
      manifest.save(&args.path("output")?)?;
    },
    | "verify-crates" => {
      let args = Args::flags(rest, &["manifest", "crates-dir", "manifest-path"])?;
      let manifest = load_manifest(&args)?;
      manifest.verify_crates(&args.path("crates-dir")?)?;
      if let Some(path) = args.optional("manifest-path") {
        manifest.verify_workspace(&Metadata::load(Path::new(path))?)?;
      }
      println!("{} packages match the release manifest", manifest.crates.len());
    },
    | "copy-lock" => {
      let args = Args::flags(rest, &["from", "to", "sha256", "manifest"])?;
      let expected = match (args.optional("sha256"), args.optional("manifest")) {
        | (Some(sha256), None) => sha256.parse()?,
        | (None, Some(_)) => load_manifest(&args)?.lockfile_sha256,
        | _ => fail!("copy-lock needs either --sha256 or --manifest"),
      };
      copy_lock(&args.path("from")?, &args.path("to")?, &expected)?;
    },
    | "publish-loop" => {
      let args = Args::flags(rest, &["manifest", "sha", "crates-dir", "manifest-path", "lockfile"])?;
      let manifest = load_manifest(&args)?;
      let source = ReleaseSource {
        manifest_path: args.path("manifest-path")?,
        lockfile: args.path("lockfile")?,
        crates_dir: args.path("crates-dir")?,
      };
      source.verify(&manifest, args.required("sha")?)?;
      if std::env::var_os("CARGO_REGISTRY_TOKEN").is_none_or(|token| token.is_empty()) {
        fail!("CARGO_REGISTRY_TOKEN is not set");
      }
      let uploaded = publish::run(&manifest, &registry, &|name| source.upload(&manifest, name))?;
      println!("uploaded {} of {} crates in this run", uploaded.len(), manifest.crates.len());
    },
    | "confirm" => {
      let args = Args::flags(rest, &["crate", "version", "sha256"])?;
      let (name, version) = (args.required("crate")?, args.required("version")?);
      let _: Version = version.parse()?;
      let sha256 = args.required("sha256")?.parse()?;
      registry.confirm(Expected { name, version, sha256: &sha256 }, Duration::ZERO)?;
    },
    | "confirm-all" => {
      let args = Args::flags(rest, &["manifest"])?;
      publish::confirm_all(&load_manifest(&args)?, &registry, CONFIRM_BUDGET)?;
    },
    | other => return unknown("crates-io", other),
  }
  Ok(())
}

fn quint_command(root: &Path, command: &str, rest: &[String]) -> Result<()> {
  let _ = Args::flags(rest, &[])?;
  match command {
    | "typecheck" => quint::typecheck(root),
    | "mbt-replays-check" => quint::check_registrations(root),
    | other => unknown("quint-check", other),
  }
}

fn quint_shards_command(root: &Path, command: &str, rest: &[String]) -> Result<()> {
  match command {
    | "plan" => {
      let args = Args::flags(rest, &["shards", "workers", "budget", "format"])?;
      let count = quint_shards::parse_count(args.optional("shards").unwrap_or("1"))?;
      let workers = args.optional("workers").map_or(Ok(1), |text| quint_shards::parse_positive("workers", text))?;
      let budget = args.optional("budget").map(|text| quint_shards::parse_positive("budget", text)).transpose()?;
      let report = quint_shards::report(root, count, workers, budget)?;
      match args.optional("format").unwrap_or("json") {
        | "json" => {
          println!("{}", serde_json::to_string(&report).map_err(|error| Error::new(error.to_string()))?);
        },
        | "text" => print!("{report}"),
        | other => fail!("unknown format `{other}`"),
      }
      Ok(())
    },
    | "verify-partition" => Args::flags(rest, &[]).and_then(|_| quint_shards::verify_partition(root)),
    | "run" => {
      let args = Args::flags(rest, &["shard"])?;
      quint_shards::run(root, args.required("shard")?.parse()?)
    },
    | other => unknown("quint-shards", other),
  }
}

fn lean_command(root: &Path, command: &str, rest: &[String]) -> Result<()> {
  match command {
    | "check-isolation" => Args::flags(rest, &[]).and_then(|_| lean::check_isolation(root)),
    | "fetch-aeneas" => {
      let args = Args::flags(rest, &["download-dir", "aeneas-dir", "arch"])?;
      let arch = args.optional("arch").unwrap_or(std::env::consts::ARCH);
      let pins = |key: &str| std::env::var(key).ok();
      lean::aeneas_release::fetch(&args.path("download-dir")?, &args.path("aeneas-dir")?, arch, &pins)
    },
    | "install-charon-toolchain" => {
      let args = Args::flags(rest, &["aeneas-dir"])?;
      lean::install_charon_toolchain(&args.path("aeneas-dir")?)
    },
    | "extract" => {
      let args = Args::flags(rest, &["out-dir", "aeneas-dir"])?;
      lean::extract(root, &args.path("out-dir")?, &args.path("aeneas-dir")?)
    },
    | "diff" => {
      let args = Args::flags(rest, &["out-dir", "diff-file"])?;
      lean::diff(root, &args.path("out-dir")?, args.optional("diff-file").map(Path::new))
    },
    | "sync-generated" => {
      let args = Args::flags(rest, &["out-dir"])?;
      lean::sync_generated(root, &args.path("out-dir")?)
    },
    | "build" => Args::flags(rest, &[]).and_then(|_| lean::build(root)),
    | "verify-axioms" => Args::flags(rest, &[]).and_then(|_| lean::verify_axioms(root)),
    | other => unknown("lean-verify", other),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_relative_root_becomes_absolute() {
    let args = ["--root", ".", "syn-check"].map(str::to_owned);
    let (root, rest) = split_root(&args).unwrap();
    assert_eq!(root, std::env::current_dir().unwrap().canonicalize().unwrap());
    assert_eq!(rest, ["syn-check"]);
  }

  #[test]
  fn a_missing_root_is_an_error() {
    assert!(split_root(&["--root", "no/such/directory"].map(str::to_owned)).is_err());
  }
}
