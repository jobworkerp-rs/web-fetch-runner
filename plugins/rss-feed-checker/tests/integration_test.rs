use prost::Message;
use rss_feed_checker::checker::RssFeedChecker;
use rss_feed_checker::protobuf::{RssCheckerArgs, RssCheckerResult, RssCheckerSettings};
use std::collections::HashMap;

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_real_rss2_feed() {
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
        assert!(!entry.id.is_empty(), "entry id should not be empty");
    }

    // feed_type should indicate RSS format
    assert!(
        result.feed_type.starts_with("RSS"),
        "expected RSS format, got: {}",
        result.feed_type
    );
    println!(
        "RSS feed: {} entries, type={}",
        result.entries.len(),
        result.feed_type
    );
}

#[tokio::test]
#[ignore] // Requires network access
async fn test_fetch_atom_feed() {
    let checker = RssFeedChecker::new("TestAgent/1.0", 30).unwrap();
    // GitHub releases Atom feed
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

    let entry = &result.entries[0];
    assert!(!entry.id.is_empty());
    assert!(entry.title.is_some());
    assert!(entry.updated_timestamp.is_some());
    println!(
        "Atom feed: title='{}', {} entries",
        feed.title.unwrap_or_default(),
        result.entries.len()
    );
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
    let mut plugin = rss_feed_checker::load_multi_method_plugin();

    let settings = RssCheckerSettings {
        request_timeout: Some(30),
        user_agent: Some("E2ETestAgent/1.0".to_string()),
    };
    plugin.load(settings.encode_to_vec()).unwrap();

    let args = RssCheckerArgs {
        rss_url: "https://www.cao.go.jp/rss/news.rdf".to_string(),
    };
    let (result, _metadata) = plugin.run(args.encode_to_vec(), HashMap::new(), Some("run"));
    let result_bytes = result.unwrap();
    let decoded = RssCheckerResult::decode(result_bytes.as_slice()).unwrap();

    assert!(decoded.feed.is_some());
    assert!(!decoded.entries.is_empty());
    assert!(!decoded.feed_type.is_empty());
    println!(
        "E2E: {} entries, type={}, feed='{}'",
        decoded.entries.len(),
        decoded.feed_type,
        decoded.feed.unwrap().title.unwrap_or_default()
    );
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_atom_feed() {
    let mut plugin = rss_feed_checker::load_multi_method_plugin();

    let settings = RssCheckerSettings {
        request_timeout: Some(30),
        user_agent: Some("E2ETestAgent/1.0".to_string()),
    };
    plugin.load(settings.encode_to_vec()).unwrap();

    let args = RssCheckerArgs {
        rss_url: "https://github.com/feed-rs/feed-rs/releases.atom".to_string(),
    };
    let (result, _) = plugin.run(args.encode_to_vec(), HashMap::new(), Some("run"));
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
    println!("Podcast feed_type: {}", result.feed_type);
    println!("Podcast title: {:?}", feed.title);
    println!("Podcast entries: {}", result.entries.len());
    assert!(
        !feed.title.unwrap_or_default().is_empty(),
        "podcast feed title should not be empty"
    );
    assert!(
        !result.entries.is_empty(),
        "podcast feed should have entries"
    );

    // Podcast entries should have media (enclosures)
    let entry = &result.entries[0];
    println!("First entry title: {:?}", entry.title);
    println!("First entry links: {}", entry.links.len());
    println!("First entry media: {}", entry.media.len());
    if !entry.media.is_empty() {
        let media = &entry.media[0];
        println!(
            "  media url={:?} type={:?} len={:?}",
            media.url, media.content_type, media.length
        );
        assert!(
            media.url.is_some(),
            "podcast media should have URL (enclosure)"
        );
        assert!(
            media.content_type.is_some(),
            "podcast media should have content type"
        );
    }
}

#[test]
#[ignore] // Requires network access
fn test_plugin_e2e_empty_url_error() {
    let mut plugin = rss_feed_checker::load_multi_method_plugin();

    let settings = RssCheckerSettings {
        request_timeout: Some(30),
        user_agent: None,
    };
    plugin.load(settings.encode_to_vec()).unwrap();

    let args = RssCheckerArgs {
        rss_url: String::new(),
    };
    let (result, _) = plugin.run(args.encode_to_vec(), HashMap::new(), Some("run"));
    assert!(result.is_err(), "empty URL should produce error");
}
