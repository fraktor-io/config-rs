# fraktor-config-kernel

[![crates.io](https://img.shields.io/crates/v/fraktor-config-kernel.svg)](https://crates.io/crates/fraktor-config-kernel) [![docs.rs](https://docs.rs/fraktor-config-kernel/badge.svg)](https://docs.rs/fraktor-config-kernel)

A [HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) and JSON configuration library without I/O. The
crate is `#![no_std]` with `alloc`. Its behavior follows Lightbend `config` v1.4.9.

It parses documents, merges them, resolves substitutions, reads typed values, and renders the result. Files and
environment variables come in through the traits of
[`fraktor-config-port`](https://crates.io/crates/fraktor-config-port). To load files with little code, use
[`fraktor-config`](https://crates.io/crates/fraktor-config).

```rust
use core::time::Duration;

use fraktor_config_kernel::{Config, ConfigError};

fn main() -> Result<(), ConfigError> {
  let defaults = Config::parse_str("server { host = localhost, port = 8080, timeout = 5s }")?;
  let application = Config::parse_str("server.port = 9090\nurl = \"http://\"${server.host}\":\"${server.port}")?;

  let config = application.with_fallback(&defaults).resolve()?;

  assert_eq!(config.get_int("server.port")?, 9090);
  assert_eq!(config.get_duration("server.timeout")?, Duration::from_secs(5));
  assert_eq!(config.get_string("url")?, "http://localhost:9090");
  Ok(())
}
```

Parsing, include loading, and substitution have limits on depth, bytes, and steps, so a hostile document ends with an
error.

## License

Apache-2.0. See `LICENSE-APACHE` and `NOTICE`.
