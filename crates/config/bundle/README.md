# fraktor-config

[![crates.io](https://img.shields.io/crates/v/fraktor-config.svg)](https://crates.io/crates/fraktor-config) [![docs.rs](https://docs.rs/fraktor-config/badge.svg)](https://docs.rs/fraktor-config)

Loads the [HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) configuration of an application over the
reference configuration of its modules.

```toml
[dependencies]
fraktor-config = "0.2"
fraktor-config-kernel = "0.2"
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

Each module registers the text of its reference configuration. There is no search for `reference.conf` files.
`LoadOptions` selects another application file or directory, and turns on the `CONFIG_FORCE_` environment variables.

## Features

| Feature | Default | Effect |
| :--- | :--- | :--- |
| `std` | yes | Reads files and the environment of the process |

Without `std`, the crate is `#![no_std]` with `alloc`, and `ConfigFactory::layer` takes a `Config` that is already
parsed.

## License

Apache-2.0. See `LICENSE-APACHE` and `NOTICE`.
