# RssFeedFetcher プラグイン


[English README](README.md)
RSS / Atom / JSON Feed を取得・パースし、構造化データとして返却するプラグイン。

## 概要

| 項目 | 値 |
|------|-----|
| プラグイン名 | `RssFeedFetcher` |
| パッケージ名 | `rss-feed-checker` |
| 対応フォーマット | RSS 2.0, RSS 1.0, RSS 0.x, Atom, JSON Feed |
| パーサー | [feed-rs](https://crates.io/crates/feed-rs) v2.3（自動フォーマット検出） |
| WebDriver | 不要（HTTP のみ） |

## 入出力

### 入力 (args.proto)

```protobuf
message RssCheckerArgs {
  string rss_url = 1;  // フィード URL（必須）
}
```

### 設定 (settings.proto)

```protobuf
message RssCheckerSettings {
  optional uint32 request_timeout = 1;  // HTTP タイムアウト秒（デフォルト: 30）
  optional string user_agent = 2;       // User-Agent ヘッダ
}
```

### 出力 (result.proto)

```protobuf
message RssCheckerResult {
  FeedData feed = 1;            // フィードメタデータ
  repeated EntryData entries = 2; // エントリ一覧
  string feed_type = 3;          // 検出フォーマット ("RSS2", "Atom", "JSON" 等)
}
```

主なフィールド:

- **FeedData** — id, title, description, language, logo/icon URL, ttl, updated/published タイムスタンプ, links, authors, categories
- **EntryData** — id, title, summary, content (本文), links, authors, categories, published/updated タイムスタンプ, media (enclosure), source, language
- **LinkData** — href, rel, media_type, title, length
- **MediaData** — url, content_type, length, title（Podcast の enclosure 等）

## 処理フロー

```
rss_url → HTTP GET → feed-rs パース → FeedData + Vec<EntryData> → protobuf 返却
```

日時パースは feed-rs が自動的に行うため、手動パースは不要。

## テスト

```bash
# 単体テスト
cargo test -p rss-feed-checker

# 結合テスト（ネットワーク必要）
cargo test -p rss-feed-checker -- --ignored
```

結合テスト対象:
- RSS 2.0 フィード（デジタル庁ニュース）
- Atom フィード（GitHub Releases）
- Podcast RSS（NHK ラジオニュース — enclosure/media 付き）
- 存在しない URL のエラーハンドリング
- Plugin E2E（load → run の protobuf バイト列経由テスト）
