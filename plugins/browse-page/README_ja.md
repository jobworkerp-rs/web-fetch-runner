# WebPageBrowser プラグイン


[English README](README.md)
Web ページを閲覧し、指定形式でコンテンツを抽出するプラグイン。オプションでスクリーンショット取得にも対応。

## 概要

| 項目 | 値 |
|------|-----|
| プラグイン名 | `WebPageBrowser` |
| パッケージ名 | `browse-page` |
| 取得方法 | HTTP（reqwest）/ WebDriver（Selenium）選択 |
| スクリーンショット | WebDriver モードのみ対応 |

## 入出力

### 入力 (args.proto)

```protobuf
message BrowsePageArgs {
  string url = 1;                    // 対象 URL（必須）
  optional bool with_screenshot = 2; // スクリーンショット取得（WebDriver モードのみ）
  int32 timeout = 3;                 // タイムアウト秒（デフォルト: 30）
  ExtractionType extraction = 5;     // コンテンツ抽出方式
}

enum ExtractionType {
  NONE = 0;                  // 生 HTML
  TEXT_WITH_READABILITY = 1; // Readability → テキスト
  HTML_WITH_READABILITY = 2; // Readability → クリーン HTML
  MD_WITH_READABILITY = 3;   // Readability → Markdown
  MARKDOWN = 4;              // HTML → Markdown
}
```

### 設定 (settings.proto)

```protobuf
message BrowsePageSettings {
  oneof fetch_settings {
    HttpClientSettings client_settings = 1;    // 静的ページ向け
    WebdriverSettings webdriver_settings = 2;  // 動的ページ向け
  }
  optional bool check_robots_txt = 3; // 取得前に robots.txt をチェックする（デフォルト: false）
}
```

### 出力 (result.proto)

```protobuf
message BrowsePageResult {
  string url = 1;
  string title = 2;
  string body = 3;               // ExtractionType に応じた形式。テキストと Markdown では、Readability が本文を見つけられなければ空
  optional string screenshot = 4; // Base64 エンコード PNG
}
```

## 処理フロー

```
URL → robots.txt チェック（check_robots_txt=true の場合）→ HTML 取得 (HTTP or WebDriver)
  → ContentProcessor で抽出 (ExtractionType に応じた変換)
  → スクリーンショット取得 (WebDriver + with_screenshot=true の場合)
  → BrowsePageResult 返却
```

## HTTP / WebDriver モードの違い

| 機能 | HTTP モード | WebDriver モード |
|------|------------|----------------|
| JavaScript 描画 | 非対応 | 対応 |
| スクリーンショット | 非対応（エラー） | 対応 |
| コンテンツ抽出 | 全 ExtractionType 対応 | 全 ExtractionType 対応 |
| パフォーマンス | 高速 | やや遅い |

## テスト

```bash
# 単体テスト
cargo test -p browse-page

# HTTP 結合テスト（ネットワーク必要、WebDriver 不要）
cargo test -p browse-page -- --ignored test_http test_plugin_e2e

# WebDriver 結合テスト（localhost:4444 で WebDriver 必要）
cargo test -p browse-page -- --ignored test_webdriver
```
