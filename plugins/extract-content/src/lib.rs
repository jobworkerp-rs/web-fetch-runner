pub mod extractor;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/content_extractor.rs"));
}

use extractor::ContentExtractor;
use jobworkerp_plugin_abi::register_plugin_v2;
use jobworkerp_plugin_abi::v2::{CancelToken, HighLevelSink, PluginV2};
use prost::Message;
use protobuf::{
    extract_content_settings::FetchSettings, ExtractContentArgs, ExtractContentResult,
    ExtractContentSettings,
};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: System = System;

pub struct WebPageContentExtractorPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<ExtractContentSettings>,
    extractor: Option<Arc<ContentExtractor>>,
    token: Option<CancelToken>,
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
            token: None,
        }
    }
}

#[jobworkerp_plugin_abi::async_trait::async_trait]
impl PluginV2 for WebPageContentExtractorPlugin {
    fn name(&self) -> String {
        "WebPageContentExtractor".to_string()
    }

    fn description(&self) -> String {
        "Extract structured content from web pages using CSS/XPath selectors with Readability+Markdown fallback".to_string()
    }

    fn runner_settings_proto(&self) -> String {
        include_str!("../protobuf/settings.proto").to_string()
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(ExtractContentSettings, "settings_schema")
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
        let (settings, extractor) = handle
            .spawn(async move {
                let settings = ExtractContentSettings::decode(settings.as_slice())
                    .map_err(|e| e.to_string())?;
                tracing::debug!("WebPageContentExtractor load() called: {:?}", &settings);

                let selector_rule = settings.selector_rule.clone();
                let extractor = match settings.fetch_settings {
                    Some(FetchSettings::ClientSettings(ref http)) => ContentExtractor::new_http(
                        http.user_agent.as_deref(),
                        http.timeout_seconds.map(|t| t as u32),
                        selector_rule,
                    )
                    .map_err(|e| format!("Failed to create HTTP extractor: {e}"))?,
                    Some(FetchSettings::WebdriverSettings(ref wd)) => {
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
                            .map_err(|e| format!("Failed to create WebDriver extractor: {e}"))?
                    }
                    None => ContentExtractor::new_http(None, None, selector_rule)
                        .map_err(|e| format!("Failed to create default extractor: {e}"))?,
                }
                .with_robots_txt_check(settings.check_robots_txt.unwrap_or(false));
                Ok::<_, String>((settings, Arc::new(extractor)))
            })
            .await
            .map_err(|e| format!("plugin load task join error: {e}"))??;

        self.settings = Some(settings);
        self.extractor = Some(extractor);
        tracing::info!("WebPageContentExtractor plugin loaded");
        Ok(())
    }

    async fn run(
        &mut self,
        args: Vec<u8>,
        metadata: HashMap<String, String>,
        _using: Option<String>,
    ) -> (Result<Vec<u8>, String>, HashMap<String, String>) {
        let extractor = match self.extractor.clone() {
            Some(extractor) => extractor,
            None => {
                return (
                    Err("Plugin not loaded. Call load() first.".to_string()),
                    metadata,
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
                    metadata,
                );
            }
        };
        let join = handle.spawn(async move {
            let args = ExtractContentArgs::decode(args.as_slice()).map_err(|e| e.to_string())?;

            if args.url.is_empty() {
                return Err("url is required".to_string());
            }

            // Settings must stay authoritative; args selector_rule is only a fallback.
            let effective_rule: Option<protobuf::extract_content_settings::SelectorRule> =
                if settings_rule.is_some() {
                    settings_rule
                } else if let Some(args_rule) = &args.selector_rule {
                    let bytes = args_rule.encode_to_vec();
                    Some(
                        protobuf::extract_content_settings::SelectorRule::decode(bytes.as_slice())
                            .map_err(|e| format!("Failed to convert args selector_rule: {e}"))?,
                    )
                } else {
                    None
                };

            let operation = async {
                extractor
                    .extract_content_with_selector(&args.url, effective_rule.as_ref())
                    .await
                    .map_err(|e| format!("Content extraction failed: {e}"))
            };
            let result: ExtractContentResult = crawler_common::cancellation::run_with_cancellation(
                operation,
                token.as_ref().map(CancelToken::cancelled),
            )
            .await?;

            Ok(result.encode_to_vec())
        });

        (
            join.await
                .unwrap_or_else(|e| Err(format!("plugin run task join error: {e}"))),
            metadata,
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
        description: Some("Extract structured content from a web page URL".to_string()),
        output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32,
        ..Default::default()
    }
}

register_plugin_v2!(
    WebPageContentExtractorPlugin,
    WebPageContentExtractorPlugin::new()
);

#[cfg(test)]
mod tests {
    use super::WebPageContentExtractorPlugin;

    #[test]
    fn new_defers_runtime_creation() {
        assert!(WebPageContentExtractorPlugin::new().rt.is_none());
    }
}
