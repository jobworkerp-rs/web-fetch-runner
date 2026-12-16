# web-fetch-runner

Web content processing plugins for the [jobworkerp](https://github.com/jobworkerp-rs/jobworkerp-rs) job queue.

[日本語版 README](README_ja.md)

## Overview

Each plugin is compiled as a `cdylib` shared library and dynamically loaded by the jobworkerp runtime. Plugins perform **pure input→output transformations** — they fetch and process web content but do not write to databases or external services. The jobworkerp server handles persistence based on plugin output.

### Key Features

- **Protobuf I/O** — Settings, arguments, and results are all protobuf-encoded, enabling type-safe communication with the jobworkerp runtime
- **HTTP/WebDriver Selection** — Plugins that fetch web pages support both static (HTTP via reqwest) and JavaScript-rendered (Selenium WebDriver) pages, selectable via `oneof fetch_settings`

## Plugins

| Plugin | name() | Purpose |
|--------|--------|---------|
| [rss-feed-checker](plugins/rss-feed-checker/) | `RssFeedFetcher` | Fetch and parse RSS/Atom/JSON Feed |
| [browse-page](plugins/browse-page/) | `WebPageBrowser` | Browse web pages, extract content, take screenshots |
| [extract-content](plugins/extract-content/) | `WebPageContentExtractor` | Structured content extraction via CSS/XPath selectors |
| [listing-page-extractor](plugins/listing-page-extractor/) | `WebListingPageExtractor` | Extract items from listing pages with pagination support |

## Workspace Structure

```
web-fetch-runner/
├── crawler-common/          # Shared infrastructure (WebDriver, HTML processing, HTTP client, etc.)
├── plugins/
│   ├── rss-feed-checker/         # RssFeedFetcher plugin
│   ├── browse-page/         # WebPageBrowser plugin
│   ├── extract-content/     # WebPageContentExtractor plugin
│   └── listing-page-extractor/# WebListingPageExtractor plugin
└── .cargo/config.toml       # Linker settings (clang + mold)
```

## Build

### Prerequisites

- Rust 1.80+
- `protobuf-compiler` (protoc)
- `clang` + `mold` linker
- For WebDriver tests: ChromeDriver (via Docker, etc.)

### Commands

```bash
# Build all plugins
cargo build

# Release build
cargo build --release

# Build individual plugin
cargo build -p rss-feed-checker
cargo build -p browse-page
cargo build -p extract-content
cargo build -p listing-page-extractor
```

Build artifacts (`.so` files) are generated in `target/debug/` or `target/release/`.

## Testing

```bash
# Unit tests (no network required)
cargo test

# Integration tests (network required)
cargo test -- --ignored

# Individual plugin tests
cargo test -p rss-feed-checker
cargo test -p rss-feed-checker -- --ignored   # Includes integration tests against real sites
```

## Distribution

Each [GitHub Release](https://github.com/jobworkerp-rs/web-fetch-runner/releases) ships every plugin for each supported platform, compressed with xz, together with `THIRD-PARTY-LICENSES.txt` (the licenses of the statically linked Rust crates), the manifests for the [jobworkerp plugin registry](https://github.com/jobworkerp-rs/jobworkerp-plugin-registry) (`jobworkerp-plugin.<id>.json`) and `SHA256SUMS`.

| Plugin | Linux x86_64 | Linux aarch64 | macOS arm64 |
|---|---|---|---|
| rss-feed-checker | `rss_feed_checker-x86_64-linux.so.xz` | `rss_feed_checker-aarch64-linux.so.xz` | `rss_feed_checker-aarch64-darwin.dylib.xz` |
| listing-page-extractor | `listing_page_extractor-x86_64-linux.so.xz` | `listing_page_extractor-aarch64-linux.so.xz` | `listing_page_extractor-aarch64-darwin.dylib.xz` |
| browse-page | `browse_page-x86_64-linux.so.xz` | `browse_page-aarch64-linux.so.xz` | `browse_page-aarch64-darwin.dylib.xz` |
| extract-content | `extract_content-x86_64-linux.so.xz` | `extract_content-aarch64-linux.so.xz` | `extract_content-aarch64-darwin.dylib.xz` |

Requirements:

- Linux: glibc 2.39 or later (e.g. Ubuntu 24.04, Debian 13). The plugins link only the C runtime (glibc, libgcc) dynamically; TLS uses rustls, so OpenSSL is not needed.
- macOS: Apple Silicon, macOS 11.0 or later.

In the registry, each plugin is listed under the following id and runner name (the same name the plugin reports when loaded from `PLUGINS_RUNNER_DIR`). The definitions are in `plugin-variants/`.

| Plugin | Registry id | Runner name |
|---|---|---|
| rss-feed-checker | `rss-feed-fetcher` | `RssFeedFetcher` |
| listing-page-extractor | `web-listing-page-extractor` | `WebListingPageExtractor` |
| browse-page | `web-page-browser` | `WebPageBrowser` |
| extract-content | `web-page-content-extractor` | `WebPageContentExtractor` |

Asset names carry no version, so the latest release is always at a fixed URL:

```bash
curl -fsSLO https://github.com/jobworkerp-rs/web-fetch-runner/releases/latest/download/extract_content-x86_64-linux.so.xz
curl -fsSLO https://github.com/jobworkerp-rs/web-fetch-runner/releases/latest/download/SHA256SUMS
sha256sum -c --ignore-missing SHA256SUMS
# Optional: verify the build provenance
gh attestation verify extract_content-x86_64-linux.so.xz --repo jobworkerp-rs/web-fetch-runner
xz -d extract_content-x86_64-linux.so.xz
```

## Plugin Interface

Each plugin implements the `PluginV2` trait from `jobworkerp-plugin-abi` and is registered with `register_plugin_v2!`.

### FFI Entry Points

```rust
extern "C" fn load_multi_method_plugin_v2() -> PluginInstanceRaw
```

### Execution Flow

1. `load(settings: Vec<u8>)` — Initialize plugin asynchronously with protobuf-encoded settings on the plugin-owned Tokio runtime
2. `run(args: Vec<u8>, metadata, using)` — Execute asynchronously with protobuf-encoded arguments, return protobuf-encoded result
3. `set_cancellation_token(token)` — Receive the host-provided cancellation token before execution

The plugins are non-streaming runners. Their `run_stream` implementation returns an unsupported-streaming error.

### Common Settings Pattern: HTML Fetch Method

browse-page / extract-content / listing-page-extractor use `oneof fetch_settings` to select the fetch method:

- **`HttpClientSettings`** — HTTP fetch via reqwest. For static pages that don't require JavaScript rendering
- **`WebdriverSettings`** — Fetch via Selenium WebDriver. For dynamic pages that require JavaScript rendering

## crawler-common

Shared infrastructure used by all plugins:

- **WebDriverManager** — WebDriver session pooling and lifecycle management
- **HttpClient** — reqwest wrapper
- **HtmlProcessor** — HTML element extraction via CSS selectors / simplified XPath
- **ContentProcessor** — Content conversion per ExtractionType (Markdown, Readability, etc.)
- **ReadabilityService** — Readability-based content extraction, robots.txt checking
- **FeedClientManager** — HTTP client for feed fetching
- **SelectorType** — Unified selector type definition across plugins

## License

MIT (see [LICENSE](LICENSE)).
