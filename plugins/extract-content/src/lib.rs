pub mod extractor;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/content_extractor.rs"));
}

use anyhow::Result;
use extractor::ContentExtractor;
use jobworkerp_client::plugins::MultiMethodPluginRunner;
use prost::Message;
use protobuf::{
    extract_content_settings::FetchSettings, ExtractContentArgs, ExtractContentResult,
    ExtractContentSettings,
};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[global_allocator]
static ALLOCATOR: System = System;

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn load_multi_method_plugin() -> Box<dyn MultiMethodPluginRunner + Send + Sync> {
    Box::new(WebPageContentExtractorPlugin::new())
}

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn free_multi_method_plugin(ptr: Box<dyn MultiMethodPluginRunner + Send + Sync>) {
    drop(ptr);
}

pub struct WebPageContentExtractorPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<ExtractContentSettings>,
    extractor: Option<ContentExtractor>,
    canceled: AtomicBool,
}

impl Default for WebPageContentExtractorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl WebPageContentExtractorPlugin {
    pub fn new() -> Self {
        Self {
            rt: None,
            settings: None,
            extractor: None,
            canceled: AtomicBool::new(false),
        }
    }

    fn runtime(&self) -> Result<&tokio::runtime::Runtime> {
        self.rt
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))
    }
}

impl MultiMethodPluginRunner for WebPageContentExtractorPlugin {
    fn name(&self) -> String {
        "WebPageContentExtractor".to_string()
    }

    fn description(&self) -> String {
        "Extract structured content from web pages using CSS/XPath selectors with Readability+Markdown fallback".to_string()
    }

    fn load(&mut self, settings: Vec<u8>) -> Result<()> {
        let settings = ExtractContentSettings::decode(settings.as_slice())?;
        tracing::debug!("WebPageContentExtractor load() called: {:?}", &settings);

        let rt = tokio::runtime::Runtime::new()
            .map_err(|e| anyhow::anyhow!("Failed to create tokio runtime: {e}"))?;

        let selector_rule = settings.selector_rule.clone();

        let extractor = match settings.fetch_settings {
            Some(FetchSettings::ClientSettings(ref http)) => ContentExtractor::new_http(
                http.user_agent.as_deref(),
                http.timeout_seconds.map(|t| t as u32),
                selector_rule,
            )
            .map_err(|e| anyhow::anyhow!("Failed to create HTTP extractor: {e}"))?,
            Some(FetchSettings::WebdriverSettings(ref wd)) => rt.block_on(async {
                let wd_params = crawler_common::web::WebdriverSettingsParams {
                    url: &wd.url,
                    user_agent: wd.user_agent.as_deref(),
                    page_load_timeout_sec: wd.page_load_timeout_sec,
                    script_timeout_sec: wd.script_timeout_sec,
                    pool_max_size: wd.pool_max_size,
                    pool_timeout_wait_sec: wd.pool_timeout_wait_sec,
                    pool_timeout_create_sec: wd.pool_timeout_create_sec,
                    pool_timeout_recycle_sec: wd.pool_timeout_recycle_sec,
                };
                ContentExtractor::new_webdriver(&wd_params, selector_rule)
                    .await
                    .map_err(|e| anyhow::anyhow!("Failed to create WebDriver extractor: {e}"))
            })?,
            None => ContentExtractor::new_http(None, None, selector_rule)
                .map_err(|e| anyhow::anyhow!("Failed to create default extractor: {e}"))?,
        };

        self.rt = Some(rt);
        self.settings = Some(settings);
        self.extractor = Some(extractor);
        tracing::info!("WebPageContentExtractor plugin loaded");
        Ok(())
    }

    fn run(
        &mut self,
        args: Vec<u8>,
        metadata: HashMap<String, String>,
        _using: Option<&str>,
    ) -> (Result<Vec<u8>>, HashMap<String, String>) {
        let result = (|| -> Result<Vec<u8>> {
            let args = ExtractContentArgs::decode(args.as_slice())?;

            if args.url.is_empty() {
                return Err(anyhow::anyhow!("url is required"));
            }

            let extractor = self
                .extractor
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))?;

            // Settings selector_rule takes priority over args selector_rule.
            // The two SelectorRule types (settings:: vs args::) are binary-compatible,
            // so we convert via encode/decode when falling back to args.
            let settings_rule = self.settings.as_ref().and_then(|s| s.selector_rule.clone());
            let effective_rule: Option<protobuf::extract_content_settings::SelectorRule> =
                if settings_rule.is_some() {
                    settings_rule
                } else if let Some(args_rule) = &args.selector_rule {
                    let bytes = args_rule.encode_to_vec();
                    Some(
                        protobuf::extract_content_settings::SelectorRule::decode(bytes.as_slice())
                            .map_err(|e| {
                                anyhow::anyhow!("Failed to convert args selector_rule: {e}")
                            })?,
                    )
                } else {
                    None
                };

            let rt = self.runtime()?;
            let result: ExtractContentResult = rt
                .block_on(
                    extractor.extract_content_with_selector(&args.url, effective_rule.as_ref()),
                )
                .map_err(|e| anyhow::anyhow!("Content extraction failed: {e}"))?;

            Ok(result.encode_to_vec())
        })();

        (result, metadata)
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
                description: Some("Extract structured content from a web page URL".to_string()),
                output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming
                    as i32,
                ..Default::default()
            },
        );
        map
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(ExtractContentSettings, "settings_schema")
    }
}
