<p align="center">
  <img src="https://raw.githubusercontent.com/fraktor-io/config-rs/main/docs/assets/logo.png" alt="config-rs logo" width="180" />
</p>

# config-rs

[HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) and JSON configuration for Rust. The behavior follows Lightbend `config` v1.4.9.

English | [日本語](https://github.com/fraktor-io/config-rs/blob/main/README.ja.md)

**Project status** · CI, Quint Verify, and Lean Verify run on every push to `main`. See [GitHub Actions](https://github.com/fraktor-io/config-rs/actions) for all workflow runs.

| Category | Badges |
| --- | --- |
| **Crates** | [![crates.io](https://img.shields.io/crates/v/fraktor-config.svg)](https://crates.io/crates/fraktor-config) [![docs.rs](https://docs.rs/fraktor-config/badge.svg)](https://docs.rs/fraktor-config) |
| **CI** | [![CI](https://github.com/fraktor-io/config-rs/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush) [![Quint Verify](https://github.com/fraktor-io/config-rs/actions/workflows/quint-verify.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/quint-verify.yml?query=branch%3Amain+event%3Apush) [![Lean Verify](https://github.com/fraktor-io/config-rs/actions/workflows/lean-verify.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/lean-verify.yml?query=branch%3Amain+event%3Apush) |
| **Rust / Toolchain** | [![MSRV: 1.95](https://img.shields.io/badge/MSRV-1.95-orange.svg)](https://github.com/fraktor-io/config-rs/blob/main/Cargo.toml) [![no_std](https://img.shields.io/badge/no__std-kernel-lightgrey.svg)](https://doc.rust-lang.org/reference/names/preludes.html#the-no_std-attribute) |
| **Reviews** | [![CodeRabbit Pull Request Reviews](https://img.shields.io/coderabbit/prs/github/fraktor-io/config-rs?utm_source=oss&utm_medium=github&utm_campaign=fraktor-io%2Fconfig-rs&labelColor=171717&color=FF570A&link=https%3A%2F%2Fcoderabbit.ai&label=CodeRabbit+Reviews)](https://coderabbit.ai) [![Sourcery](https://img.shields.io/badge/Sourcery-enabled-brightgreen)](https://sourcery.ai) |
| **Security & Dependencies** | [![Renovate](https://img.shields.io/badge/renovate-enabled-brightgreen.svg)](https://renovatebot.com) [![Dependabot Alerts](https://img.shields.io/badge/dependabot-alerts-025e8c.svg)](https://github.com/fraktor-io/config-rs/security/dependabot) |
| **License** | [![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/fraktor-io/config-rs/blob/main/LICENSE) |

- **`no_std` core.** The parser, the resolver, and the query API need only `alloc`.
- **No external dependencies.** The published crates depend only on each other.
- **Checked by models and proofs.** [Quint](https://quint-lang.org/) models are replayed against the Rust code, and the core decisions are proved in [Lean 4](https://lean-lang.org/).

All five crates are on [crates.io](https://crates.io/crates/fraktor-config) at `0.4.0`. [Releasing](docs/guides/releasing.md) describes how a new version is published.

## Crates

Most applications need only `fraktor-config` and the `Config` type of `fraktor-config-kernel`.

| Crate | Environment | Description | Links |
| :--- | :--- | :--- | :--- |
| [`fraktor-config`](crates/config/bundle/README.md) | `std` (default) or `no_std` | Loads application configuration over registered reference configuration | [crates.io](https://crates.io/crates/fraktor-config) · [docs.rs](https://docs.rs/fraktor-config/latest/fraktor_config/) |
| [`fraktor-config-kernel`](crates/config/kernel/README.md) | `no_std` + `alloc` | Parser, resolver, and query API | [crates.io](https://crates.io/crates/fraktor-config-kernel) · [docs.rs](https://docs.rs/fraktor-config-kernel/latest/fraktor_config_kernel/) |
| [`fraktor-config-port`](crates/config/port/README.md) | `no_std` + `alloc` | Traits for includes and environment variables | [crates.io](https://crates.io/crates/fraktor-config-port) · [docs.rs](https://docs.rs/fraktor-config-port/latest/fraktor_config_port/) |
| [`fraktor-config-domain`](crates/config/domain/README.md) | `no_std`, no allocation | Value objects and decisions of the HOCON rules | [crates.io](https://crates.io/crates/fraktor-config-domain) · [docs.rs](https://docs.rs/fraktor-config-domain/latest/fraktor_config_domain/) |
| [`fraktor-config-adaptor-std`](crates/config/adaptor-std/README.md) | `std` | File includes and process environment variables | [crates.io](https://crates.io/crates/fraktor-config-adaptor-std) · [docs.rs](https://docs.rs/fraktor-config-adaptor-std/latest/fraktor_config_adaptor_std/) |

## Quickstart

```toml
[dependencies]
fraktor-config = "0.4"
fraktor-config-kernel = "0.4"
```

```rust
use fraktor_config::ConfigFactory;
use fraktor_config_kernel::{Config, ConfigError};

fn main() -> Result<(), ConfigError> {
  let factory = ConfigFactory::new().register_reference("http", "http { host = localhost, port = 8080 }");

  // `factory.load()` reads `application.json` and `application.conf` from the working directory instead.
  let config = factory.layer(&Config::parse_str("http.port = 9090")?)?;

  assert_eq!(config.get_string("http.host")?, "localhost");
  assert_eq!(config.get_int("http.port")?, 9090);
  Ok(())
}
```

## Use without `std`

Turn off the default features of `fraktor-config`. The other crates in the example need no change.

```toml
[dependencies]
fraktor-config = { version = "0.4", default-features = false }
fraktor-config-kernel = "0.4"
```

`ConfigFactory::layer` then takes a `Config` that the application has already parsed, as in the quickstart. `ConfigFactory::load` needs `std`, because it reads files. To support includes on another platform, implement the traits of `fraktor-config-port`.

## Formal verification

| Tool | What it checks | Where |
| :--- | :--- | :--- |
| Quint | Models of includes, substitutions, and layering. Tests replay the traces of each model against the Rust code. Negative controls replay broken models, and the tests must reject them. | `crates/config/*/specs/`, `itf-cache/`, `mbt-replays/` |
| Lean 4 | Theorems about `fraktor-config-domain`. [Charon and Aeneas](https://github.com/AeneasVerif/aeneas) translate the Rust code to Lean, and CI checks the proofs against a fresh translation. | `tools/lean/` |

The proofs use only the standard axioms of Lean: `propext`, `Classical.choice`, and `Quot.sound`.

## Development

Install [rustup](https://rustup.rs/), [`cargo-make`](https://github.com/sagiegurari/cargo-make), and [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny). Then run the checks of CI:

```sh
rustup target add thumbv7em-none-eabihf
makers ci
```

| Command | Purpose |
| :--- | :--- |
| `makers test` | Run the tests |
| `makers test-mbt-cache` | Replay the cached Quint traces |
| `npm ci && makers test-mbt-live` | Generate new Quint traces and replay them |
| `makers fmt` | Format the code |
| `cargo xtask help` | List the commands for repository checks and releases |

[CONTRIBUTING.md](CONTRIBUTING.md) explains the workflow.

## Origin

These crates were developed in [`fraktor-io/fraktor-rs`](https://github.com/fraktor-io/fraktor-rs). Issue numbers such as `#974` in source comments, specifications, and design documents are issues of that repository.

## License

Apache-2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
