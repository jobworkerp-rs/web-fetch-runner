# WebPageContentExtractor プラグイン


[English README](README.md)
Web ページから CSS/XPath セレクタを用いて構造化コンテンツ（タイトル、本文、日時、タグ、次ページの URL）を抽出するプラグイン。本文のセレクタが未設定の場合は Readability + Markdown で汎用抽出を行う。

## 概要

| 項目 | 値 |
|------|-----|
| プラグイン名 | `WebPageContentExtractor` |
| パッケージ名 | `extract-content` |
| 取得方法 | HTTP（reqwest）/ WebDriver（Selenium）選択 |
| 抽出戦略 | セレクタ指定 or Readability + Markdown フォールバック |

## 入出力

### 入力 (args.proto)

```protobuf
message ExtractContentArgs {
  string url = 1;                          // 対象 URL（必須）
  optional SelectorRule selector_rule = 2; // セレクタ設定（省略可、Settings の値を優先）
}
```

### 設定 (settings.proto)

```protobuf
message ExtractContentSettings {
  optional SelectorRule selector_rule = 1; // セレクタ設定（省略時: Readability、Args でも指定可能）
  oneof fetch_settings {
    HttpClientSettings client_settings = 2;
    WebdriverSettings webdriver_settings = 3;
  }
  optional bool check_robots_txt = 4; // 取得前に robots.txt をチェックする（デフォルト: false）
  message SelectorRule {
    string title_selector = 1;           // タイトル抽出セレクタ
    SelectorType title_selector_type = 2;
    string content_selector = 3;         // 本文抽出セレクタ（空の場合: Readability + Markdown）
    SelectorType content_selector_type = 4;
    optional string datetime_selector = 5;    // 日時抽出セレクタ
    optional string datetime_attribute = 7;    // 日時を属性値から取得する場合
    optional string datetime_regex = 8;        // 日時文字列のパース用正規表現
    optional string next_page_selector = 9;   // 次ページのリンク（URL を next_page_url で返す）
    optional string tags_selector = 11;       // タグ/カテゴリ抽出セレクタ
    // 各 optional セレクタに SelectorType フィールドあり（フィールド 6, 10, 12）
  }
}

enum SelectorType { NONE=0; ID=1; CLASS_NAME=2; CSS=3; XPATH=4; NAME=5; TAG=6; LINK_TEXT=7; }
```

### 出力 (result.proto)

```protobuf
message ExtractContentResult {
  string url = 1;
  string title = 2;
  string content = 3;      // content_selector 使用時: テキスト、それ以外: Markdown。本文が見つからない場合: 空
  int64 datetime = 4;       // Unix タイムスタンプ（未検出時: 現在時刻）
  repeated string tags = 5;
  optional string next_page_url = 6; // 次ページのリンクの絶対 URL（なければ未設定）
}
```

## 処理フロー

```
URL → robots.txt チェック（check_robots_txt=true の場合）→ HTML 取得 (HTTP or WebDriver)
  → 分岐:
    A. セレクタ指定時:
       → title_selector でタイトル抽出。空の場合は og:title > <title> > <h1> で推定
       → content_selector で本文抽出（テキスト）。空の場合は B と同じく Readability + Markdown
       → datetime_selector + attribute + regex で日時抽出
       → tags_selector でタグ抽出
       → next_page_selector の URL を next_page_url で返す（追従はしない）
    B. セレクタ未指定時（デフォルト）:
       → Readability でメインコンテンツ抽出
       → Markdown に変換
       → <title> > og:title > <h1> でタイトル推定
  → ExtractContentResult 返却
```

## セレクタルールについて

`selector_rule` は2つの方法で指定できる:
- **Settings**（`load()` 時）: 管理者設定のデフォルト。優先される。
- **Args**（`run()` 時）: 実行ごとのオーバーライド。Settings に `selector_rule` がない場合に使用。

どちらにも `selector_rule` がない場合、Readability + Markdown による自動抽出にフォールバックする。

`selector_rule` があり `content_selector` が空の場合は、本文だけを Readability + Markdown で抽出する。タイトル、日時、タグ、次ページのセレクタはそのまま使う。
`content_selector` を指定して一致する要素がない場合は、フォールバックせず `content` を空で返す。古くなったセレクタに気づけるようにするためである。

## 失敗の見分け方

| 状況 | 結果 |
|---|---|
| 本文が見つからない | 成功し、`content` が空 |
| WebDriver のセッションを確保できない | 失敗し、エラーの文言に `WebDriver pool error` を含む |
| ページを取得できないなど、それ以外の失敗 | 失敗し、上記とは異なる文言になる |

WebDriver モードでは、タイトル、日時、タグ、次ページのリンクの検索に失敗してもエラーにせず、見つからなかったものとして扱う。

WebDriver を使えないことはページの問題ではないため、ページごとに失敗を数える呼び出し元は、この失敗を除外できる。ホストはプラグインのエラーを文字列でしか渡さないので、呼び出し元が判定に使えるように `WebDriver pool error` の文言を変えずに保つ。

## テスト

```bash
# 単体テスト
cargo test -p extract-content

# HTTP 結合テスト（ネットワーク必要）
cargo test -p extract-content -- --ignored test_http test_plugin_e2e

# WebDriver 結合テスト（localhost:4444 で WebDriver 必要）
cargo test -p extract-content -- --ignored test_webdriver
```
