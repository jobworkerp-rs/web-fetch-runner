pub mod browse;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/browse.rs"));
}

use anyhow::Result;
use browse::{convert_extraction_type, PageBrowser};
use crawler_common::web::{webdriver_config_from_settings, WebdriverSettingsParams};
use jobworkerp_client::plugins::MultiMethodPluginRunner;
use prost::Message;
use protobuf::{browse_page_settings::FetchSettings, BrowsePageArgs, BrowsePageSettings};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[global_allocator]
static ALLOCATOR: System = System;

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn load_multi_method_plugin() -> Box<dyn MultiMethodPluginRunner + Send + Sync> {
    Box::new(WebPageBrowserPlugin::new())
}

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn free_multi_method_plugin(ptr: Box<dyn MultiMethodPluginRunner + Send + Sync>) {
    drop(ptr);
}

pub struct WebPageBrowserPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<BrowsePageSettings>,
    browser: Option<PageBrowser>,
    canceled: AtomicBool,
}

impl Default for WebPageBrowserPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl WebPageBrowserPlugin {
    pub fn new() -> Self {
        Self {
            rt: None,
            settings: None,
            browser: None,
            canceled: AtomicBool::new(false),
        }
    }

    fn runtime(&self) -> Result<&tokio::runtime::Runtime> {
        self.rt
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))
    }
}

impl MultiMethodPluginRunner for WebPageBrowserPlugin {
    fn name(&self) -> String {
        "WebPageBrowser".to_string()
    }

    fn description(&self) -> String {
        "Browse web pages and extract content via HTTP or WebDriver".to_string()
    }

    fn load(&mut self, settings: Vec<u8>) -> Result<()> {
        let settings = BrowsePageSettings::decode(settings.as_slice())?;
        tracing::debug!("WebPageBrowser load() called: {:?}", &settings);

        let rt = tokio::runtime::Runtime::new()
            .map_err(|e| anyhow::anyhow!("Failed to create tokio runtime: {e}"))?;

        let browser = match &settings.fetch_settings {
            Some(FetchSettings::ClientSettings(http_settings)) => PageBrowser::new_http(
                http_settings.user_agent.as_deref(),
                http_settings.timeout_seconds,
            )
            .map_err(|e| anyhow::anyhow!("Failed to create HTTP client: {e}"))?,
            Some(FetchSettings::WebdriverSettings(wd_settings)) => {
                let config = webdriver_config_from_settings(&WebdriverSettingsParams {
                    url: &wd_settings.url,
                    user_agent: wd_settings.user_agent.as_deref(),
                    page_load_timeout_sec: wd_settings.page_load_timeout_sec,
                    script_timeout_sec: wd_settings.script_timeout_sec,
                    pool_max_size: wd_settings.pool_max_size,
                    pool_timeout_wait_sec: wd_settings.pool_timeout_wait_sec,
                    pool_timeout_create_sec: wd_settings.pool_timeout_create_sec,
                    pool_timeout_recycle_sec: wd_settings.pool_timeout_recycle_sec,
                });
                rt.block_on(PageBrowser::new_webdriver(config))
                    .map_err(|e| anyhow::anyhow!("Failed to create WebDriver manager: {e}"))?
            }
            None => PageBrowser::new_http(None, None)
                .map_err(|e| anyhow::anyhow!("Failed to create default HTTP client: {e}"))?,
        };

        self.rt = Some(rt);
        self.browser = Some(browser);
        self.settings = Some(settings);
        tracing::info!("WebPageBrowser plugin loaded");
        Ok(())
    }

    fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<&str>,
    ) -> (Result<Vec<u8>>, HashMap<String, String>) {
        let result = (|| -> Result<Vec<u8>> {
            let args = BrowsePageArgs::decode(args.as_slice())?;

            if args.url.is_empty() {
                return Err(anyhow::anyhow!("url is required"));
            }

            let browser = self
                .browser
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))?;

            let extraction_type = convert_extraction_type(args.extraction);
            let with_screenshot = args.with_screenshot.unwrap_or(false);

            let rt = self.runtime()?;
            let result = rt
                .block_on(browser.browse_page(&args.url, extraction_type, with_screenshot))
                .map_err(|e| anyhow::anyhow!("Browse page failed: {e}"))?;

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
                description: Some(
                    "Browse a web page and extract content with optional screenshot".to_string(),
                ),
                output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming
                    as i32,
                ..Default::default()
            },
        );
        map
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(BrowsePageSettings, "settings_schema")
    }
}
