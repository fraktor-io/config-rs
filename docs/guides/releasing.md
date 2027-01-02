# Releasing

This guide is for maintainers. It describes how a version of the five library crates is prepared, tagged, and published.

All five crates are on crates.io. The first version, `0.1.0`, was uploaded by hand, because Trusted Publishing needs a crate that exists. Uploads by the release workflow are switched on: `PUBLISH_CRATES_IO` is `'true'`, and every later `0.x` release goes out through Trusted Publishing without a required reviewer.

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
4. Create a GitHub App named `fraktor-release-sync` with the repository permission **Contents: write**, and install it only on `fraktor-io/fraktor-rs`. In the settings of the organization, store its ID in the variable `FRAKTOR_RELEASE_SYNC_APP_ID` and its private key in the secret `FRAKTOR_RELEASE_SYNC_APP_PRIVATE_KEY`, and give this repository access to both. [Notify fraktor-rs](#notify-fraktor-rs) uses them.

Without the first App, `Lib Bump Version` opens no pull request, and it only warns when it finds a version bump to tag. Push the tag yourself in that case.

## Make a release

Both pull requests of a release go through the merge queue, as [Merge a pull request](../../CONTRIBUTING.md#merge-a-pull-request) describes.

1. Open a documentation pull request that updates the version in `README.md`, `SECURITY.md`, and `crates/config/bundle/README.md`, and merge it before the version bump. The bundle README is packaged as the crates.io page of `fraktor-config`, so a later change does not reach the released version. Keep these files out of the version bump, because a bump that changes any other file gets no tag.
2. Run the workflow **Lib Bump Version** on `main` with the next version. Clear **draft** when it is not a rehearsal. The workflow opens the pull request `release/vX.Y.Z`, which changes only `Cargo.toml`, `Cargo.lock`, and `fuzz/Cargo.lock`.
3. Review the pull request and merge it through the merge queue. The push to `main` verifies the commit and pushes the tag `vX.Y.Z`.
4. The tag starts **Lib Release**. It packages the crates, seals their SHA-256 digests in `release-manifest.json`, uploads them when `PUBLISH_CRATES_IO` is `'true'`, and creates the GitHub Release. A `v0.*` release is marked as a pre-release.
5. Edit the notes of the GitHub Release. Describe the upgrade impact of breaking changes, and list each fixed vulnerability with its GHSA or CVE ID.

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

### Notify fraktor-rs

When `confirm` has verified every crate, the job `notify-fraktor-rs` sends a `repository_dispatch` event to `fraktor-io/fraktor-rs`. The event type is `first-party-crate-released`, and `client_payload` has these fields:

| Field | Value |
| :--- | :--- |
| `source_repo` | `fraktor-io/config-rs` |
| `version` | The released version without the `v`, from `release-manifest.json` |
| `crates` | The names of the published crates in publish order, from `release-manifest.json` |

The job runs only in this repository, and only for a release that uploads to crates.io. A resumed release sends the event again, so the receiver must accept a repeated version.

A failure of this job does not fail the release, because the upload cannot be undone. The run shows a warning and a note in its summary. It does the same when `FRAKTOR_RELEASE_SYNC_APP_ID` is not set, and then it sends nothing. To send the event again, rerun the job or resume the release.

### Approval

| Versions | Rule for the environment `release` |
| :--- | :--- |
| `0.x` | No approval. The review of the version bump is the approval. |
| `1.0` and later | A maintainer confirms each upload. Add required reviewers to the environment before the release of `1.0.0`. |
