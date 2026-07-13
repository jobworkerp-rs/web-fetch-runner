pub mod crawler;
pub mod scraper;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/listing_page_extractor.rs"));
}

use jobworkerp_plugin_abi::register_plugin_v2;
use jobworkerp_plugin_abi::v2::{CancelToken, HighLevelSink, PluginV2};
use prost::Message;
use protobuf::{Args, Settings};
use scraper::ListingPageScraper;
use std::alloc::System;
use std::collections::HashMap;
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: System = System;

pub struct WebListingPageExtractorPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<Settings>,
    service: Option<Arc<ListingPageScraper>>,
    token: Option<CancelToken>,
}

impl WebListingPageExtractorPlugin {
    pub fn new() -> Self {
        Self {
            rt: None,
            settings: None,
            service: None,
            token: None,
        }
    }
}

impl Default for WebListingPageExtractorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

#[jobworkerp_plugin_abi::async_trait::async_trait]
impl PluginV2 for WebListingPageExtractorPlugin {
    fn name(&self) -> String {
        "WebListingPageExtractor".to_string()
    }

    fn description(&self) -> String {
        "Extract listing items from web pages using configurable selectors, with pagination and deduplication support".to_string()
    }

    fn runner_settings_proto(&self) -> String {
        include_str!("../protobuf/settings.proto").to_string()
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(Settings, "settings_schema")
    }

    fn method_proto_map(&self) -> HashMap<String, Vec<u8>> {
        let mut map = HashMap::new();
        map.insert("run".to_string(), method_schema().encode_to_vec());
        map
    }

    fn set_cancellation_token(&mut self, token: CancelToken) {
        self.token = Some(token);
    }

    async fn load(&mut self, settings: Vec<u8>) -> Result<(), String> {
        if self.rt.is_none() {
            self.rt = Some(crawler_common::runtime::build_plugin_runtime()?);
        }
        let handle = self
            .rt
            .as_ref()
            .map(|runtime| runtime.handle().clone())
            .ok_or_else(|| "plugin runtime is not initialized".to_string())?;
        let (settings, service) = handle
            .spawn(async move {
                let settings = Settings::decode(settings.as_slice()).map_err(|e| e.to_string())?;
                tracing::debug!("WebListingPageExtractor load() called: {:?}", &settings);

                let service = match &settings.fetch_settings {
                    Some(protobuf::settings::FetchSettings::WebdriverSettings(_)) => {
                        ListingPageScraper::new_webdriver(&settings)
                            .await
                            .map_err(|e| format!("Failed to initialize WebDriver scraper: {e}"))?
                    }
                    _ => ListingPageScraper::new_http(&settings)
                        .map_err(|e| format!("Failed to initialize HTTP scraper: {e}"))?,
                };

                Ok::<_, String>((settings, Arc::new(service)))
            })
            .await
            .map_err(|e| format!("plugin load task join error: {e}"))??;

        self.service = Some(service);
        self.settings = Some(settings);
        tracing::info!("WebListingPageExtractor plugin loaded");
        Ok(())
    }

    async fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<String>,
    ) -> (Result<Vec<u8>, String>, HashMap<String, String>) {
        let service = match self.service.clone() {
            Some(service) => service,
            None => {
                return (
                    Err("Plugin not loaded. Call load() first.".to_string()),
                    HashMap::new(),
                );
            }
        };
        let settings_rule = self.settings.as_ref().and_then(|s| s.selector_rule.clone());
        let token = self.token.clone();
        let handle = match self.rt.as_ref() {
            Some(runtime) => runtime.handle().clone(),
            None => {
                return (
                    Err("Plugin runtime is not initialized. Call load() first.".to_string()),
                    HashMap::new(),
                );
            }
        };
        let join = handle.spawn(async move {
            let args = Args::decode(args.as_slice()).map_err(|e| e.to_string())?;

            if args.url.is_empty() {
                return Err("url is required".to_string());
            }

            // Settings selector_rule is authoritative; args selector_rule is the fallback.
            let selector_rule: protobuf::settings::SelectorRule = if let Some(rule) = settings_rule
            {
                rule
            } else if let Some(args_rule) = args.selector_rule {
                let bytes = args_rule.encode_to_vec();
                protobuf::settings::SelectorRule::decode(bytes.as_slice())
                    .map_err(|e| format!("Failed to convert args selector_rule: {e}"))?
            } else {
                return Err("selector_rule is required in either settings or args".to_string());
            };

            let operation = async {
                service
                    .scrape(&args.url, &selector_rule)
                    .await
                    .map_err(|e| format!("Scraping failed: {e}"))
            };
            let result = crawler_common::cancellation::run_with_cancellation(
                operation,
                token.as_ref().map(CancelToken::cancelled),
            )
            .await?;

            tracing::info!(
                "Scraping completed: {} items from {} pages",
                result.items.len(),
                result.pages_crawled
            );

            Ok(result.encode_to_vec())
        });

        (
            join.await
                .unwrap_or_else(|e| Err(format!("plugin run task join error: {e}"))),
            HashMap::new(),
        )
    }

    async fn run_stream(
        &mut self,
        _args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<String>,
        _output: HighLevelSink,
    ) -> Result<HashMap<String, String>, String> {
        Err("streaming is not supported".to_string())
    }
}

fn method_schema() -> jobworkerp_client::jobworkerp::data::MethodSchema {
    jobworkerp_client::jobworkerp::data::MethodSchema {
        args_proto: include_str!("../protobuf/args.proto").to_string(),
        result_proto: include_str!("../protobuf/result.proto").to_string(),
        description: Some("Extract listing items from a web page URL".to_string()),
        output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32,
        ..Default::default()
    }
}

register_plugin_v2!(
    WebListingPageExtractorPlugin,
    WebListingPageExtractorPlugin::new()
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protobuf::{
        args::SelectorRule as ArgsSelectorRule,
        args::SelectorType as ArgsSelectorType,
        settings::{FetchSettings, HttpClientSettings, SelectorRule, SelectorType},
        Result as PluginResult,
    };
    use jobworkerp_plugin_abi::cancel::FfiCancellationToken;

    #[test]
    fn new_defers_runtime_creation() {
        assert!(WebListingPageExtractorPlugin::new().rt.is_none());
    }

    fn make_test_settings() -> Settings {
        Settings {
            selector_rule: Some(make_test_selector_rule()),
            max_pages: Some(5),
            delay_ms: Some(500),
            headers: HashMap::new(),
            fetch_settings: Some(FetchSettings::ClientSettings(HttpClientSettings {
                user_agent: Some("test-agent/1.0".to_string()),
                timeout_seconds: Some(10),
            })),
        }
    }

    fn make_test_selector_rule() -> SelectorRule {
        SelectorRule {
            item_container_selector: ".item".to_string(),
            item_container_selector_type: SelectorType::Css as i32,
            title_selector: ".title".to_string(),
            title_selector_type: SelectorType::Css as i32,
            link_selector: ".link".to_string(),
            link_selector_type: SelectorType::Css as i32,
            description_selector: None,
            description_selector_type: SelectorType::None as i32,
            author_selector: None,
            author_selector_type: SelectorType::None as i32,
            datetime_selector: None,
            datetime_selector_type: SelectorType::None as i32,
            datetime_attribute: None,
            datetime_regex: None,
            category_selector: None,
            category_selector_type: SelectorType::None as i32,
            thumbnail_selector: None,
            thumbnail_selector_type: SelectorType::None as i32,
            pagination_selector: None,
            pagination_selector_type: SelectorType::None as i32,
        }
    }

    fn make_test_args_selector_rule() -> ArgsSelectorRule {
        ArgsSelectorRule {
            item_container_selector: ".item".to_string(),
            item_container_selector_type: ArgsSelectorType::Css as i32,
            title_selector: ".title".to_string(),
            title_selector_type: ArgsSelectorType::Css as i32,
            link_selector: ".link".to_string(),
            link_selector_type: ArgsSelectorType::Css as i32,
            description_selector: None,
            description_selector_type: ArgsSelectorType::None as i32,
            author_selector: None,
            author_selector_type: ArgsSelectorType::None as i32,
            datetime_selector: None,
            datetime_selector_type: ArgsSelectorType::None as i32,
            datetime_attribute: None,
            datetime_regex: None,
            category_selector: None,
            category_selector_type: ArgsSelectorType::None as i32,
            thumbnail_selector: None,
            thumbnail_selector_type: ArgsSelectorType::None as i32,
            pagination_selector: None,
            pagination_selector_type: ArgsSelectorType::None as i32,
        }
    }

    #[test]
    fn test_protobuf_roundtrip_settings() {
        let settings = make_test_settings();
        let encoded = settings.encode_to_vec();
        let decoded = Settings::decode(encoded.as_slice()).unwrap();

        assert_eq!(decoded.max_pages, Some(5));
        assert_eq!(decoded.delay_ms, Some(500));
        assert!(decoded.selector_rule.is_some());
        let rule = decoded.selector_rule.unwrap();
        assert_eq!(rule.item_container_selector, ".item");
        assert_eq!(rule.title_selector, ".title");
    }

    #[test]
    fn test_protobuf_roundtrip_args() {
        let args = Args {
            url: "https://example.com/listing".to_string(),
            selector_rule: None,
        };
        let encoded = args.encode_to_vec();
        let decoded = Args::decode(encoded.as_slice()).unwrap();
        assert_eq!(decoded.url, "https://example.com/listing");
        assert!(decoded.selector_rule.is_none());
    }

    #[test]
    fn test_protobuf_roundtrip_args_with_selector_rule() {
        let args = Args {
            url: "https://example.com/listing".to_string(),
            selector_rule: Some(make_test_args_selector_rule()),
        };
        let encoded = args.encode_to_vec();
        let decoded = Args::decode(encoded.as_slice()).unwrap();
        assert_eq!(decoded.url, "https://example.com/listing");
        assert!(decoded.selector_rule.is_some());
        assert_eq!(
            decoded.selector_rule.unwrap().item_container_selector,
            ".item"
        );
    }

    #[test]
    fn test_protobuf_roundtrip_result() {
        use crate::protobuf::result::ListingItemData;

        let result = PluginResult {
            items: vec![ListingItemData {
                title: "Test Article".to_string(),
                link: "https://example.com/article/1".to_string(),
                description: Some("A test description".to_string()),
                author: None,
                thumbnail_url: None,
                published_timestamp: Some(1711699200),
                published_raw: Some("2024-03-29".to_string()),
                categories: vec!["tech".to_string(), "rust".to_string()],
                source_url: "https://example.com/listing".to_string(),
            }],
            pages_crawled: 1,
            processing_time_ms: 1234,
            crawled_urls: vec!["https://example.com/listing".to_string()],
        };

        let encoded = result.encode_to_vec();
        let decoded = PluginResult::decode(encoded.as_slice()).unwrap();

        assert_eq!(decoded.items.len(), 1);
        assert_eq!(decoded.items[0].title, "Test Article");
        assert_eq!(decoded.items[0].categories, vec!["tech", "rust"]);
        assert_eq!(decoded.pages_crawled, 1);
        assert_eq!(decoded.processing_time_ms, 1234);
    }

    #[test]
    fn test_plugin_name() {
        let plugin = WebListingPageExtractorPlugin::new();
        assert_eq!(plugin.name(), "WebListingPageExtractor");
    }

    #[test]
    fn test_plugin_load_http_mode() {
        let settings = make_test_settings();
        let mut plugin = WebListingPageExtractorPlugin::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt.block_on(async { plugin.load(settings.encode_to_vec()).await });
        assert!(result.is_ok());
    }

    #[test]
    fn test_plugin_run_without_load() {
        let mut plugin = WebListingPageExtractorPlugin::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let args = Args {
            url: "https://example.com".to_string(),
            selector_rule: None,
        };
        let (result, _) =
            rt.block_on(async { plugin.run(args.encode_to_vec(), HashMap::new(), None).await });
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Plugin not loaded"));
    }

    #[test]
    fn test_plugin_run_empty_url() {
        let settings = make_test_settings();
        let mut plugin = WebListingPageExtractorPlugin::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { plugin.load(settings.encode_to_vec()).await })
            .unwrap();

        let args = Args {
            url: "".to_string(),
            selector_rule: None,
        };
        let (result, _) =
            rt.block_on(async { plugin.run(args.encode_to_vec(), HashMap::new(), None).await });
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("url is required"));
    }

    #[test]
    fn test_plugin_run_no_selector_rule_error() {
        // Settings without selector_rule, args without selector_rule -> error
        let settings = Settings {
            selector_rule: None,
            max_pages: Some(5),
            delay_ms: Some(500),
            headers: HashMap::new(),
            fetch_settings: Some(FetchSettings::ClientSettings(HttpClientSettings {
                user_agent: Some("test-agent/1.0".to_string()),
                timeout_seconds: Some(10),
            })),
        };
        let mut plugin = WebListingPageExtractorPlugin::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { plugin.load(settings.encode_to_vec()).await })
            .unwrap();

        let args = Args {
            url: "https://example.com".to_string(),
            selector_rule: None,
        };
        let (result, _) =
            rt.block_on(async { plugin.run(args.encode_to_vec(), HashMap::new(), None).await });
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("selector_rule is required"));
    }

    #[test]
    fn test_cancelled_token_short_circuits_run() {
        let mut plugin = WebListingPageExtractorPlugin::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { plugin.load(make_test_settings().encode_to_vec()).await })
            .unwrap();
        let (ffi, handle) = FfiCancellationToken::new_owned();
        plugin.set_cancellation_token(CancelToken::from_ffi(ffi));
        handle.cancel();

        let args = Args {
            url: "https://example.com".to_string(),
            selector_rule: None,
        };
        let (result, _) =
            rt.block_on(async { plugin.run(args.encode_to_vec(), HashMap::new(), None).await });
        assert_eq!(result.unwrap_err(), "cancelled");
    }

    #[test]
    fn test_args_to_settings_selector_rule_roundtrip() {
        // Verify that args::SelectorRule and settings::SelectorRule are binary-compatible
        let args_rule = ArgsSelectorRule {
            item_container_selector: ".items".to_string(),
            item_container_selector_type: ArgsSelectorType::Css as i32,
            title_selector: "h2.title".to_string(),
            title_selector_type: ArgsSelectorType::Css as i32,
            link_selector: "a.link".to_string(),
            link_selector_type: ArgsSelectorType::Css as i32,
            description_selector: Some(".desc".to_string()),
            description_selector_type: ArgsSelectorType::Css as i32,
            author_selector: Some(".author".to_string()),
            author_selector_type: ArgsSelectorType::Css as i32,
            datetime_selector: Some(".date".to_string()),
            datetime_selector_type: ArgsSelectorType::Css as i32,
            datetime_attribute: Some("datetime".to_string()),
            datetime_regex: Some(r"\d{4}-\d{2}-\d{2}".to_string()),
            category_selector: Some(".cat".to_string()),
            category_selector_type: ArgsSelectorType::Css as i32,
            thumbnail_selector: Some(".thumb".to_string()),
            thumbnail_selector_type: ArgsSelectorType::Css as i32,
            pagination_selector: Some(".next".to_string()),
            pagination_selector_type: ArgsSelectorType::Css as i32,
        };

        let bytes = args_rule.encode_to_vec();
        let settings_rule = SelectorRule::decode(bytes.as_slice()).unwrap();

        assert_eq!(settings_rule.item_container_selector, ".items");
        assert_eq!(
            settings_rule.item_container_selector_type,
            SelectorType::Css as i32
        );
        assert_eq!(settings_rule.title_selector, "h2.title");
        assert_eq!(settings_rule.link_selector, "a.link");
        assert_eq!(
            settings_rule.description_selector,
            Some(".desc".to_string())
        );
        assert_eq!(settings_rule.author_selector, Some(".author".to_string()));
        assert_eq!(settings_rule.datetime_selector, Some(".date".to_string()));
        assert_eq!(
            settings_rule.datetime_attribute,
            Some("datetime".to_string())
        );
        assert_eq!(
            settings_rule.datetime_regex,
            Some(r"\d{4}-\d{2}-\d{2}".to_string())
        );
        assert_eq!(settings_rule.category_selector, Some(".cat".to_string()));
        assert_eq!(settings_rule.thumbnail_selector, Some(".thumb".to_string()));
        assert_eq!(settings_rule.pagination_selector, Some(".next".to_string()));
    }

    #[test]
    fn test_method_proto_map() {
        let plugin = WebListingPageExtractorPlugin::new();
        let map = plugin.method_proto_map();
        assert!(map.contains_key("run"));
        let schema =
            jobworkerp_client::jobworkerp::data::MethodSchema::decode(map["run"].as_slice())
                .unwrap();
        assert!(!schema.args_proto.is_empty());
        assert!(!schema.result_proto.is_empty());
        assert_eq!(
            schema.output_type,
            jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32
        );
    }
}
