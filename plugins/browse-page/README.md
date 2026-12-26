# WebPageBrowser Plugin

A plugin that browses web pages and extracts content in a specified format. Optionally supports screenshot capture.

[日本語版 README](README_ja.md)

## Overview

| Item | Value |
|------|-------|
| Plugin Name | `WebPageBrowser` |
| Package Name | `browse-page` |
| Fetch Method | HTTP (reqwest) / WebDriver (Selenium) selectable |
| Screenshots | WebDriver mode only |

## Input / Output

### Input (args.proto)

```protobuf
message BrowsePageArgs {
  string url = 1;                    // Target URL (required)
  optional bool with_screenshot = 2; // Capture screenshot (WebDriver mode only)
  int32 timeout = 3;                 // Timeout in seconds (default: 30)
  ExtractionType extraction = 5;     // Content extraction method
}

enum ExtractionType {
  NONE = 0;                  // Raw HTML
  TEXT_WITH_READABILITY = 1; // Readability → text
  HTML_WITH_READABILITY = 2; // Readability → clean HTML
  MD_WITH_READABILITY = 3;   // Readability → Markdown
  MARKDOWN = 4;              // HTML → Markdown
}
```

### Settings (settings.proto)

```protobuf
message BrowsePageSettings {
  oneof fetch_settings {
    HttpClientSettings client_settings = 1;    // For static pages
    WebdriverSettings webdriver_settings = 2;  // For dynamic pages
  }
  optional bool check_robots_txt = 3; // Check robots.txt before fetching (default: false)
}
```

### Output (result.proto)

```protobuf
message BrowsePageResult {
  string url = 1;
  string title = 2;
  string body = 3;               // Format depends on ExtractionType; empty if Readability finds no content (text/Markdown)
  optional string screenshot = 4; // Base64-encoded PNG
}
```

## Processing Flow

```
URL → robots.txt check (if check_robots_txt=true) → Fetch HTML (HTTP or WebDriver)
  → ContentProcessor extraction (conversion per ExtractionType)
  → Screenshot capture (if WebDriver + with_screenshot=true)
  → Return BrowsePageResult
```

## HTTP vs WebDriver Mode

| Feature | HTTP Mode | WebDriver Mode |
|---------|-----------|----------------|
| JavaScript rendering | Not supported | Supported |
| Screenshots | Not supported (returns error) | Supported |
| Content extraction | All ExtractionTypes | All ExtractionTypes |
| Performance | Fast | Slower |

## Testing

```bash
# Unit tests
cargo test -p browse-page

# HTTP integration tests (network required, no WebDriver needed)
cargo test -p browse-page -- --ignored test_http test_plugin_e2e

# WebDriver integration tests (WebDriver at localhost:4444 required)
cargo test -p browse-page -- --ignored test_webdriver
```
