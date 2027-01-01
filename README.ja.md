<p align="center">
  <img src="https://raw.githubusercontent.com/fraktor-io/config-rs/main/docs/assets/logo.png" alt="config-rs logo" width="180" />
</p>

# config-rs

Rust 向けの [HOCON](https://github.com/lightbend/config/blob/v1.4.9/HOCON.md) と JSON の設定ライブラリです。動作は Lightbend `config` v1.4.9 に準拠しています。

[English](https://github.com/fraktor-io/config-rs/blob/main/README.md) | 日本語

**プロジェクトの状況**　CI、Quint Verify、Lean Verify は `main` への push ごとに実行します。すべてのワークフローの実行結果は [GitHub Actions](https://github.com/fraktor-io/config-rs/actions) で確認できます。

| カテゴリ | バッジ |
| --- | --- |
| **クレート** | [![crates.io](https://img.shields.io/crates/v/fraktor-config.svg)](https://crates.io/crates/fraktor-config) [![docs.rs](https://docs.rs/fraktor-config/badge.svg)](https://docs.rs/fraktor-config) |
| **CI** | [![CI](https://github.com/fraktor-io/config-rs/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush) [![Quint Verify](https://github.com/fraktor-io/config-rs/actions/workflows/quint-verify.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/quint-verify.yml?query=branch%3Amain+event%3Apush) [![Lean Verify](https://github.com/fraktor-io/config-rs/actions/workflows/lean-verify.yml/badge.svg?branch=main&event=push)](https://github.com/fraktor-io/config-rs/actions/workflows/lean-verify.yml?query=branch%3Amain+event%3Apush) |
| **Rust / ツールチェーン** | [![MSRV: 1.95](https://img.shields.io/badge/MSRV-1.95-orange.svg)](https://github.com/fraktor-io/config-rs/blob/main/Cargo.toml) [![no_std](https://img.shields.io/badge/no__std-kernel-lightgrey.svg)](https://doc.rust-lang.org/reference/names/preludes.html#the-no_std-attribute) |
| **レビュー** | [![CodeRabbit Pull Request Reviews](https://img.shields.io/coderabbit/prs/github/fraktor-io/config-rs?utm_source=oss&utm_medium=github&utm_campaign=fraktor-io%2Fconfig-rs&labelColor=171717&color=FF570A&link=https%3A%2F%2Fcoderabbit.ai&label=CodeRabbit+Reviews)](https://coderabbit.ai) [![Sourcery](https://img.shields.io/badge/Sourcery-enabled-brightgreen)](https://sourcery.ai) |
| **セキュリティ・依存関係** | [![Renovate](https://img.shields.io/badge/renovate-enabled-brightgreen.svg)](https://renovatebot.com) [![Dependabot Alerts](https://img.shields.io/badge/dependabot-alerts-025e8c.svg)](https://github.com/fraktor-io/config-rs/security/dependabot) |
| **ライセンス** | [![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/fraktor-io/config-rs/blob/main/LICENSE) |

- **`no_std` 対応のコア。** パーサー、リゾルバー、クエリ API に必要なのは `alloc` だけです。
- **外部依存なし。** 公開しているクレートは、互いに依存するだけで、外部のクレートには依存しません。
- **モデルと証明による検証。** [Quint](https://quint-lang.org/) のモデルを Rust のコードに対して再生し、中核となる判定ロジックを [Lean 4](https://lean-lang.org/) で証明しています。

5 つのクレートは、すべて [crates.io](https://crates.io/crates/fraktor-config) で `0.4.0` を公開しています。新しいバージョンの公開手順は[リリースガイド](docs/guides/releasing.md)（英語）で説明しています。

## クレート

ほとんどのアプリケーションでは、`fraktor-config` と、`fraktor-config-kernel` の `Config` 型だけで足ります。

| クレート | 環境 | 説明 | リンク |
| :--- | :--- | :--- | :--- |
| [`fraktor-config`](crates/config/bundle/README.md) | `std`（既定）または `no_std` | 登録済みのリファレンス設定にアプリケーションの設定を重ねて読み込む | [crates.io](https://crates.io/crates/fraktor-config) · [docs.rs](https://docs.rs/fraktor-config/latest/fraktor_config/) |
| [`fraktor-config-kernel`](crates/config/kernel/README.md) | `no_std` + `alloc` | パーサー、リゾルバー、クエリ API | [crates.io](https://crates.io/crates/fraktor-config-kernel) · [docs.rs](https://docs.rs/fraktor-config-kernel/latest/fraktor_config_kernel/) |
| [`fraktor-config-port`](crates/config/port/README.md) | `no_std` + `alloc` | インクルードと環境変数のためのトレイト | [crates.io](https://crates.io/crates/fraktor-config-port) · [docs.rs](https://docs.rs/fraktor-config-port/latest/fraktor_config_port/) |
| [`fraktor-config-domain`](crates/config/domain/README.md) | `no_std`、メモリ割り当てなし | HOCON の規則を表す値オブジェクトと判定ロジック | [crates.io](https://crates.io/crates/fraktor-config-domain) · [docs.rs](https://docs.rs/fraktor-config-domain/latest/fraktor_config_domain/) |
| [`fraktor-config-adaptor-std`](crates/config/adaptor-std/README.md) | `std` | ファイルのインクルードとプロセスの環境変数 | [crates.io](https://crates.io/crates/fraktor-config-adaptor-std) · [docs.rs](https://docs.rs/fraktor-config-adaptor-std/latest/fraktor_config_adaptor_std/) |

## クイックスタート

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

  // `factory.load()` を使うと、代わりに作業ディレクトリの `application.json` と `application.conf` を読み込みます。
  let config = factory.layer(&Config::parse_str("http.port = 9090")?)?;

  assert_eq!(config.get_string("http.host")?, "localhost");
  assert_eq!(config.get_int("http.port")?, 9090);
  Ok(())
}
```

## `std` なしでの利用

`fraktor-config` の既定のフィーチャーを無効にします。この例のもう一つのクレートは変更不要です。

```toml
[dependencies]
fraktor-config = { version = "0.4", default-features = false }
fraktor-config-kernel = "0.4"
```

この場合も、クイックスタートと同じように、アプリケーションがパース済みの `Config` を `ConfigFactory::layer` に渡します。`ConfigFactory::load` はファイルを読み込むため、`std` が必要です。別のプラットフォームでインクルードに対応するには、`fraktor-config-port` のトレイトを実装します。

## 形式検証

| ツール | 検証内容 | 場所 |
| :--- | :--- | :--- |
| Quint | インクルード、置換、設定の重ね合わせのモデル。テストでは、各モデルのトレースを Rust のコードに対して再生します。負の対照では、わざと壊したモデルを再生し、テストがそれを拒否することを確かめます。 | `crates/config/*/specs/`、`itf-cache/`、`mbt-replays/` |
| Lean 4 | `fraktor-config-domain` に関する定理。[Charon と Aeneas](https://github.com/AeneasVerif/aeneas) で Rust のコードを Lean に変換し、CI では変換し直した結果に対して証明を検査します。 | `tools/lean/` |

証明に使う公理は、Lean の標準の公理である `propext`、`Classical.choice`、`Quot.sound` だけです。

## 開発

[rustup](https://rustup.rs/)、[`cargo-make`](https://github.com/sagiegurari/cargo-make)、[`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny) をインストールしてから、CI と同じ検査を実行します。

```sh
rustup target add thumbv7em-none-eabihf
makers ci
```

| コマンド | 用途 |
| :--- | :--- |
| `makers test` | テストを実行する |
| `makers test-mbt-cache` | キャッシュ済みの Quint トレースを再生する |
| `npm ci && makers test-mbt-live` | 新しい Quint トレースを生成して再生する |
| `makers fmt` | コードを整形する |
| `cargo xtask help` | リポジトリの検査とリリースのコマンドを一覧表示する |

開発の進め方は [CONTRIBUTING.md](CONTRIBUTING.md)（英語）で説明しています。

## 由来

これらのクレートは、もともと [`fraktor-io/fraktor-rs`](https://github.com/fraktor-io/fraktor-rs) で開発していました。ソースコードのコメント、仕様、設計文書にある `#974` のような issue 番号は、fraktor-rs リポジトリの issue を指します。

## ライセンス

Apache-2.0 です。[`LICENSE`](LICENSE) と [`NOTICE`](NOTICE) を参照してください。
