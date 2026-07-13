use jobworkerp_plugin_abi::PluginV2;
use listing_page_extractor::protobuf::{
    args::SelectorRule as ArgsSelectorRule,
    args::SelectorType as ArgsSelectorType,
    settings::{HttpClientSettings, SelectorRule, SelectorType},
    Args, Settings,
};
use listing_page_extractor::scraper::ListingPageScraper;
use listing_page_extractor::WebListingPageExtractorPlugin;
use prost::Message;
use std::collections::HashMap;

#[test]
fn test_plugin_v2_method_schema_bytes() {
    let plugin = WebListingPageExtractorPlugin::new();
    let schemas = plugin.method_proto_map();
    let schema = jobworkerp_client::jobworkerp::data::MethodSchema::decode(
        schemas.get("run").expect("run schema").as_slice(),
    )
    .unwrap();

    assert!(!schema.args_proto.is_empty());
    assert!(!schema.result_proto.is_empty());
    assert_eq!(
        schema.output_type,
        jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32
    );
}

fn make_test_selector_rule() -> SelectorRule {
    SelectorRule {
        item_container_selector: "div".to_string(),
        item_container_selector_type: SelectorType::Css as i32,
        title_selector: "a".to_string(),
        title_selector_type: SelectorType::Css as i32,
        link_selector: "a".to_string(),
        link_selector_type: SelectorType::Css as i32,
        ..Default::default()
    }
}

fn make_test_args_selector_rule() -> ArgsSelectorRule {
    ArgsSelectorRule {
        item_container_selector: "div".to_string(),
        item_container_selector_type: ArgsSelectorType::Css as i32,
        title_selector: "a".to_string(),
        title_selector_type: ArgsSelectorType::Css as i32,
        link_selector: "a".to_string(),
        link_selector_type: ArgsSelectorType::Css as i32,
        ..Default::default()
    }
}

// --- HTTP mode tests (no WebDriver required) ---

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_scrape_example_org() {
    command_utils::util::tracing::tracing_init_test(tracing::Level::DEBUG);
    let settings = Settings {
        selector_rule: Some(make_test_selector_rule()),
        max_pages: Some(1),
        delay_ms: Some(0),
        headers: HashMap::new(),
        fetch_settings: Some(
            listing_page_extractor::protobuf::settings::FetchSettings::ClientSettings(
                HttpClientSettings {
                    user_agent: Some("TestAgent/1.0".to_string()),
                    timeout_seconds: Some(30),
                },
            ),
        ),
    };

    let scraper = ListingPageScraper::new_http(&settings).unwrap();
    let rule = settings.selector_rule.as_ref().unwrap();
    let result = scraper
        .scrape("https://httpbin.org/html", rule)
        .await
        .unwrap();

    assert!(result.pages_crawled >= 1, "should crawl at least 1 page");
    assert!(!result.crawled_urls.is_empty());
    assert_eq!(result.crawled_urls[0], "https://httpbin.org/html");
    println!(
        "Scraped {} items from {} pages in {}ms",
        result.items.len(),
        result.pages_crawled,
        result.processing_time_ms
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_scrape_httpbin_links() {
    let rule = SelectorRule {
        item_container_selector: "a".to_string(),
        item_container_selector_type: SelectorType::Css as i32,
        title_selector: "a".to_string(),
        title_selector_type: SelectorType::Css as i32,
        link_selector: "a".to_string(),
        link_selector_type: SelectorType::Css as i32,
        ..Default::default()
    };
    let settings = Settings {
        selector_rule: Some(rule.clone()),
        max_pages: Some(1),
        delay_ms: Some(0),
        headers: HashMap::new(),
        fetch_settings: Some(
            listing_page_extractor::protobuf::settings::FetchSettings::ClientSettings(
                HttpClientSettings {
                    user_agent: Some("TestAgent/1.0".to_string()),
                    timeout_seconds: Some(30),
                },
            ),
        ),
    };

    let scraper = ListingPageScraper::new_http(&settings).unwrap();
    let result = scraper
        .scrape("https://httpbin.org/links/10/0", &rule)
        .await
        .unwrap();

    assert!(result.pages_crawled >= 1);
    println!("Scraped {} items, deduped by link", result.items.len());
    let links: Vec<&str> = result.items.iter().map(|i| i.link.as_str()).collect();
    let unique: std::collections::HashSet<&str> = links.iter().copied().collect();
    assert_eq!(
        links.len(),
        unique.len(),
        "all links should be unique (deduplication)"
    );
}

// --- Plugin E2E test (HTTP mode) ---

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_http() {
    let mut plugin = WebListingPageExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = Settings {
            selector_rule: Some(make_test_selector_rule()),
            max_pages: Some(1),
            delay_ms: Some(0),
            headers: HashMap::new(),
            fetch_settings: Some(
                listing_page_extractor::protobuf::settings::FetchSettings::ClientSettings(
                    HttpClientSettings {
                        user_agent: Some("E2ETestAgent/1.0".to_string()),
                        timeout_seconds: Some(30),
                    },
                ),
            ),
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = Args {
            url: "https://httpbin.org/html".to_string(),
            selector_rule: None,
        };
        plugin
            .run(
                args.encode_to_vec(),
                HashMap::new(),
                Some("run".to_string()),
            )
            .await
            .0
    });
    let result_bytes = result.unwrap();
    let decoded =
        listing_page_extractor::protobuf::Result::decode(result_bytes.as_slice()).unwrap();

    assert!(decoded.pages_crawled >= 1);
    assert!(!decoded.crawled_urls.is_empty());
    println!(
        "E2E listing scrape: {} items, {} pages, {}ms",
        decoded.items.len(),
        decoded.pages_crawled,
        decoded.processing_time_ms
    );
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_args_selector_rule() {
    // Settings without selector_rule, args with selector_rule -> args used
    let mut plugin = WebListingPageExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = Settings {
            selector_rule: None,
            max_pages: Some(1),
            delay_ms: Some(0),
            headers: HashMap::new(),
            fetch_settings: Some(
                listing_page_extractor::protobuf::settings::FetchSettings::ClientSettings(
                    HttpClientSettings {
                        user_agent: Some("E2ETestAgent/1.0".to_string()),
                        timeout_seconds: Some(30),
                    },
                ),
            ),
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = Args {
            url: "https://httpbin.org/html".to_string(),
            selector_rule: Some(make_test_args_selector_rule()),
        };
        plugin
            .run(
                args.encode_to_vec(),
                HashMap::new(),
                Some("run".to_string()),
            )
            .await
            .0
    });
    let result_bytes = result.unwrap();
    let decoded =
        listing_page_extractor::protobuf::Result::decode(result_bytes.as_slice()).unwrap();

    assert!(decoded.pages_crawled >= 1);
}

// --- WebDriver mode tests (requires WebDriver at localhost:4444) ---

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_scrape_page() {
    let rule = SelectorRule {
        item_container_selector: "a".to_string(),
        item_container_selector_type: SelectorType::Css as i32,
        title_selector: "a".to_string(),
        title_selector_type: SelectorType::Css as i32,
        link_selector: "a".to_string(),
        link_selector_type: SelectorType::Css as i32,
        ..Default::default()
    };
    let settings = Settings {
        selector_rule: Some(rule.clone()),
        max_pages: Some(1),
        delay_ms: Some(0),
        headers: HashMap::new(),
        fetch_settings: Some(
            listing_page_extractor::protobuf::settings::FetchSettings::WebdriverSettings(
                listing_page_extractor::protobuf::settings::WebdriverSettings {
                    url: "http://localhost:4444".to_string(),
                    pool_max_size: Some(1),
                    ..Default::default()
                },
            ),
        ),
    };

    let scraper = ListingPageScraper::new_webdriver(&settings).await.unwrap();
    let result = scraper
        .scrape("https://httpbin.org/links/5/0", &rule)
        .await
        .unwrap();

    assert!(result.pages_crawled >= 1);
    println!(
        "WebDriver scrape: {} items from {} pages",
        result.items.len(),
        result.pages_crawled
    );
}
