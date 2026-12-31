# config-rs

[![crates.io](https://img.shields.io/crates/v/fraktor-config.svg)](https://crates.io/crates/fraktor-config) [![docs.rs](https://docs.rs/fraktor-config/badge.svg)](https://docs.rs/fraktor-config)

[HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) and JSON configuration for Rust. The behavior follows Lightbend `config` v1.4.9.

- **`no_std` core.** The parser, the resolver, and the query API need only `alloc`.
- **No external dependencies.** The published crates depend only on each other.
- **Checked by models and proofs.** [Quint](https://quint-lang.org/) models are replayed against the Rust code, and the core decisions are proved in [Lean 4](https://lean-lang.org/).

All five crates are on [crates.io](https://crates.io/crates/fraktor-config) at `0.3.0`. [Releasing](docs/guides/releasing.md) describes how a new version is published.

## Crates

Most applications need only `fraktor-config` and the `Config` type of `fraktor-config-kernel`.

| Crate | Environment | Description |
| :--- | :--- | :--- |
| [`fraktor-config`](crates/config/bundle/README.md) | `std` (default) or `no_std` | Loads application configuration over registered reference configuration |
| [`fraktor-config-kernel`](crates/config/kernel/README.md) | `no_std` + `alloc` | Parser, resolver, and query API |
| [`fraktor-config-port`](crates/config/port/README.md) | `no_std` + `alloc` | Traits for includes and environment variables |
| [`fraktor-config-domain`](crates/config/domain/README.md) | `no_std`, no allocation | Value objects and decisions of the HOCON rules |
| [`fraktor-config-adaptor-std`](crates/config/adaptor-std/README.md) | `std` | File includes and process environment variables |

## Quickstart

```toml
[dependencies]
fraktor-config = "0.3"
fraktor-config-kernel = "0.3"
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
fraktor-config = { version = "0.3", default-features = false }
fraktor-config-kernel = "0.3"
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
