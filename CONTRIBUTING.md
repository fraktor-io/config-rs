# Contributing to config-rs

Everyone who takes part follows the [Code of Conduct](CODE_OF_CONDUCT.md). Report security vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

Search the [existing issues](https://github.com/fraktor-io/config-rs/issues) before you start. If the change is large, agree on its shape in an issue first.

## Repository layout

| Path | Content |
| :--- | :--- |
| `crates/config/` | The five library crates. [`crates/config/README.md`](crates/config/README.md) shows their dependencies. |
| `crates/config/*/specs/` | Quint specifications |
| `itf-cache/traces/` | Cached traces of the Quint specifications |
| `mbt-replays/`, `quint-verify/` | Registrations of the trace replays, and the bounds for `quint verify` |
| `tools/lean/` | Lean 4 proofs: `product/` about `fraktor-config-domain`, `tooling/` about `quint-shards-domain` |
| `tools/xtask/` | Repository checks and release automation, with the pure crate `quint-shards-domain` |
| `fuzz/` | Fuzz targets |
| `docs/` | Design documents, guides, and intended differences from Apache Pekko |

`fuzz/` and `tools/xtask/` are workspaces of their own, so their dependencies never enter the root `Cargo.lock`.

## Set up your environment

1. Install [rustup](https://rustup.rs/). It installs the toolchain of `rust-toolchain.toml` on first use.
2. Install [`cargo-make`](https://github.com/sagiegurari/cargo-make) and [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny).
3. Add the embedded target: `rustup target add thumbv7em-none-eabihf`.
4. To work on Quint specifications, install Node.js 22 or later and run `npm ci`.

## Check your change

While you work, run the task that fits the change:

| Task | What it checks |
| :--- | :--- |
| `makers test` | Unit and integration tests |
| `makers clippy` | Clippy without warnings, for the library crates and `xtask` |
| `makers no-std` | The `no_std` crates on the host and on `thumbv7em-none-eabihf` |
| `makers test-mbt-cache` | The cached Quint traces against the Rust code |
| `makers syn-check` | SPDX headers, `no_std` rules, and unfinished code |
| `makers packaging-check` | Metadata, license files, and dependencies of the published crates |
| `makers xtask-test` | The tests of `tools/xtask` |

Before you open a pull request, commit your change and run `makers ci`. The packaging task needs a clean working tree. [`Makefile.toml`](Makefile.toml) lists every task.

## Rules

- **The library crates have no external dependencies.** `makers packaging-check` rejects them, including dev-dependencies.
- **`domain`, `port`, and `kernel` do not use `std`** outside their tests.
- **Automation is Rust.** Write checks and release logic in `tools/xtask`, and call them from `Makefile.toml`. Python files are not accepted anywhere in the repository. Workflows only call `cargo`, `makers`, and command-line tools.
- **Actions are pinned.** Pin every third-party GitHub Action by its full commit SHA, and give each job only the permissions that it needs.
- **License headers.** Every Rust file starts with `// SPDX-License-Identifier: Apache-2.0`.

## Tests and formal verification

Start a bug fix with a test that fails because of the bug.

### Quint

If you change how includes, substitutions, or layers behave, change the Quint specification too.

1. Edit the `.qnt` file and run `makers quint-typecheck`.
2. Run `makers test-mbt-live`. It generates traces from the model and replays them against the Rust code.
3. Add a negative control: a broken variant of the model that the replay must reject.
4. Register each new test in `mbt-replays/`, and each new specification in `quint-verify/` and `itf-cache/traces/`. `makers quint-check` reports what is missing.

#### Shards

The `Quint Verify` workflow spreads the specifications over shards. The repository variable `QUINT_VERIFY_SHARDS` sets their number: `1`, `2`, `4`, `8`, or `16`, and `1` without the variable. Any other value fails the workflow.

- `makers quint-shards-plan` shows the split and `k_eff`. From `k_eff` shards on, the heaviest specification alone sets the lower bound of the run time, so more shards help little or not at all. Pass `--shards 4` to see another split, and compare the largest loads before you raise the variable past `k_eff`.
- `makers quint-shards-verify` checks that every specification and every replay runs in exactly one shard, for all five numbers.
- The job `Quint Verify gate` passes only when every planned shard succeeded. A skipped, cancelled, or missing shard fails it. Make this job the required check, because the names of the shard jobs change with their number.

The split uses `weight_sec` in `quint-verify/<name>.json`: the seconds that a GitHub runner needs for the typecheck and all replays of the specification, one after the other. Without it, `timeout_sec` counts.

### Lean 4

The pure decisions are in `fraktor-config-domain`, and those of the Quint shards in `tools/xtask/quint-shards-domain`. The `Lean Verify` workflow translates these crates to Lean and checks the proofs against the result, so you do not need Lean for a change that keeps the proofs valid.

If the workflow warns that the committed Lean is stale, download and extract its `regenerated-lean` artifact, run `cargo xtask lean-verify sync-generated --out-dir <directory>` with the directory that holds `gen_*`, and commit the changes. Do not use `sorry`, `admit`, or `axiom` in a proof. `makers lean-isolation` rejects them.

To check proofs locally on Linux, install [elan](https://github.com/leanprover/elan) and put `~/.elan/bin` on your `PATH`. Then export the `AENEAS_*` values of [`lean-verify.yml`](.github/workflows/lean-verify.yml), and run the `cargo xtask lean-verify` and `lake` commands of that workflow in the same order.

## Commits and pull requests

- Write issues, commits, and pull requests in English.
- Use [Conventional Commits](https://www.conventionalcommits.org/), for example `fix(kernel): keep the order of appended lists`. The release notes are built from these messages.
- Mark a breaking change with `!` after the type, or with a `BREAKING CHANGE:` footer.
- Keep each pull request to one concern. Pull requests are squash-merged, so the title becomes the commit message.
- Do not add AI signatures or `Co-Authored-By` trailers.

Maintainers release new versions as [Releasing](docs/guides/releasing.md) describes.

### Merge a pull request

Branch rules protect `main`, and every change reaches it through a pull request and the merge queue. A pull request can enter the queue when all review threads are resolved and these nine required checks pass:

- `Format, Clippy, and docs`
- `Tests and cached Quint replays`
- `no_std builds`
- `Repository rules and xtask tests`
- `Packages and fuzz targets`
- `Quint Verify gate`
- `Lean proofs`
- `RustSec advisories`
- `Dependency licenses`

When the pull request is ready, a maintainer runs `gh pr merge <number> --auto --squash`. GitHub adds the pull request to the queue as soon as it meets these requirements.

The queue runs the same nine checks again on the pull request combined with the current `main` and the entries ahead of it. It merges with the method `SQUASH` and the grouping strategy `ALLGREEN`: each pull request becomes one commit, and every entry of a group must pass. If a check fails, the queue removes the pull request. Fix the cause, then queue it again.
