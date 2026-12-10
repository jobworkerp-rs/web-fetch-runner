use browse_page::browse::PageBrowser;
use browse_page::protobuf::{
    browse_page_args::ExtractionType as ProtoExtractionType, BrowsePageArgs, BrowsePageResult,
    BrowsePageSettings,
};
use browse_page::WebPageBrowserPlugin;
use crawler_common::testing::{start_test_server, DISALLOW_ALL_ROBOTS_TXT};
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
                    check_robots_txt: None,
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
            check_robots_txt: None,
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

// --- robots.txt check setting (local server, no external network) ---

/// Load the plugin with `settings` and run it against `url`.
fn run_plugin(settings: BrowsePageSettings, url: &str) -> Result<Vec<u8>, String> {
    let mut plugin = WebPageBrowserPlugin::new();
    // The plugin runs work on its own runtime; this one only awaits the results.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        plugin.load(settings.encode_to_vec()).await?;
        let args = BrowsePageArgs {
            url: url.to_string(),
            with_screenshot: None,
            timeout: 30,
            extraction: ProtoExtractionType::None as i32,
        };
        plugin
            .run(
                args.encode_to_vec(),
                HashMap::new(),
                Some("run".to_string()),
            )
            .await
            .0
    })
}

fn assert_browsed(result: Result<Vec<u8>, String>, url: &str) {
    let bytes = result.expect("browse should succeed");
    let decoded = BrowsePageResult::decode(bytes.as_slice()).unwrap();
    assert_eq!(decoded.url, url);
    assert!(!decoded.body.is_empty(), "body should not be empty");
}

#[test]
fn test_robots_txt_check_enabled_rejects_disallowed_url() {
    let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));
    let settings = BrowsePageSettings {
        check_robots_txt: Some(true),
        ..Default::default()
    };

    let err = run_plugin(settings, &url).expect_err("robots.txt should deny access");
    assert!(err.contains("robots.txt"), "unexpected error: {err}");
}

#[test]
fn test_robots_txt_check_is_disabled_by_default() {
    let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));

    assert_browsed(run_plugin(BrowsePageSettings::default(), &url), &url);
    assert_browsed(
        run_plugin(
            BrowsePageSettings {
                check_robots_txt: Some(false),
                ..Default::default()
            },
            &url,
        ),
        &url,
    );
}

#[test]
fn test_settings_schema_check_robots_txt_is_optional() {
    let plugin = WebPageBrowserPlugin::new();
    let schema: serde_json::Value =
        serde_json::from_str(&plugin.settings_schema()).expect("valid JSON schema");

    assert!(
        schema["properties"]["check_robots_txt"].is_object(),
        "check_robots_txt should exist in schema properties: {schema}"
    );
    if let Some(required) = schema["required"].as_array() {
        assert!(
            !required
                .iter()
                .any(|v| v.as_str() == Some("check_robots_txt")),
            "check_robots_txt must not be required in settings_schema: {schema}"
        );
    }
}

#[test]
fn test_settings_json_deserialize_omitted_check_robots_txt() {
    let empty: BrowsePageSettings = serde_json::from_str("{}")
        .expect("settings JSON without check_robots_txt should deserialize");
    assert_eq!(empty.check_robots_txt, None);

    let enabled: BrowsePageSettings =
        serde_json::from_str(r#"{"check_robots_txt": true}"#).unwrap();
    assert_eq!(enabled.check_robots_txt, Some(true));

    let disabled: BrowsePageSettings =
        serde_json::from_str(r#"{"check_robots_txt": false}"#).unwrap();
    assert_eq!(disabled.check_robots_txt, Some(false));
}
