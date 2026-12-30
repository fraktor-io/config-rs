# config-rs

A [HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) and JSON configuration library for Rust. Its behavior follows Lightbend `config` v1.4.9. The core is `no_std`, and the crates have no external dependencies.

Start with [`fraktor-config`](crates/config/bundle/README.md). [`crates/config`](crates/config/README.md) lists all five crates.

## Repository layout

| Path | Content |
| :--- | :--- |
| `crates/config/` | The published crates. Their Quint specifications are in `specs/`. |
| `itf-cache/traces/` | Cached traces of the Quint specifications |
| `mbt-replays/`, `quint-verify/` | Registrations of the trace replays, and the bounds for `quint verify` |
| `tools/lean/` | Lean 4 proofs about `fraktor-config-domain`, over code extracted with Aeneas |
| `fuzz/` | Fuzz targets, in a workspace of their own |
| `docs/` | Design documents and intended differences from Apache Pekko |

## Tests

```sh
cargo test --workspace
FRAKTOR_MBT_MODE=cache cargo test --workspace -- --ignored
```

The second command replays the cached Quint traces. To generate new traces instead, run `npm install` and set `FRAKTOR_MBT_MODE=live`.

Format with `cargo fmt --all` on the pinned toolchain. Nightly rustfmt also applies the unstable options of `rustfmt.toml` and rewraps the comments.

## Lean proofs

`tools/lean` needs the Lean library of [Aeneas](https://github.com/AeneasVerif/aeneas), release `nightly-2026.12.04-bdd300b`, unpacked at `tools/lean/.aeneas`. Then run `lake build` in `tools/lean`.

## Origin

These crates were developed in [`fraktor-io/fraktor-rs`](https://github.com/fraktor-io/fraktor-rs). Issue numbers such as `#974` in comments, specifications, and design documents are issues of that repository.

## License

Apache-2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
