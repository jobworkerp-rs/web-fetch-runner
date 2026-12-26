# WebPageContentExtractor Plugin

A plugin that extracts structured content (title, body, datetime, tags, next page URL) from web pages using CSS/XPath selectors. Falls back to Readability + Markdown when no selector is configured for the body.

[日本語版 README](README_ja.md)

## Overview

| Item | Value |
|------|-------|
| Plugin Name | `WebPageContentExtractor` |
| Package Name | `extract-content` |
| Fetch Method | HTTP (reqwest) / WebDriver (Selenium) selectable |
| Extraction Strategy | Selector-based or Readability + Markdown fallback |

## Input / Output

### Input (args.proto)

```protobuf
message ExtractContentArgs {
  string url = 1;                          // Target URL (required)
  optional SelectorRule selector_rule = 2; // Selector config (optional; Settings takes priority)
}
```

### Settings (settings.proto)

```protobuf
message ExtractContentSettings {
  optional SelectorRule selector_rule = 1; // Selector config (omit for Readability; can also be passed via Args)
  oneof fetch_settings {
    HttpClientSettings client_settings = 2;
    WebdriverSettings webdriver_settings = 3;
  }
  optional bool check_robots_txt = 4; // Check robots.txt before fetching (default: false)
  message SelectorRule {
    string title_selector = 1;           // Title extraction selector
    SelectorType title_selector_type = 2;
    string content_selector = 3;         // Body content extraction selector (empty: Readability + Markdown)
    SelectorType content_selector_type = 4;
    optional string datetime_selector = 5;    // Datetime extraction selector
    optional string datetime_attribute = 7;    // Extract datetime from attribute value
    optional string datetime_regex = 8;        // Regex for parsing datetime string
    optional string next_page_selector = 9;   // Next page link, returned as next_page_url
    optional string tags_selector = 11;       // Tag/category extraction selector
    // Each optional selector has an accompanying SelectorType field (fields 6, 10, 12)
  }
}

enum SelectorType { NONE=0; ID=1; CLASS_NAME=2; CSS=3; XPATH=4; NAME=5; TAG=6; LINK_TEXT=7; }
```

### Output (result.proto)

```protobuf
message ExtractContentResult {
  string url = 1;
  string title = 2;
  string content = 3;      // Plain text when content_selector is used, Markdown otherwise; empty if no body was found
  int64 datetime = 4;       // Unix timestamp (current time if not found)
  repeated string tags = 5;
  optional string next_page_url = 6; // Absolute URL of the next page link (unset if none)
}
```

## Processing Flow

```
URL → robots.txt check (if check_robots_txt=true) → Fetch HTML (HTTP or WebDriver)
  → Branch:
    A. With selector_rule:
       → Extract title via title_selector; if empty, infer it from og:title > <title> > <h1>
       → Extract body via content_selector (plain text); if empty, use Readability + Markdown as in B
       → Extract datetime via datetime_selector + attribute + regex
       → Extract tags via tags_selector
       → Return the next_page_selector URL as next_page_url (not followed)
    B. Without selector_rule (default):
       → Extract main content with Readability
       → Convert to Markdown
       → Infer title from <title> > og:title > <h1>
  → Return ExtractContentResult
```

## Selector Rule Note

`selector_rule` can be provided in two ways:
- **Settings** (at `load()` time): Admin-configured default, takes priority.
- **Args** (at `run()` time): Per-run override, used when Settings has no `selector_rule`.

If neither provides a `selector_rule`, the plugin falls back to Readability + Markdown extraction.

If a `selector_rule` is given but its `content_selector` is empty, only the body is extracted with Readability + Markdown. The title, datetime, tags and next page selectors still apply.
A `content_selector` that is set but matches nothing does not fall back and returns an empty `content`, so that an outdated selector stays noticeable.

## Telling Failures Apart

| Situation | Result |
|---|---|
| No body was found | Succeeds with an empty `content` |
| No WebDriver session could be obtained | Fails with an error message that contains `WebDriver pool error` |
| Any other failure, such as a page that could not be fetched | Fails with a different error message |

In WebDriver mode, a failed lookup of the title, datetime, tags or next page link is not an error: the field is treated as not found.

An unavailable WebDriver says nothing about the page, so callers that count failures per page can leave it out. The host passes plugin errors on as text only, so `WebDriver pool error` is kept stable for callers to match.

## Testing

```bash
# Unit tests
cargo test -p extract-content

# HTTP integration tests (network required)
cargo test -p extract-content -- --ignored test_http test_plugin_e2e

# WebDriver integration tests (WebDriver at localhost:4444 required)
cargo test -p extract-content -- --ignored test_webdriver
```
