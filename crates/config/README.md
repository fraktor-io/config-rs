# crates/config

The HOCON configuration crates. The dependency direction is `domain` and `port` ← `kernel` ← `bundle`, and `port` ← `adaptor-std` ← `bundle`.

| Role | Crate | Description |
| :--- | :--- | :--- |
| [`domain`](domain/README.md) | `fraktor-config-domain` | Pure `no_std`, zero-allocation value objects and judgments |
| [`port`](port/README.md) | `fraktor-config-port` | Sans-IO `no_std` (`alloc`) port traits for includes and environment variables |
| [`kernel`](kernel/README.md) | `fraktor-config-kernel` | Sans-IO `no_std` (`alloc`) HOCON and JSON parser, resolver, and query API |
| [`adaptor-std`](adaptor-std/README.md) | `fraktor-config-adaptor-std` | File includes and environment variables on the standard library |
| [`bundle`](bundle/README.md) | `fraktor-config` | Loads application configuration over registered reference configuration |

## Links

- Design: [docs/design/config-hocon-architecture.md](../../docs/design/config-hocon-architecture.md)
- Repository root: [README.md](../../README.md)
