# fraktor-config-domain

[![crates.io](https://img.shields.io/crates/v/fraktor-config-domain.svg)](https://crates.io/crates/fraktor-config-domain) [![docs.rs](https://docs.rs/fraktor-config-domain/badge.svg)](https://docs.rs/fraktor-config-domain)

Value objects and pure judgments for [HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) configuration.
The crate is `#![no_std]`, does not allocate, and has no dependencies.

Most applications need [`fraktor-config`](https://crates.io/crates/fraktor-config) or
[`fraktor-config-kernel`](https://crates.io/crates/fraktor-config-kernel) instead. This crate holds the decisions
that they share, and the types that appear in their API, such as `NestingBudget`, `DurationUnit`, and
`IncludePathPolicy`.

| Module | Content |
| :--- | :--- |
| `text` | Character classes, path expressions, nesting and token budgets |
| `literal` | Numbers, escapes, keywords, unquoted text, and quoting |
| `concat` | Value concatenation and list index keys |
| `units` | Durations and memory sizes |
| `merge` | Object merging and origins |
| `resolve` | Substitution lookup, cycles, and expansion budgets |
| `env` | Names of environment variables and hidden fields |
| `include` | Include paths, URLs, formats, and budgets |

The Lean 4 proofs about these judgments are in the repository under
[`tools/lean/product`](https://github.com/fraktor-io/config-rs/tree/main/tools/lean/product).

## License

Apache-2.0. See `LICENSE-APACHE` and `NOTICE`.
