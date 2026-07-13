pub mod checker;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/rss_feed_checker.rs"));
}

use checker::RssFeedChecker;
use jobworkerp_plugin_abi::register_plugin_v2;
use jobworkerp_plugin_abi::v2::{CancelToken, HighLevelSink, PluginV2};
use prost::Message;
use protobuf::{RssCheckerArgs, RssCheckerSettings};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: System = System;

pub struct RssFeedFetcherPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<RssCheckerSettings>,
    checker: Option<Arc<RssFeedChecker>>,
    token: Option<CancelToken>,
}

impl Default for RssFeedFetcherPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl RssFeedFetcherPlugin {
    pub fn new() -> Self {
        Self {
            rt: None,
            settings: None,
            checker: None,
            token: None,
        }
    }
}

#[jobworkerp_plugin_abi::async_trait::async_trait]
impl PluginV2 for RssFeedFetcherPlugin {
    fn name(&self) -> String {
        "RssFeedFetcher".to_string()
    }

    fn description(&self) -> String {
        "Fetch and parse feeds (RSS 2.0/1.0/0.x, Atom, JSON Feed) from URL, returning structured feed and entry data".to_string()
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(RssCheckerSettings, "settings_schema")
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
        let (settings, checker) = handle
            .spawn(async move {
                let settings =
                    RssCheckerSettings::decode(settings.as_slice()).map_err(|e| e.to_string())?;
                tracing::debug!("RssFeedFetcher load() called: {:?}", &settings);

                let user_agent = settings
                    .user_agent
                    .as_deref()
                    .unwrap_or("RssFeedFetcher/1.0");
                let timeout = settings.request_timeout.unwrap_or(30);

                let checker = RssFeedChecker::new(user_agent, timeout)
                    .map_err(|e| format!("Failed to initialize checker: {e}"))?;
                Ok::<_, String>((settings, Arc::new(checker)))
            })
            .await
            .map_err(|e| format!("plugin load task join error: {e}"))??;

        self.checker = Some(checker);
        self.settings = Some(settings);
        tracing::info!("RssFeedFetcher plugin loaded");
        Ok(())
    }

    async fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<String>,
    ) -> (Result<Vec<u8>, String>, HashMap<String, String>) {
        let checker = match self.checker.clone() {
            Some(checker) => checker,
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
            let args = RssCheckerArgs::decode(args.as_slice()).map_err(|e| e.to_string())?;

            if args.rss_url.is_empty() {
                return Err("rss_url is required".to_string());
            }

            let operation = async {
                checker
                    .fetch_and_parse(&args.rss_url)
                    .await
                    .map_err(|e| format!("RSS fetch failed: {e}"))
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

    fn runner_settings_proto(&self) -> String {
        include_str!("../protobuf/settings.proto").to_string()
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
        description: Some("Fetch and parse feed (RSS/Atom/JSON Feed) from URL".to_string()),
        output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming as i32,
        ..Default::default()
    }
}

register_plugin_v2!(RssFeedFetcherPlugin, RssFeedFetcherPlugin::new());

#[cfg(test)]
mod tests {
    use super::RssFeedFetcherPlugin;

    #[test]
    fn new_defers_runtime_creation() {
        assert!(RssFeedFetcherPlugin::new().rt.is_none());
    }
}
