# web-fetch-runner

[jobworkerp](https://github.com/jobworkerp-rs/jobworkerp-rs) ジョブキュー向けの Web コンテンツ処理プラグイン集。

[English README](README.md)

## 概要

各プラグインは `cdylib` 共有ライブラリとしてコンパイルされ、jobworkerp ランタイムが動的にロードして実行する。プラグインは**入力→出力の純粋な変換**を行い、Web コンテンツの取得・加工のみを担当する。DB 保存等の永続化は jobworkerp サーバがプラグインの出力に基づいて行う。

### 主な特徴

- **Protobuf I/O** — 設定・引数・結果はすべて protobuf エンコードされ、jobworkerp ランタイムとの型安全な通信を実現
- **HTTP/WebDriver 選択** — Web ページ取得系プラグインは、静的ページ（HTTP / reqwest）と JavaScript 描画が必要な動的ページ（Selenium WebDriver）の両方に対応。`oneof fetch_settings` で切り替え可能

## プラグイン一覧

| プラグイン | name() | 用途 |
|-----------|--------|------|
| [rss-feed-checker](plugins/rss-feed-checker/) | `RssFeedFetcher` | RSS/Atom/JSON Feed の取得・パース |
| [browse-page](plugins/browse-page/) | `WebPageBrowser` | Web ページの閲覧・コンテンツ抽出・スクリーンショット |
| [extract-content](plugins/extract-content/) | `WebPageContentExtractor` | CSS/XPath セレクタによる構造化コンテンツ抽出 |
| [listing-page-extractor](plugins/listing-page-extractor/) | `WebListingPageExtractor` | 一覧ページからのアイテム抽出（ページネーション対応） |

## ワークスペース構成

```
web-fetch-runner/
├── crawler-common/          # 共通インフラ（WebDriver, HTML処理, HTTP クライアント等）
├── plugins/
│   ├── rss-feed-checker/         # RssFeedFetcher プラグイン
│   ├── browse-page/         # WebPageBrowser プラグイン
│   ├── extract-content/     # WebPageContentExtractor プラグイン
│   └── listing-page-extractor/# WebListingPageExtractor プラグイン
└── .cargo/config.toml       # リンカ設定（clang + mold）
```

## ビルド

### 前提条件

- Rust 1.80+
- `protobuf-compiler`（protoc）
- `clang` + `mold` リンカ
- WebDriver テスト実行時: ChromeDriver（Docker 等）

### コマンド

```bash
# 全プラグインビルド
cargo build

# リリースビルド
cargo build --release

# 個別ビルド
cargo build -p rss-feed-checker
cargo build -p browse-page
cargo build -p extract-content
cargo build -p listing-page-extractor
```

ビルド成果物（`.so` ファイル）は `target/debug/` または `target/release/` に生成される。

## テスト

```bash
# 単体テスト（ネットワーク不要）
cargo test

# 結合テスト（ネットワーク必要）
cargo test -- --ignored

# 個別プラグインのテスト
cargo test -p rss-feed-checker
cargo test -p rss-feed-checker -- --ignored   # 実サイトへの結合テスト含む
```

## 配布物

[GitHub Release](https://github.com/jobworkerp-rs/web-fetch-runner/releases) には、対応する各プラットフォーム向けの全プラグインを xz で圧縮して添付している。あわせて `THIRD-PARTY-LICENSES.txt`（静的リンクしている Rust crate のライセンス一覧）、[jobworkerp のプラグインのレジストリ](https://github.com/jobworkerp-rs/jobworkerp-plugin-registry)向けの manifest（`jobworkerp-plugin.<id>.json`）、`SHA256SUMS` も添付する。

| プラグイン | Linux x86_64 | Linux aarch64 | macOS arm64 |
|---|---|---|---|
| rss-feed-checker | `rss_feed_checker-x86_64-linux.so.xz` | `rss_feed_checker-aarch64-linux.so.xz` | `rss_feed_checker-aarch64-darwin.dylib.xz` |
| listing-page-extractor | `listing_page_extractor-x86_64-linux.so.xz` | `listing_page_extractor-aarch64-linux.so.xz` | `listing_page_extractor-aarch64-darwin.dylib.xz` |
| browse-page | `browse_page-x86_64-linux.so.xz` | `browse_page-aarch64-linux.so.xz` | `browse_page-aarch64-darwin.dylib.xz` |
| extract-content | `extract_content-x86_64-linux.so.xz` | `extract_content-aarch64-linux.so.xz` | `extract_content-aarch64-darwin.dylib.xz` |

動作要件:

- Linux: glibc 2.39 以降（例: Ubuntu 24.04、Debian 13）。動的リンクするのは C ランタイム（glibc、libgcc）だけで、TLS は rustls を使うため OpenSSL は不要。
- macOS: Apple Silicon の macOS 11.0 以降。

レジストリには、各プラグインを次の id と runner 名で載せる（runner 名は、`PLUGINS_RUNNER_DIR` から読み込んだときにプラグインが名乗る名前と同じ）。定義は `plugin-variants/` にある。

| プラグイン | レジストリの id | runner 名 |
|---|---|---|
| rss-feed-checker | `rss-feed-fetcher` | `RssFeedFetcher` |
| listing-page-extractor | `web-listing-page-extractor` | `WebListingPageExtractor` |
| browse-page | `web-page-browser` | `WebPageBrowser` |
| extract-content | `web-page-content-extractor` | `WebPageContentExtractor` |

asset 名に版を含めないため、最新版は常に同じ URL で取得できる。

```bash
curl -fsSLO https://github.com/jobworkerp-rs/web-fetch-runner/releases/latest/download/extract_content-x86_64-linux.so.xz
curl -fsSLO https://github.com/jobworkerp-rs/web-fetch-runner/releases/latest/download/SHA256SUMS
sha256sum -c --ignore-missing SHA256SUMS
# 任意: ビルドの provenance を検証する
gh attestation verify extract_content-x86_64-linux.so.xz --repo jobworkerp-rs/web-fetch-runner
xz -d extract_content-x86_64-linux.so.xz
```

## プラグインインターフェース

各プラグインは `jobworkerp-plugin-abi` の `PluginV2` トレイトを実装し、`register_plugin_v2!` で登録する。

### FFI エントリポイント

```rust
extern "C" fn load_multi_method_plugin_v2() -> PluginInstanceRaw
```

### 実行フロー

1. `load(settings: Vec<u8>)` — protobuf エンコードされた設定で、プラグイン所有の Tokio runtime 上に非同期初期化する
2. `run(args: Vec<u8>, metadata, using)` — protobuf エンコードされた引数で非同期実行し、結果を protobuf で返却する
3. `set_cancellation_token(token)` — 実行前にホストからキャンセルトークンを受け取る

このリポジトリのプラグインは非ストリーミング runner として動作する。`run_stream` は未対応エラーを返す。

### 共通設定パターン: HTML 取得方法

browse-page / extract-content / listing-page-extractor は `oneof fetch_settings` で取得方法を選択する:

- **`HttpClientSettings`** — reqwest による HTTP 取得。JavaScript 描画不要な静的ページ向け
- **`WebdriverSettings`** — Selenium WebDriver 経由。JavaScript 描画が必要な動的ページ向け

## crawler-common

全プラグインが共有するインフラストラクチャ:

- **WebDriverManager** — WebDriver セッションプーリング・ライフサイクル管理
- **HttpClient** — reqwest ラッパー
- **HtmlProcessor** — CSS セレクタ / 簡易 XPath によるHTML要素抽出
- **ContentProcessor** — ExtractionType 別のコンテンツ変換（Markdown, Readability 等）
- **ReadabilityService** — Readability ベースのコンテンツ抽出、robots.txt チェック
- **FeedClientManager** — フィード取得用 HTTP クライアント
- **SelectorType** — セレクタ型のプラグイン間統一定義

## ライセンス

MIT（[LICENSE](LICENSE) を参照）
