use crawler_common::testing::{
    start_test_server, start_test_server_with_page, DISALLOW_ALL_ROBOTS_TXT,
};
use crawler_common::web::WebdriverSettingsParams;
use crawler_common::CrawlerError;
use extract_content::extractor::ContentExtractor;
use extract_content::protobuf::{
    extract_content_args::SelectorRule as ArgsSelectorRule,
    extract_content_args::SelectorType as ArgsSelectorType,
    extract_content_settings::{
        FetchSettings, HttpClientSettings, SelectorRule, SelectorType, WebdriverSettings,
    },
    ExtractContentArgs, ExtractContentResult, ExtractContentSettings,
};
use extract_content::WebPageContentExtractorPlugin;
use jobworkerp_plugin_abi::PluginV2;
use prost::Message;
use std::collections::HashMap;

const ARTICLE_PAGE_HTML: &str = include_str!("fixtures/article.html");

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

async fn webdriver_extractor(selector_rule: Option<SelectorRule>) -> ContentExtractor {
    let params = WebdriverSettingsParams {
        url: "http://localhost:4444",
        user_agent: None,
        page_load_timeout_sec: None,
        script_timeout_sec: None,
        pool_max_size: Some(1),
        pool_timeout_wait_sec: None,
        pool_timeout_create_sec: None,
        pool_timeout_recycle_sec: None,
    };
    ContentExtractor::new_webdriver(&params, selector_rule)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_default_extraction() {
    let extractor = webdriver_extractor(None).await;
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
    let extractor = webdriver_extractor(Some(selector)).await;
    let result = extractor
        .extract_content("https://httpbin.org/html")
        .await
        .unwrap();

    assert!(!result.title.is_empty());
    assert!(!result.content.is_empty());
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_empty_content_selector_uses_default_body() {
    let url = start_test_server_with_page(ARTICLE_PAGE_HTML);
    let extractor = webdriver_extractor(None).await;
    let default_body = extractor.extract_content(&url).await.unwrap().content;
    assert!(default_body.contains("First paragraph"), "{default_body}");

    let empty_rule = extractor
        .extract_content_with_selector(&url, Some(&SelectorRule::default()))
        .await
        .unwrap();
    assert_eq!(empty_rule.content, default_body);
    assert_eq!(empty_rule.title, "Open Graph Title");
    assert_eq!(empty_rule.next_page_url, None);

    let partial_rule = SelectorRule {
        title_selector: ".headline".to_string(),
        tags_selector: Some(".tag".to_string()),
        next_page_selector: Some(".next".to_string()),
        ..Default::default()
    };
    let partial = extractor
        .extract_content_with_selector(&url, Some(&partial_rule))
        .await
        .unwrap();
    assert_eq!(partial.content, default_body);
    assert_eq!(partial.title, "Selected Headline");
    assert_eq!(partial.tags, vec!["rust", "web"]);
    assert_eq!(
        partial.next_page_url,
        Some(url.replace("/page", "/articles/2"))
    );
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_content_selector_is_not_replaced_by_default_body() {
    let url = start_test_server_with_page(ARTICLE_PAGE_HTML);
    let extractor = webdriver_extractor(None).await;

    for (selector, expected) in [(".headline", "Selected Headline"), (".missing", "")] {
        let rule = SelectorRule {
            content_selector: selector.to_string(),
            next_page_selector: Some(".missing".to_string()),
            ..Default::default()
        };
        let result = extractor
            .extract_content_with_selector(&url, Some(&rule))
            .await
            .unwrap();
        assert_eq!(result.content, expected, "content_selector: {selector}");
        assert_eq!(result.next_page_url, None);
    }
}

#[tokio::test]
#[ignore] // Requires WebDriver at localhost:4444
async fn test_webdriver_failed_content_lookup_is_not_an_empty_body() {
    const INVALID_SELECTOR: &str = "[";
    let url = start_test_server_with_page(ARTICLE_PAGE_HTML);
    let extractor = webdriver_extractor(None).await;

    let content_rule = SelectorRule {
        content_selector: INVALID_SELECTOR.to_string(),
        ..Default::default()
    };
    let error = extractor
        .extract_content_with_selector(&url, Some(&content_rule))
        .await
        .expect_err("the lookup itself fails");
    assert!(matches!(error, CrawlerError::WebDriver(_)), "{error}");

    // The article is still worth returning without its other fields.
    let title_rule = SelectorRule {
        title_selector: INVALID_SELECTOR.to_string(),
        ..Default::default()
    };
    let result = extractor
        .extract_content_with_selector(&url, Some(&title_rule))
        .await
        .unwrap();
    assert_eq!(result.title, "");
    assert!(result.content.contains("First paragraph"));
}

// --- Plugin runs against a local server (no external network) ---

/// Load the plugin with `settings` and run it against `url`.
fn run_plugin(settings: ExtractContentSettings, url: &str) -> Result<Vec<u8>, String> {
    run_plugin_with_args(
        settings,
        ExtractContentArgs {
            url: url.to_string(),
            selector_rule: None,
        },
    )
}

fn run_plugin_with_args(
    settings: ExtractContentSettings,
    args: ExtractContentArgs,
) -> Result<Vec<u8>, String> {
    let mut plugin = WebPageContentExtractorPlugin::new();
    // The plugin runs work on its own runtime; this one only awaits the results.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        plugin.load(settings.encode_to_vec()).await?;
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
fn test_empty_args_selector_rule_uses_default_body() {
    let url = start_test_server_with_page(ARTICLE_PAGE_HTML);
    let run = |selector_rule| {
        let args = ExtractContentArgs {
            url: url.clone(),
            selector_rule,
        };
        let bytes = run_plugin_with_args(ExtractContentSettings::default(), args).unwrap();
        ExtractContentResult::decode(bytes.as_slice()).unwrap()
    };

    let default_body = run(None).content;
    assert!(default_body.contains("First paragraph"), "{default_body}");
    assert_eq!(run(Some(ArgsSelectorRule::default())).content, default_body);
}

#[test]
fn test_unavailable_webdriver_is_named_in_the_plugin_error() {
    let settings = ExtractContentSettings {
        fetch_settings: Some(FetchSettings::WebdriverSettings(WebdriverSettings {
            // Nothing listens on the discard port, and the timeout skips the slow retries.
            url: "http://127.0.0.1:9".to_string(),
            pool_timeout_create_sec: Some(0),
            ..Default::default()
        })),
        ..Default::default()
    };

    let error = run_plugin(settings, "https://example.com/").expect_err("no WebDriver");
    // Callers see only this text and match it to leave the page out of their failure count.
    assert!(error.contains("WebDriver pool error"), "{error}");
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
