use browse_page::browse::PageBrowser;
use browse_page::protobuf::{
    browse_page_args::ExtractionType as ProtoExtractionType, BrowsePageArgs, BrowsePageResult,
    BrowsePageSettings,
};
use browse_page::WebPageBrowserPlugin;
use crawler_common::web::ExtractionType;
use jobworkerp_plugin_abi::PluginV2;
use prost::Message;
use std::collections::HashMap;

#[test]
fn test_plugin_v2_method_schema_bytes() {
    let plugin = WebPageBrowserPlugin::new();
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

#[test]
fn test_plugin_v2_empty_url_error() {
    let mut plugin = WebPageBrowserPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let result = rt.block_on(async {
        plugin
            .load(
                BrowsePageSettings {
                    fetch_settings: None,
                }
                .encode_to_vec(),
            )
            .await
            .unwrap();

        let args = BrowsePageArgs {
            url: String::new(),
            with_screenshot: None,
            timeout: 30,
            extraction: ProtoExtractionType::Markdown as i32,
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
    assert!(result.is_err(), "empty URL should produce error");
}

// --- HTTP mode tests (no WebDriver required) ---

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_mode_none_extraction() {
    let browser = PageBrowser::new_http(Some("TestAgent/1.0"), Some(30)).unwrap();
    let result = browser
        .browse_page("https://httpbin.org/html", ExtractionType::None, false)
        .await
        .unwrap();

    assert!(!result.title.is_empty(), "title should not be empty");
    assert!(!result.body.is_empty(), "body should not be empty");
    assert!(result.screenshot.is_none());
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_mode_markdown_extraction() {
    let browser = PageBrowser::new_http(Some("TestAgent/1.0"), Some(30)).unwrap();
    let result = browser
        .browse_page("https://httpbin.org/html", ExtractionType::Markdown, false)
        .await
        .unwrap();

    assert!(!result.body.is_empty(), "markdown body should not be empty");
    // Markdown output typically contains # headers or ** bold
    println!(
        "Markdown body (first 500 chars): {}",
        &result.body[..result.body.len().min(500)]
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_mode_readability_extraction() {
    let browser = PageBrowser::new_http(Some("TestAgent/1.0"), Some(30)).unwrap();

    for extraction_type in [
        ExtractionType::TextWithReadability,
        ExtractionType::MdWithReadability,
        ExtractionType::HtmlWithReadability,
    ] {
        let result = browser
            .browse_page("https://httpbin.org/html", extraction_type, false)
            .await
            .unwrap();
        assert!(
            !result.body.is_empty(),
            "body should not be empty for {:?}",
            extraction_type
        );
    }
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_mode_screenshot_error() {
    let browser = PageBrowser::new_http(Some("TestAgent/1.0"), Some(30)).unwrap();
    let result = browser
        .browse_page("https://httpbin.org/html", ExtractionType::None, true)
        .await;

    assert!(
        result.is_err(),
        "screenshot in HTTP mode should return error"
    );
}

// --- Plugin E2E test (HTTP mode, no WebDriver) ---

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_http_mode() {
    let mut plugin = WebPageBrowserPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = BrowsePageSettings {
            fetch_settings: Some(
                browse_page::protobuf::browse_page_settings::FetchSettings::ClientSettings(
                    browse_page::protobuf::browse_page_settings::HttpClientSettings {
                        user_agent: Some("E2ETestAgent/1.0".to_string()),
                        timeout_seconds: Some(30),
                    },
                ),
            ),
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = BrowsePageArgs {
            url: "https://httpbin.org/html".to_string(),
            with_screenshot: None,
            timeout: 30,
            extraction: ProtoExtractionType::Markdown as i32,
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
    let decoded = BrowsePageResult::decode(result_bytes.as_slice()).unwrap();

    assert!(!decoded.title.is_empty());
    assert!(!decoded.body.is_empty());
    assert!(decoded.screenshot.is_none());
    println!(
        "E2E browse: title='{}', body length={}",
        decoded.title,
        decoded.body.len()
    );
}

// --- WebDriver mode tests (requires WebDriver at localhost:4444) ---

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_mode_extraction() {
    let config = net_utils::net::webdriver::WebDriverConfig {
        url: Some("http://localhost:4444".to_string()),
        pool_max_size: 1,
        ..Default::default()
    };
    let browser = PageBrowser::new_webdriver(config).await.unwrap();
    let result = browser
        .browse_page("https://httpbin.org/html", ExtractionType::Markdown, false)
        .await
        .unwrap();

    assert!(!result.title.is_empty());
    assert!(!result.body.is_empty());
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_mode_screenshot() {
    let config = net_utils::net::webdriver::WebDriverConfig {
        url: Some("http://localhost:4444".to_string()),
        pool_max_size: 1,
        ..Default::default()
    };
    let browser = PageBrowser::new_webdriver(config).await.unwrap();
    let result = browser
        .browse_page("https://httpbin.org/html", ExtractionType::None, true)
        .await
        .unwrap();

    assert!(
        result.screenshot.is_some(),
        "screenshot should be present in WebDriver mode"
    );
    let screenshot = result.screenshot.unwrap();
    assert!(
        !screenshot.is_empty(),
        "screenshot data should not be empty"
    );
}
