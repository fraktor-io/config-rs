# fraktor-config-adaptor-std

[![crates.io](https://img.shields.io/crates/v/fraktor-config-adaptor-std.svg)](https://crates.io/crates/fraktor-config-adaptor-std) [![docs.rs](https://docs.rs/fraktor-config-adaptor-std/badge.svg)](https://docs.rs/fraktor-config-adaptor-std)

Standard library implementations of the traits in
[`fraktor-config-port`](https://crates.io/crates/fraktor-config-port).

- `FsIncludeResolver` reads included documents from files below a root directory. It refuses a document that lies
  outside the root once every symbolic link is followed, unless `allow_outside_root` is set.
- `StdEnvProvider` reads the environment variables of the process.

Pass them to [`fraktor-config-kernel`](https://crates.io/crates/fraktor-config-kernel).
[`fraktor-config`](https://crates.io/crates/fraktor-config) does this for you.

## License

Apache-2.0. See `LICENSE-APACHE` and `NOTICE`.
