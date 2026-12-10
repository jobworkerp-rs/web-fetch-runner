use crawler_common::testing::{start_test_server, DISALLOW_ALL_ROBOTS_TXT};
use extract_content::extractor::ContentExtractor;
use extract_content::protobuf::{
    extract_content_args::SelectorRule as ArgsSelectorRule,
    extract_content_args::SelectorType as ArgsSelectorType,
    extract_content_settings::{FetchSettings, HttpClientSettings, SelectorRule, SelectorType},
    ExtractContentArgs, ExtractContentResult, ExtractContentSettings,
};
use extract_content::WebPageContentExtractorPlugin;
use jobworkerp_plugin_abi::PluginV2;
use prost::Message;
use std::collections::HashMap;

#[test]
fn test_plugin_v2_method_schema_bytes() {
    let plugin = WebPageContentExtractorPlugin::new();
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
    let mut plugin = WebPageContentExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let result = rt.block_on(async {
        plugin
            .load(
                ExtractContentSettings {
                    selector_rule: None,
                    fetch_settings: None,
                    check_robots_txt: None,
                }
                .encode_to_vec(),
            )
            .await
            .unwrap();

        let args = ExtractContentArgs {
            url: String::new(),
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
    assert!(result.is_err(), "empty URL should produce error");
}

// --- HTTP mode tests (no WebDriver required) ---

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_default_extraction() {
    let extractor = ContentExtractor::new_http(Some("TestAgent/1.0"), Some(30), None).unwrap();
    let result = extractor
        .extract_content("https://httpbin.org/html")
        .await
        .unwrap();

    assert!(!result.title.is_empty(), "title should not be empty");
    assert!(!result.content.is_empty(), "content should not be empty");
    assert_eq!(result.url, "https://httpbin.org/html");
    println!(
        "Default extraction: title='{}', content length={}",
        result.title,
        result.content.len()
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_css_selector_extraction() {
    let selector = SelectorRule {
        title_selector: "h1".to_string(),
        title_selector_type: SelectorType::Css as i32,
        content_selector: "div > p".to_string(),
        content_selector_type: SelectorType::Css as i32,
        ..Default::default()
    };
    let extractor =
        ContentExtractor::new_http(Some("TestAgent/1.0"), Some(30), Some(selector)).unwrap();
    let result = extractor
        .extract_content("https://httpbin.org/html")
        .await
        .unwrap();

    assert!(
        !result.title.is_empty(),
        "title should not be empty with CSS selector"
    );
    assert!(
        !result.content.is_empty(),
        "content should not be empty with CSS selector"
    );
    println!(
        "CSS selector extraction: title='{}', content length={}",
        result.title,
        result.content.len()
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_http_nonexistent_url() {
    let extractor = ContentExtractor::new_http(Some("TestAgent/1.0"), Some(10), None).unwrap();
    let result = extractor
        .extract_content("https://nonexistent-domain-12345.example")
        .await;

    assert!(result.is_err(), "nonexistent domain should produce error");
}

// --- Plugin E2E test (HTTP mode) ---

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_http_default() {
    let mut plugin = WebPageContentExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = ExtractContentSettings {
            selector_rule: None,
            fetch_settings: Some(FetchSettings::ClientSettings(HttpClientSettings {
                user_agent: Some("E2ETestAgent/1.0".to_string()),
                timeout_seconds: Some(30),
            })),
            check_robots_txt: None,
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = ExtractContentArgs {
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
    let decoded = ExtractContentResult::decode(result_bytes.as_slice()).unwrap();

    assert!(!decoded.title.is_empty());
    assert!(!decoded.content.is_empty());
    assert_eq!(decoded.url, "https://httpbin.org/html");
    println!(
        "E2E extract: title='{}', content length={}, tags={:?}",
        decoded.title,
        decoded.content.len(),
        decoded.tags
    );
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_http_with_selector() {
    let mut plugin = WebPageContentExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = ExtractContentSettings {
            selector_rule: Some(SelectorRule {
                title_selector: "h1".to_string(),
                title_selector_type: SelectorType::Css as i32,
                content_selector: "div > p".to_string(),
                content_selector_type: SelectorType::Css as i32,
                ..Default::default()
            }),
            fetch_settings: Some(FetchSettings::ClientSettings(HttpClientSettings {
                user_agent: Some("E2ETestAgent/1.0".to_string()),
                timeout_seconds: Some(30),
            })),
            check_robots_txt: None,
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = ExtractContentArgs {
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
    let decoded = ExtractContentResult::decode(result_bytes.as_slice()).unwrap();

    assert!(!decoded.title.is_empty());
    assert!(!decoded.content.is_empty());
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_args_selector_rule() {
    // Settings without selector_rule, args with selector_rule -> args used
    let mut plugin = WebPageContentExtractorPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let result = rt.block_on(async {
        let settings = ExtractContentSettings {
            selector_rule: None,
            fetch_settings: Some(FetchSettings::ClientSettings(HttpClientSettings {
                user_agent: Some("E2ETestAgent/1.0".to_string()),
                timeout_seconds: Some(30),
            })),
            check_robots_txt: None,
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = ExtractContentArgs {
            url: "https://httpbin.org/html".to_string(),
            selector_rule: Some(ArgsSelectorRule {
                title_selector: "h1".to_string(),
                title_selector_type: ArgsSelectorType::Css as i32,
                content_selector: "div > p".to_string(),
                content_selector_type: ArgsSelectorType::Css as i32,
                ..Default::default()
            }),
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
    let decoded = ExtractContentResult::decode(result_bytes.as_slice()).unwrap();

    assert!(!decoded.title.is_empty());
    assert!(!decoded.content.is_empty());
}

// --- WebDriver mode tests (requires WebDriver at localhost:4444) ---

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_default_extraction() {
    let wd_params = crawler_common::web::WebdriverSettingsParams {
        url: "http://localhost:4444",
        user_agent: None,
        page_load_timeout_sec: None,
        script_timeout_sec: None,
        pool_max_size: Some(1),
        pool_timeout_wait_sec: None,
        pool_timeout_create_sec: None,
        pool_timeout_recycle_sec: None,
    };
    let extractor = ContentExtractor::new_webdriver(&wd_params, None)
        .await
        .unwrap();
    let result = extractor
        .extract_content("https://httpbin.org/html")
        .await
        .unwrap();

    assert!(!result.title.is_empty());
    assert!(!result.content.is_empty());
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_css_selector_extraction() {
    let selector = SelectorRule {
        title_selector: "h1".to_string(),
        title_selector_type: SelectorType::Css as i32,
        content_selector: "body".to_string(),
        content_selector_type: SelectorType::Css as i32,
        ..Default::default()
    };
    let wd_params = crawler_common::web::WebdriverSettingsParams {
        url: "http://localhost:4444",
        user_agent: None,
        page_load_timeout_sec: None,
        script_timeout_sec: None,
        pool_max_size: Some(1),
        pool_timeout_wait_sec: None,
        pool_timeout_create_sec: None,
        pool_timeout_recycle_sec: None,
    };
    let extractor = ContentExtractor::new_webdriver(&wd_params, Some(selector))
        .await
        .unwrap();
    let result = extractor
        .extract_content("https://httpbin.org/html")
        .await
        .unwrap();

    assert!(!result.title.is_empty());
    assert!(!result.content.is_empty());
}

// --- robots.txt check setting (local server, no external network) ---

/// Load the plugin with `settings` and run it against `url`.
fn run_plugin(settings: ExtractContentSettings, url: &str) -> Result<Vec<u8>, String> {
    let mut plugin = WebPageContentExtractorPlugin::new();
    // The plugin runs work on its own runtime; this one only awaits the results.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        plugin.load(settings.encode_to_vec()).await?;
        let args = ExtractContentArgs {
            url: url.to_string(),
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
    })
}

fn assert_extracted(result: Result<Vec<u8>, String>, url: &str) {
    let bytes = result.expect("extraction should succeed");
    let decoded = ExtractContentResult::decode(bytes.as_slice()).unwrap();
    assert_eq!(decoded.url, url);
    assert!(!decoded.content.is_empty(), "content should not be empty");
}

#[test]
fn test_robots_txt_check_enabled_rejects_disallowed_url() {
    let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));
    let settings = ExtractContentSettings {
        check_robots_txt: Some(true),
        ..Default::default()
    };

    let err = run_plugin(settings, &url).expect_err("robots.txt should deny access");
    assert!(err.contains("robots.txt"), "unexpected error: {err}");
}

#[test]
fn test_robots_txt_check_is_disabled_by_default() {
    let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));

    assert_extracted(run_plugin(ExtractContentSettings::default(), &url), &url);
    assert_extracted(
        run_plugin(
            ExtractContentSettings {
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
    let plugin = WebPageContentExtractorPlugin::new();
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
    let empty: ExtractContentSettings = serde_json::from_str("{}")
        .expect("settings JSON without check_robots_txt should deserialize");
    assert_eq!(empty.check_robots_txt, None);

    let enabled: ExtractContentSettings =
        serde_json::from_str(r#"{"check_robots_txt": true}"#).unwrap();
    assert_eq!(enabled.check_robots_txt, Some(true));

    let disabled: ExtractContentSettings =
        serde_json::from_str(r#"{"check_robots_txt": false}"#).unwrap();
    assert_eq!(disabled.check_robots_txt, Some(false));
}
