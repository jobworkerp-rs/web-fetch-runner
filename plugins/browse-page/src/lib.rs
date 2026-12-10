pub mod browse;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/browse.rs"));
}

use browse::{convert_extraction_type, PageBrowser};
use crawler_common::web::{webdriver_config_from_settings, WebdriverSettingsParams};
use jobworkerp_plugin_abi::register_plugin_v2;
use jobworkerp_plugin_abi::v2::{CancelToken, HighLevelSink, PluginV2};
use prost::Message;
use protobuf::{browse_page_settings::FetchSettings, BrowsePageArgs, BrowsePageSettings};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: System = System;

pub struct WebPageBrowserPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<BrowsePageSettings>,
    browser: Option<Arc<PageBrowser>>,
    token: Option<CancelToken>,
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
            token: None,
        }
    }
}

#[jobworkerp_plugin_abi::async_trait::async_trait]
impl PluginV2 for WebPageBrowserPlugin {
    fn name(&self) -> String {
        "WebPageBrowser".to_string()
    }

    fn description(&self) -> String {
        "Browse web pages and extract content via HTTP or WebDriver".to_string()
    }

    fn runner_settings_proto(&self) -> String {
        include_str!("../protobuf/settings.proto").to_string()
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(BrowsePageSettings, "settings_schema")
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
        let (settings, browser) = handle
            .spawn(async move {
                let settings =
                    BrowsePageSettings::decode(settings.as_slice()).map_err(|e| e.to_string())?;
                tracing::debug!("WebPageBrowser load() called: {:?}", &settings);

                let browser = match &settings.fetch_settings {
                    Some(FetchSettings::ClientSettings(http_settings)) => PageBrowser::new_http(
                        http_settings.user_agent.as_deref(),
                        http_settings.timeout_seconds,
                    )
                    .map_err(|e| format!("Failed to create HTTP client: {e}"))?,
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
                        PageBrowser::new_webdriver(config)
                            .await
                            .map_err(|e| format!("Failed to create WebDriver manager: {e}"))?
                    }
                    None => PageBrowser::new_http(None, None)
                        .map_err(|e| format!("Failed to create default HTTP client: {e}"))?,
                }
                .with_robots_txt_check(settings.check_robots_txt.unwrap_or(false));
                Ok::<_, String>((settings, Arc::new(browser)))
            })
            .await
            .map_err(|e| format!("plugin load task join error: {e}"))??;

        self.browser = Some(browser);
        self.settings = Some(settings);
        tracing::info!("WebPageBrowser plugin loaded");
        Ok(())
    }

    async fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<String>,
    ) -> (Result<Vec<u8>, String>, HashMap<String, String>) {
        let browser = match self.browser.clone() {
            Some(browser) => browser,
            None => {
                return (
                    Err("Plugin not loaded. Call load() first.".to_string()),
                    HashMap::new(),
                );
            }
        };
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
            let args = BrowsePageArgs::decode(args.as_slice()).map_err(|e| e.to_string())?;

            if args.url.is_empty() {
                return Err("url is required".to_string());
            }

            let extraction_type = convert_extraction_type(args.extraction);
            let with_screenshot = args.with_screenshot.unwrap_or(false);
            let operation = async {
                browser
                    .browse_page(&args.url, extraction_type, with_screenshot)
                    .await
                    .map_err(|e| format!("Browse page failed: {e}"))
            };
            let result = crawler_common::cancellation::run_with_cancellation(
                operation,
                token.as_ref().map(CancelToken::cancelled),
            )
            .await?;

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
        description: Some(
            "Browse a web page and extract content with optional screenshot".to_string(),
        ),
        output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32,
        ..Default::default()
    }
}

register_plugin_v2!(WebPageBrowserPlugin, WebPageBrowserPlugin::new());

#[cfg(test)]
mod tests {
    use super::WebPageBrowserPlugin;

    #[test]
    fn new_defers_runtime_creation() {
        assert!(WebPageBrowserPlugin::new().rt.is_none());
    }
}
