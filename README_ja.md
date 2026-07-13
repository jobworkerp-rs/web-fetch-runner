# web-page-plugin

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
web-page-plugin/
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

### Release 手順

1. `main` に release 対象の変更を反映する
2. GitHub Actions で `Release Plugins` を自動実行、または `workflow_dispatch` で手動実行する
3. workflow は `target/release/` 配下の各プラグイン共有ライブラリを圧縮し、タグ付き GitHub Release にアップロードする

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

MIT
