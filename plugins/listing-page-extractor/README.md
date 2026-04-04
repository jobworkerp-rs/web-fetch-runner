# WebListingPageExtractor Plugin

A plugin that extracts items from web listing pages (news article lists, search results, etc.) based on configurable selector rules. Supports pagination and link-based deduplication.

[日本語版 README](README_ja.md)

## Overview

| Item | Value |
|------|-------|
| Plugin Name | `WebListingPageExtractor` |
| Package Name | `listing-page-extractor` |
| Fetch Method | HTTP (reqwest + scraper) / WebDriver (Selenium) selectable |
| Pagination | Supported (configurable max_pages and delay_ms) |
| Deduplication | In-memory deduplication based on link URL |

## Input / Output

### Input (args.proto)

```protobuf
message Args {
  string url = 1;                          // Listing page URL (required)
  optional SelectorRule selector_rule = 2; // Selector rules (optional; Settings takes priority)
}
```

### Settings (settings.proto)

```protobuf
message Settings {
  optional SelectorRule selector_rule = 1; // Selector rules (optional; can also be passed via Args)
  optional int32 max_pages = 2;    // Max pages to crawl (default: 10)
  optional int32 delay_ms = 3;     // Delay between pages in ms (default: 1000)
  map<string, string> headers = 4; // Custom HTTP headers
  oneof fetch_settings {
    HttpClientSettings client_settings = 5;
    WebdriverSettings webdriver_settings = 6;
  }
  message SelectorRule {
    // Required: item container, title, and link selectors
    string item_container_selector = 1;
    string title_selector = 3;
    string link_selector = 5;
    // Optional: description, author, datetime, category, thumbnail, pagination
    optional string description_selector = 7;
    optional string author_selector = 9;
    optional string datetime_selector = 11;
    optional string datetime_attribute = 13;
    optional string datetime_regex = 14;
    optional string category_selector = 15;
    optional string thumbnail_selector = 17;
    optional string pagination_selector = 19;
    // Each selector has an accompanying SelectorType field
  }
}

enum SelectorType { NONE=0; ID=1; CLASS_NAME=2; CSS=3; XPATH=4; NAME=5; TAG=6; LINK_TEXT=7; }
```

### Output (result.proto)

```protobuf
message Result {
  repeated ListingItemData items = 1;  // Extracted items (deduplicated)
  int32 pages_crawled = 2;
  int64 processing_time_ms = 3;
  repeated string crawled_urls = 4;
}

message ListingItemData {
  string title = 1;
  string link = 2;                          // Deduplication key (absolute URL)
  optional string description = 3;
  optional string author = 4;
  optional string thumbnail_url = 5;
  optional int64 published_timestamp = 6;
  optional string published_raw = 7;
  repeated string categories = 8;
  string source_url = 9;                    // Page URL where this item was found
}
```

## Processing Flow

```
URL → Fetch HTML (HTTP or WebDriver)
  → Find container elements via item_container_selector
  → Extract title, link, description, etc. from each container
  → Resolve relative URLs to absolute URLs
  → Deduplicate by link
  → Get next page URL via pagination_selector
  → Repeat up to max_pages (with delay_ms interval)
  → Return Result
```

## HTTP vs WebDriver Mode

| Feature | HTTP Mode | WebDriver Mode |
|---------|-----------|----------------|
| Selector extraction | scraper crate (CSS selectors) | WebDriver DOM API |
| JavaScript rendering | Not supported | Supported |
| XPath | Basic patterns only (CSS conversion) | Full support |
| Performance | Fast | Slower |

CSS selectors are recommended for HTTP mode. XPath is only supported for basic patterns like `//div[@class='foo']` via simplified CSS conversion.

## Testing

```bash
# Unit tests
cargo test -p listing-page-extractor

# HTTP integration tests (network required)
cargo test -p listing-page-extractor -- --ignored test_http test_plugin_e2e

# WebDriver integration tests (WebDriver at localhost:4444 required)
cargo test -p listing-page-extractor -- --ignored test_webdriver
```
