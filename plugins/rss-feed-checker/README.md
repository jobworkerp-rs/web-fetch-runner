# RssFeedFetcher Plugin

A plugin that fetches and parses RSS / Atom / JSON Feed, returning structured data.

[日本語版 README](README_ja.md)

## Overview

| Item | Value |
|------|-------|
| Plugin Name | `RssFeedFetcher` |
| Package Name | `rss-feed-checker` |
| Supported Formats | RSS 2.0, RSS 1.0, RSS 0.x, Atom, JSON Feed |
| Parser | [feed-rs](https://crates.io/crates/feed-rs) v2.3 (auto format detection) |
| WebDriver | Not required (HTTP only) |

## Input / Output

### Input (args.proto)

```protobuf
message RssCheckerArgs {
  string rss_url = 1;  // Feed URL (required)
}
```

### Settings (settings.proto)

```protobuf
message RssCheckerSettings {
  optional uint32 request_timeout = 1;  // HTTP timeout in seconds (default: 30)
  optional string user_agent = 2;       // User-Agent header
}
```

### Output (result.proto)

```protobuf
message RssCheckerResult {
  FeedData feed = 1;              // Feed metadata
  repeated EntryData entries = 2; // Entry list
  string feed_type = 3;           // Detected format ("RSS2", "Atom", "JSON", etc.)
}
```

Key fields:

- **FeedData** — id, title, description, language, logo/icon URL, ttl, updated/published timestamps, links, authors, categories
- **EntryData** — id, title, summary, content (body), links, authors, categories, published/updated timestamps, media (enclosures), source, language
- **LinkData** — href, rel, media_type, title, length
- **MediaData** — url, content_type, length, title (for podcast enclosures, etc.)

## Processing Flow

```
rss_url → HTTP GET → feed-rs parse → FeedData + Vec<EntryData> → protobuf response
```

Datetime parsing is handled automatically by feed-rs; no manual parsing is needed.

## Testing

```bash
# Unit tests
cargo test -p rss-feed-checker

# Integration tests (network required)
cargo test -p rss-feed-checker -- --ignored
```

Integration test targets:
- RSS 2.0 feed (Digital Agency of Japan news)
- Atom feed (GitHub Releases)
- Podcast RSS (NHK Radio News — with enclosure/media)
- Error handling for non-existent URLs
- Plugin E2E (load → run via protobuf byte round-trip)
