pub mod checker;

pub mod protobuf {
    include!(concat!(env!("OUT_DIR"), "/rss_feed_checker.rs"));
}

use anyhow::Result;
use checker::RssFeedChecker;
use jobworkerp_client::plugins::MultiMethodPluginRunner;
use prost::Message;
use protobuf::{RssCheckerArgs, RssCheckerSettings};
use std::alloc::System;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

#[global_allocator]
static ALLOCATOR: System = System;

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn load_multi_method_plugin() -> Box<dyn MultiMethodPluginRunner + Send + Sync> {
    Box::new(RssFeedFetcherPlugin::new())
}

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn free_multi_method_plugin(ptr: Box<dyn MultiMethodPluginRunner + Send + Sync>) {
    drop(ptr);
}

pub struct RssFeedFetcherPlugin {
    rt: Option<tokio::runtime::Runtime>,
    settings: Option<RssCheckerSettings>,
    checker: Option<RssFeedChecker>,
    canceled: AtomicBool,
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
            canceled: AtomicBool::new(false),
        }
    }

    fn runtime(&self) -> Result<&tokio::runtime::Runtime> {
        self.rt
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))
    }
}

impl MultiMethodPluginRunner for RssFeedFetcherPlugin {
    fn name(&self) -> String {
        "RssFeedFetcher".to_string()
    }

    fn description(&self) -> String {
        "Fetch and parse feeds (RSS 2.0/1.0/0.x, Atom, JSON Feed) from URL, returning structured feed and entry data".to_string()
    }

    fn load(&mut self, settings: Vec<u8>) -> Result<()> {
        let settings = RssCheckerSettings::decode(settings.as_slice())?;
        tracing::debug!("RssFeedFetcher load() called: {:?}", &settings);

        let rt = tokio::runtime::Runtime::new()
            .map_err(|e| anyhow::anyhow!("Failed to create tokio runtime: {e}"))?;

        let user_agent = settings
            .user_agent
            .as_deref()
            .unwrap_or("RssFeedFetcher/1.0");
        let timeout = settings.request_timeout.unwrap_or(30);

        let checker = RssFeedChecker::new(user_agent, timeout)
            .map_err(|e| anyhow::anyhow!("Failed to initialize checker: {e}"))?;

        self.rt = Some(rt);
        self.checker = Some(checker);
        self.settings = Some(settings);
        tracing::info!("RssFeedFetcher plugin loaded");
        Ok(())
    }

    fn run(
        &mut self,
        args: Vec<u8>,
        _metadata: HashMap<String, String>,
        _using: Option<&str>,
    ) -> (Result<Vec<u8>>, HashMap<String, String>) {
        let result = (|| -> Result<Vec<u8>> {
            let args = RssCheckerArgs::decode(args.as_slice())?;

            if args.rss_url.is_empty() {
                return Err(anyhow::anyhow!("rss_url is required"));
            }

            let checker = self
                .checker
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Plugin not loaded. Call load() first."))?;

            let rt = self.runtime()?;
            let result = rt
                .block_on(checker.fetch_and_parse(&args.rss_url))
                .map_err(|e| anyhow::anyhow!("RSS fetch failed: {e}"))?;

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
                description: Some("Fetch and parse feed (RSS/Atom/JSON Feed) from URL".to_string()),
                output_type: jobworkerp_client::jobworkerp::data::StreamingOutputType::NonStreaming
                    as i32,
                ..Default::default()
            },
        );
        map
    }

    fn settings_schema(&self) -> String {
        jobworkerp_client::schema_to_json_string!(RssCheckerSettings, "settings_schema")
    }
}
