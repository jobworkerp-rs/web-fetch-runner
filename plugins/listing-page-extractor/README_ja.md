# WebListingPageExtractor プラグイン


[English README](README.md)
Web の一覧ページ（ニュース記事リスト、検索結果等）から、設定可能なセレクタルールに基づいてアイテムを抽出するプラグイン。ページネーション追従と link ベースの重複排除に対応。

## 概要

| 項目 | 値 |
|------|-----|
| プラグイン名 | `WebListingPageExtractor` |
| パッケージ名 | `listing-page-extractor` |
| 取得方法 | HTTP（reqwest + scraper）/ WebDriver（Selenium）選択 |
| ページネーション | 対応（max_pages で上限設定、delay_ms でリクエスト間隔） |
| 重複排除 | link URL ベースのメモリ内重複排除 |

## 入出力

### 入力 (args.proto)

```protobuf
message Args {
  string url = 1;                          // 一覧ページ URL（必須）
  optional SelectorRule selector_rule = 2; // セレクタルール（省略可、Settings の値を優先）
}
```

### 設定 (settings.proto)

```protobuf
message Settings {
  optional SelectorRule selector_rule = 1; // セレクタルール（省略可、Args でも指定可能）
  optional int32 max_pages = 2;    // 最大ページ数（デフォルト: 10）
  optional int32 delay_ms = 3;     // ページ間遅延ミリ秒（デフォルト: 1000）
  map<string, string> headers = 4; // カスタム HTTP ヘッダ
  oneof fetch_settings {
    HttpClientSettings client_settings = 5;
    WebdriverSettings webdriver_settings = 6;
  }
  message SelectorRule {
    // 必須: アイテムコンテナ、タイトル、リンク
    string item_container_selector = 1;
    string title_selector = 3;
    string link_selector = 5;
    // 任意: 説明、著者、日時、カテゴリ、サムネイル、ページネーション
    optional string description_selector = 7;
    optional string author_selector = 9;
    optional string datetime_selector = 11;
    optional string datetime_attribute = 13;
    optional string datetime_regex = 14;
    optional string category_selector = 15;
    optional string thumbnail_selector = 17;
    optional string pagination_selector = 19;
    // 各セレクタに SelectorType を指定
  }
}

enum SelectorType { NONE=0; ID=1; CLASS_NAME=2; CSS=3; XPATH=4; NAME=5; TAG=6; LINK_TEXT=7; }
```

### 出力 (result.proto)

```protobuf
message Result {
  repeated ListingItemData items = 1;  // 抽出アイテム（重複排除済み）
  int32 pages_crawled = 2;
  int64 processing_time_ms = 3;
  repeated string crawled_urls = 4;
}

message ListingItemData {
  string title = 1;
  string link = 2;                          // 重複排除キー（絶対 URL）
  optional string description = 3;
  optional string author = 4;
  optional string thumbnail_url = 5;
  optional int64 published_timestamp = 6;
  optional string published_raw = 7;
  repeated string categories = 8;
  string source_url = 9;                    // アイテムが検出されたページ URL
}
```

## 処理フロー

```
URL → HTML 取得 (HTTP or WebDriver)
  → item_container_selector でコンテナ要素群を取得
  → 各コンテナから title, link, description 等を抽出
  → 相対 URL を絶対 URL に変換
  → link ベースで重複排除
  → pagination_selector で次ページ URL 取得
  → max_pages まで繰り返し（delay_ms 間隔）
  → Result 返却
```

## HTTP / WebDriver モードの違い

| 機能 | HTTP モード | WebDriver モード |
|------|------------|----------------|
| セレクタ抽出 | scraper crate（CSS セレクタ） | WebDriver DOM API |
| JavaScript 描画 | 非対応 | 対応 |
| XPath | 基本パターンのみ（CSS 変換） | 完全対応 |
| パフォーマンス | 高速 | やや遅い |

HTTP モードでは CSS セレクタの使用を推奨。XPath は `//div[@class='foo']` 等の基本パターンのみ簡易的に CSS に変換して処理する。

## テスト

```bash
# 単体テスト
cargo test -p listing-page-extractor

# HTTP 結合テスト（ネットワーク必要）
cargo test -p listing-page-extractor -- --ignored test_http test_plugin_e2e

# WebDriver 結合テスト（localhost:4444 で WebDriver 必要）
cargo test -p listing-page-extractor -- --ignored test_webdriver
```
