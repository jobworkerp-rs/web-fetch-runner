use jobworkerp_plugin_abi::PluginV2;
use prost::Message;
use rss_feed_checker::checker::RssFeedChecker;
use rss_feed_checker::protobuf::{RssCheckerArgs, RssCheckerResult, RssCheckerSettings};
use rss_feed_checker::RssFeedFetcherPlugin;
use std::collections::HashMap;

#[test]
fn test_plugin_v2_method_schema_bytes() {
    let plugin = RssFeedFetcherPlugin::new();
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
    let mut plugin = RssFeedFetcherPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let result = rt.block_on(async {
        plugin
            .load(
                RssCheckerSettings {
                    request_timeout: Some(30),
                    user_agent: None,
                }
                .encode_to_vec(),
            )
            .await
            .unwrap();

        let args = RssCheckerArgs {
            rss_url: String::new(),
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

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_real_rss2_feed() {
    command_utils::util::tracing::tracing_init_test(tracing::Level::DEBUG);
    let checker = RssFeedChecker::new("TestAgent/1.0", 30).unwrap();
    let result = checker
        .fetch_and_parse("https://www.digital.go.jp/rss/news.xml")
        .await
        .unwrap();

    assert!(result.feed.is_some(), "feed should be present");
    let feed = result.feed.unwrap();
    assert!(
        !feed.title.unwrap_or_default().is_empty(),
        "feed title should not be empty"
    );
    assert!(!feed.links.is_empty(), "feed should have links");

    assert!(!result.entries.is_empty(), "entries should not be empty");
    for entry in &result.entries {
        tracing::debug!("{:?}", entry);
        assert!(!entry.id.is_empty(), "entry id should not be empty");
    }

    assert!(
        result.feed_type.starts_with("RSS"),
        "expected RSS format, got: {}",
        result.feed_type
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_atom_feed() {
    let checker = RssFeedChecker::new("TestAgent/1.0", 30).unwrap();
    let result = checker
        .fetch_and_parse("https://github.com/feed-rs/feed-rs/releases.atom")
        .await
        .unwrap();

    assert!(result.feed.is_some());
    assert_eq!(result.feed_type, "Atom", "should detect Atom format");

    let feed = result.feed.unwrap();
    assert!(feed.title.is_some(), "Atom feed should have title");
    assert!(
        feed.updated_timestamp.is_some(),
        "Atom feed should have updated timestamp"
    );
    assert!(!result.entries.is_empty(), "Atom feed should have entries");
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_nonexistent_url() {
    let checker = RssFeedChecker::new("TestAgent/1.0", 10).unwrap();
    let result = checker
        .fetch_and_parse("https://nonexistent-domain-12345.example/feed.rss")
        .await;
    assert!(result.is_err(), "should fail for nonexistent domain");
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_load_and_run() {
    let mut plugin = RssFeedFetcherPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = RssCheckerSettings {
            request_timeout: Some(30),
            user_agent: Some("E2ETestAgent/1.0".to_string()),
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = RssCheckerArgs {
            rss_url: "https://www.cao.go.jp/rss/news.rdf".to_string(),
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
    let decoded = RssCheckerResult::decode(result_bytes.as_slice()).unwrap();

    assert!(decoded.feed.is_some());
    assert!(!decoded.entries.is_empty());
    assert!(!decoded.feed_type.is_empty());
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_atom_feed() {
    let mut plugin = RssFeedFetcherPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = RssCheckerSettings {
            request_timeout: Some(30),
            user_agent: Some("E2ETestAgent/1.0".to_string()),
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = RssCheckerArgs {
            rss_url: "https://github.com/feed-rs/feed-rs/releases.atom".to_string(),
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
    let decoded = RssCheckerResult::decode(result_bytes.as_slice()).unwrap();

    assert_eq!(decoded.feed_type, "Atom");
    assert!(decoded.feed.is_some());
    assert!(!decoded.entries.is_empty());
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_podcast_rss() {
    let checker = RssFeedChecker::new("TestAgent/1.0", 30).unwrap();
    let result = checker
        .fetch_and_parse("https://www.nhk.or.jp/s-media/news/podcast/list/v1/all.xml")
        .await
        .unwrap();

    assert!(result.feed.is_some(), "feed should be present");
    let feed = result.feed.unwrap();
    assert!(
        !feed.title.unwrap_or_default().is_empty(),
        "podcast feed title should not be empty"
    );
    assert!(
        !result.entries.is_empty(),
        "podcast feed should have entries"
    );
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_empty_url_error() {
    let mut plugin = RssFeedFetcherPlugin::new();
    let rt = tokio::runtime::Runtime::new().unwrap();

    let result = rt.block_on(async {
        let settings = RssCheckerSettings {
            request_timeout: Some(30),
            user_agent: None,
        };
        plugin.load(settings.encode_to_vec()).await.unwrap();

        let args = RssCheckerArgs {
            rss_url: String::new(),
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
