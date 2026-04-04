pub mod crawler;
pub mod scraper;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/listing_page_extractor.rs"));
}

use anyhow::Result;
use jobworkerp_client::plugins::MultiMethodPluginRunner;
use prost::Message;
use protobuf::{Args, Settings};
use scraper::ListingPageScraper;
use std::alloc::System;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[global_allocator]
static ALLOCATOR: System = System;

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn load_multi_method_plugin() -> Box<dyn MultiMethodPluginRunner + Send + Sync> {
    Box::new(WebListingPageExtractorPlugin::new())
}

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn free_multi_method_plugin(ptr: Box<dyn MultiMethodPluginRunner + Send + Sync>) {
    drop(ptr);
}

pub struct WebListingPageExtractorPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<Settings>,
    service: Option<ListingPageScraper>,
    canceled: AtomicBool,
}

impl WebListingPageExtractorPlugin {
    pub fn new() -> Self {
        Self {
            rt: None,
            settings: None,
            service: None,
            canceled: AtomicBool::new(false),
        }
    }

    fn runtime(&self) -> Result<&tokio::runtime::Runtime> {
        self.rt
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))
    }
}

impl Default for WebListingPageExtractorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl MultiMethodPluginRunner for WebListingPageExtractorPlugin {
    fn name(&self) -> String {
        "WebListingPageExtractor".to_string()
    }

    fn description(&self) -> String {
        "Extract listing items from web pages using configurable selectors, with pagination and deduplication support".to_string()
    }

    fn load(&mut self, settings: Vec<u8>) -> Result<()> {
        let settings = Settings::decode(settings.as_slice())?;
        tracing::debug!("WebListingPageExtractor load() called: {:?}", &settings);

        let rt = tokio::runtime::Runtime::new()
            .map_err(|e| anyhow::anyhow!("Failed to create tokio runtime: {e}"))?;

        let service = match &settings.fetch_settings {
            Some(protobuf::settings::FetchSettings::WebdriverSettings(_)) => rt
                .block_on(ListingPageScraper::new_webdriver(&settings))
                .map_err(|e| anyhow::anyhow!("Failed to initialize WebDriver scraper: {e}"))?,
            _ => ListingPageScraper::new_http(&settings)
                .map_err(|e| anyhow::anyhow!("Failed to initialize HTTP scraper: {e}"))?,
        };

        self.rt = Some(rt);
        self.service = Some(service);
        self.settings = Some(settings);
        tracing::info!("WebListingPageExtractor plugin loaded");
        Ok(())
    }

    fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<&str>,
    ) -> (Result<Vec<u8>>, HashMap<String, String>) {
        let result = (|| -> Result<Vec<u8>> {
            let args = Args::decode(args.as_slice())?;

            if args.url.is_empty() {
                return Err(anyhow::anyhow!("url is required"));
            }

            let settings = self
                .settings
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))?;

            // Settings selector_rule takes priority over args selector_rule.
            // The two SelectorRule types (settings:: vs args::) are binary-compatible,
            // so we convert via encode/decode when falling back to args.
            let selector_rule: protobuf::settings::SelectorRule =
                if let Some(rule) = settings.selector_rule.clone() {
                    rule
                } else if let Some(args_rule) = args.selector_rule {
                    let bytes = args_rule.encode_to_vec();
                    protobuf::settings::SelectorRule::decode(bytes.as_slice())
                        .map_err(|e| anyhow::anyhow!("Failed to convert args selector_rule: {e}"))?
                } else {
                    return Err(anyhow::anyhow!(
                        "selector_rule is required in either settings or args"
                    ));
                };

            let service = self
                .service
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))?;

            let rt = self.runtime()?;
            let result = rt
                .block_on(service.scrape(&args.url, &selector_rule))
                .map_err(|e| anyhow::anyhow!("Scraping failed: {e}"))?;

            tracing::info!(
                "Scraping completed: {} items from {} pages",
                result.items.len(),
                result.pages_crawled
            );

            Ok(result.encode_to_vec())
        })();

        (result, HashMap::new())
    }

    fn cancel(&mut self) -> bool {
        self.canceled.store(true, Ordering::SeqCst);
        true
    }

    fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    fn runner_settings_proto(&self) -> String {
        include_str!("../protobuf/settings.proto").to_string()
    }

    fn method_proto_map(
        &self,
    ) -> HashMap<String, jobworkerp_client::jobworkerp::data::MethodSchema> {
        let mut map = HashMap::new();
        map.insert(
            "run".to_string(),
            jobworkerp_client::jobworkerp::data::MethodSchema {
                args_proto: include_str!("../protobuf/args.proto").to_string(),
                result_proto: include_str!("../protobuf/result.proto").to_string(),
                description: Some("Extract listing items from a web page URL".to_string()),
                output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming
                    as i32,
                ..Default::default()
            },
        );
        map
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(Settings, "settings_schema")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protobuf::{
        args::SelectorRule as ArgsSelectorRule,
        args::SelectorType as ArgsSelectorType,
        settings::{FetchSettings, HttpClientSettings, SelectorRule, SelectorType},
        Result as PluginResult,
    };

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
        let result = plugin.load(settings.encode_to_vec());
        assert!(result.is_ok());
    }

    #[test]
    fn test_plugin_run_without_load() {
        let mut plugin = WebListingPageExtractorPlugin::new();
        let args = Args {
            url: "https://example.com".to_string(),
            selector_rule: None,
        };
        let (result, _) = plugin.run(args.encode_to_vec(), HashMap::new(), None);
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
        plugin.load(settings.encode_to_vec()).unwrap();

        let args = Args {
            url: "".to_string(),
            selector_rule: None,
        };
        let (result, _) = plugin.run(args.encode_to_vec(), HashMap::new(), None);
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
        plugin.load(settings.encode_to_vec()).unwrap();

        let args = Args {
            url: "https://example.com".to_string(),
            selector_rule: None,
        };
        let (result, _) = plugin.run(args.encode_to_vec(), HashMap::new(), None);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("selector_rule is required"));
    }

    #[test]
    fn test_cancel_and_is_canceled() {
        let mut plugin = WebListingPageExtractorPlugin::new();
        assert!(!plugin.is_canceled());
        assert!(plugin.cancel());
        assert!(plugin.is_canceled());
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
        let schema = &map["run"];
        assert!(!schema.args_proto.is_empty());
        assert!(!schema.result_proto.is_empty());
    }
}
