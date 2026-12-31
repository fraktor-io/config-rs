# fraktor-config-port

[![crates.io](https://img.shields.io/crates/v/fraktor-config-port.svg)](https://crates.io/crates/fraktor-config-port) [![docs.rs](https://docs.rs/fraktor-config-port/badge.svg)](https://docs.rs/fraktor-config-port)

The traits through which [`fraktor-config-kernel`](https://crates.io/crates/fraktor-config-kernel) reaches the
outside world. The crate is `#![no_std]` with `alloc` and has no dependencies.

- `IncludeResolver` gives the kernel the documents that `include` statements name.
- `EnvProvider` gives it environment variables.

Implement these traits to load configuration on a target without a file system or a process environment, or to supply
documents from memory in tests. [`fraktor-config-adaptor-std`](https://crates.io/crates/fraktor-config-adaptor-std)
implements both on the standard library.

## License

Apache-2.0. See `LICENSE-APACHE` and `NOTICE`.
