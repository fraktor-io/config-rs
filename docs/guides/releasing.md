# Releasing

This guide is for maintainers. It describes how a version of the five library crates is prepared, tagged, and published.

Version `0.1.0` of all five crates is on crates.io. It was uploaded by hand, because Trusted Publishing needs a crate that exists. Uploads by the release workflow are switched on: `PUBLISH_CRATES_IO` is `'true'`, and every later `0.x` release goes out through Trusted Publishing without a required reviewer.

## Versions

- All five crates share one version, `[workspace.package].version` in the root `Cargo.toml`.
- Versions follow [Semantic Versioning](https://semver.org/). Before `1.0`, a minor release may break the API, and a patch release may not.
- A release tag is `vX.Y.Z` on a commit of `main`. The release workflow ignores tags with a pre-release suffix.

## Switches

The switches are constants in the workflows, so a change to them goes through a pull request.

| Switch | Workflow | Value | When it is `'true'` |
| :--- | :--- | :--- | :--- |
| `PUSH_RELEASE_TAG` | `lib-bump-version.yml` | `'true'` | A merged version bump gets its tag |
| `PUSH_RELEASE_TAG` | `lib-release.yml` | `'true'` | A tag creates a GitHub Release |
| `PUBLISH_CRATES_IO` | `lib-release.yml` | `'true'` | A tag also uploads the crates to crates.io |

## Set up the repository

Do this once.

1. Create a GitHub App with the repository permissions **Contents: write** and **Pull requests: write**, and install it on this repository. Store its ID in the variable `MERGE_LINE_APP_ID` and its private key in the secret `MERGE_LINE_APP_PRIVATE_KEY`. The workflows need the App because a tag that is pushed with `GITHUB_TOKEN` starts no other workflow.
2. Create the environment `release` in the repository settings. Under **Deployment branches and tags**, allow only `main` and the tag pattern `v*.*.*`. Do not add required reviewers before `1.0`.
3. Turn on **Private vulnerability reporting** in the security settings. [SECURITY.md](../../SECURITY.md) sends reporters there.

Without the App, `Lib Bump Version` opens no pull request, and it only warns when it finds a version bump to tag. Push the tag yourself in that case.

## Make a release

1. Run the workflow **Lib Bump Version** on `main` with the next version. Clear **draft** when it is not a rehearsal. The workflow opens the pull request `release/vX.Y.Z`, which changes only `Cargo.toml`, `Cargo.lock`, and `fuzz/Cargo.lock`.
2. Review the pull request and merge it. The push to `main` verifies the commit and pushes the tag `vX.Y.Z`.
3. The tag starts **Lib Release**. It packages the crates, seals their SHA-256 digests in `release-manifest.json`, uploads them when `PUBLISH_CRATES_IO` is `'true'`, and creates the GitHub Release. A `v0.*` release is marked as a pre-release.
4. Edit the notes of the GitHub Release. Describe the upgrade impact of breaking changes, and list each fixed vulnerability with its GHSA or CVE ID.

### The first release

The workspace is already at `0.1.0`, and **Lib Bump Version** accepts only a higher version. Push the tag of `0.1.0` yourself, on the commit that the uploaded crates were packaged from:

```sh
git fetch origin
sha=2c4009a0609894b0ad19cd99320e486b405d8d7a
cargo xtask release-gate verify-release --tag v0.1.0 --sha "$sha"
git push origin "$sha":refs/tags/v0.1.0
```

Do not tag a later commit. Each package records its commit, so the sealed digests would differ from the checksums on crates.io, and the release would fail. The workflow file at this commit still has uploads switched off, so the tag creates only the GitHub Release.

### Rehearse or resume

- To rehearse, run **Lib Release** on `main` without a tag. It packages and seals the crates, and stops there.
- To resume a failed release, run **Lib Release** on `main` with the existing tag. Crates that are already on crates.io with the sealed checksum are skipped.

## How tags stay correct in a merge queue

A merge queue can push several squash commits to `main` at once, and a workflow runs only once for that push. The version bump need not be the last commit of the push.

`cargo xtask release-gate scan-range` therefore examines every first-parent commit between the old and the new head of `main`. It accepts a commit when all of these are true:

- The commit changes exactly `Cargo.toml`, `Cargo.lock`, and `fuzz/Cargo.lock`.
- These files change only the lockstep version, and the version increases.
- The commit is on `main`, and the remote does not have the tag yet.

Each accepted commit gets its own tag. The workflow warns about a commit that changes the version in any other way, and does not tag it.

## Publish to crates.io

The workflow uses [Trusted Publishing](https://crates.io/docs/trusted-publishing). GitHub proves the identity of the run with an OIDC token, and crates.io exchanges it for a token that expires after a short time. The repository stores no crates.io token.

### Register a crate

The five current crates are registered. Repeat these steps for a new crate before the version bump of its first release. crates.io lets you configure a trusted publisher only for a crate that exists, so the first version of a crate needs a token.

1. Check out a commit of `main` that still has the last released version. The crates that the new crate depends on are then on crates.io already. If the new crate needs a change of them that is not released, release that change first.
2. Create a crates.io API token with the scopes `publish-new` and `publish-update`, limited to `fraktor-config*` and with a short expiry. Pass it to Cargo with `cargo login`.
3. Publish the new crates in the order that `cargo xtask crates-io plan --format lines` prints. Run `cargo publish --locked -p <crate>` for each one.
4. Revoke the token.
5. In the settings of each crate on crates.io, add a trusted publisher with the repository `fraktor-io/config-rs`, the workflow `lib-release.yml`, and the environment `release`. Then turn on the option that requires trusted publishing for new versions.

To stop uploads, set `PUBLISH_CRATES_IO` to `'false'` in a pull request.

An upload cannot be undone. A version can only be [yanked](https://doc.rust-lang.org/cargo/commands/cargo-yank.html).

### What the workflow guarantees

- `package` compiles the crates and holds no credential. It seals the digest of every package and of `Cargo.lock`.
- `publish` is the only job with `id-token: write`. It packages each crate again and uploads it only if the digest is the sealed one. It moves to the next crate only when crates.io serves the uploaded one with that checksum. It revokes its token at the end, even after a failure.
- `confirm` reads the checksum of every crate from the sparse index and from the API of crates.io, without a credential.

### Approval

| Versions | Rule for the environment `release` |
| :--- | :--- |
| `0.x` | No approval. The review of the version bump is the approval. |
| `1.0` and later | A maintainer confirms each upload. Add required reviewers to the environment before the release of `1.0.0`. |
