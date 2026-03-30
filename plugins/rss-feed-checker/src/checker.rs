use crate::protobuf::{
    rss_checker_result::{EntryData, FeedData, LinkData, MediaData},
    RssCheckerResult,
};
use crawler_common::rss::FeedClientManager;
use crawler_common::CrawlerResult;
use feed_rs::model::{Entry, Feed, FeedType, Link, MediaObject};
use std::time::Duration;

pub struct RssFeedChecker {
    client: FeedClientManager,
}

impl RssFeedChecker {
    pub fn new(user_agent: &str, timeout_secs: u32) -> CrawlerResult<Self> {
        let timeout = Duration::from_secs(timeout_secs as u64);
        let connect_timeout = Duration::from_secs(10);
        let client = FeedClientManager::new(user_agent, timeout, connect_timeout)?;
        Ok(Self { client })
    }

    pub async fn fetch_and_parse(&self, url: &str) -> CrawlerResult<RssCheckerResult> {
        let bytes = self.client.fetch_feed_bytes(url).await?;
        let feed = feed_rs::parser::parse(&bytes[..]).map_err(|e| {
            crawler_common::CrawlerError::RssProcessing(format!("Feed parse error: {e}"))
        })?;

        let feed_type = format_feed_type(&feed.feed_type);
        let feed_data = Self::convert_feed(&feed);
        let entries = feed.entries.iter().map(Self::convert_entry).collect();

        Ok(RssCheckerResult {
            feed: Some(feed_data),
            entries,
            feed_type,
        })
    }

    fn convert_feed(feed: &Feed) -> FeedData {
        FeedData {
            id: feed.id.clone(),
            title: feed.title.as_ref().map(|t| t.content.clone()),
            description: feed.description.as_ref().map(|t| t.content.clone()),
            language: feed.language.clone(),
            logo_url: feed.logo.as_ref().map(|img| img.uri.clone()),
            icon_url: feed.icon.as_ref().map(|img| img.uri.clone()),
            ttl: feed.ttl,
            updated_timestamp: feed.updated.map(|dt| dt.timestamp()),
            published_timestamp: feed.published.map(|dt| dt.timestamp()),
            links: feed.links.iter().map(convert_link).collect(),
            authors: feed.authors.iter().map(|p| p.name.clone()).collect(),
            categories: feed.categories.iter().map(|c| c.term.clone()).collect(),
        }
    }

    fn convert_entry(entry: &Entry) -> EntryData {
        EntryData {
            id: entry.id.clone(),
            title: entry.title.as_ref().map(|t| t.content.clone()),
            summary: entry.summary.as_ref().map(|t| t.content.clone()),
            content: entry.content.as_ref().and_then(|c| c.body.clone()),
            links: entry.links.iter().map(convert_link).collect(),
            authors: entry.authors.iter().map(|p| p.name.clone()).collect(),
            categories: entry.categories.iter().map(|c| c.term.clone()).collect(),
            published_timestamp: entry.published.map(|dt| dt.timestamp()),
            updated_timestamp: entry.updated.map(|dt| dt.timestamp()),
            media: entry.media.iter().flat_map(convert_media).collect(),
            source: entry.source.clone(),
            language: entry.language.clone(),
        }
    }
}

fn convert_link(link: &Link) -> LinkData {
    LinkData {
        href: link.href.clone(),
        rel: link.rel.clone(),
        media_type: link.media_type.clone(),
        title: link.title.clone(),
        length: link.length.map(|l| l as i64),
    }
}

fn convert_media(media: &MediaObject) -> Vec<MediaData> {
    media
        .content
        .iter()
        .map(|c| MediaData {
            url: c.url.as_ref().map(|u| u.to_string()),
            content_type: c.content_type.as_ref().map(|m| m.to_string()),
            length: c.size.map(|s| s as i64),
            title: media.title.as_ref().map(|t| t.content.clone()),
        })
        .collect()
}

fn format_feed_type(ft: &FeedType) -> String {
    match ft {
        FeedType::Atom => "Atom".to_string(),
        FeedType::JSON => "JSON".to_string(),
        FeedType::RSS0 => "RSS0".to_string(),
        FeedType::RSS1 => "RSS1".to_string(),
        FeedType::RSS2 => "RSS2".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_feed_type() {
        assert_eq!(format_feed_type(&FeedType::RSS2), "RSS2");
        assert_eq!(format_feed_type(&FeedType::Atom), "Atom");
        assert_eq!(format_feed_type(&FeedType::JSON), "JSON");
        assert_eq!(format_feed_type(&FeedType::RSS1), "RSS1");
        assert_eq!(format_feed_type(&FeedType::RSS0), "RSS0");
    }

    #[test]
    fn test_parse_rss2_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <link>https://example.com</link>
    <description>A test feed</description>
    <language>en</language>
    <ttl>60</ttl>
    <item>
      <title>First Post</title>
      <link>https://example.com/1</link>
      <description>Description 1</description>
      <pubDate>Sat, 29 Mar 2025 10:00:00 +0000</pubDate>
      <category>Tech</category>
      <category>Rust</category>
      <enclosure url="https://example.com/audio.mp3" length="12345" type="audio/mpeg"/>
    </item>
    <item>
      <title>Second Post</title>
      <link>https://example.com/2</link>
    </item>
  </channel>
</rss>"#;

        let feed = feed_rs::parser::parse(xml.as_bytes()).unwrap();
        let feed_data = RssFeedChecker::convert_feed(&feed);
        let entries: Vec<EntryData> = feed
            .entries
            .iter()
            .map(RssFeedChecker::convert_entry)
            .collect();

        assert_eq!(feed_data.title.as_deref(), Some("Test Feed"));
        assert_eq!(feed_data.description.as_deref(), Some("A test feed"));
        assert_eq!(feed_data.language.as_deref(), Some("en"));
        assert_eq!(feed_data.ttl, Some(60));
        assert!(!feed_data.links.is_empty());

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title.as_deref(), Some("First Post"));
        assert!(entries[0].published_timestamp.is_some());
        assert_eq!(entries[0].categories, vec!["Tech", "Rust"]);

        // Enclosure becomes media
        assert!(!entries[0].media.is_empty());
        let media = &entries[0].media[0];
        assert_eq!(media.url.as_deref(), Some("https://example.com/audio.mp3"));
        assert_eq!(media.content_type.as_deref(), Some("audio/mpeg"));

        assert_eq!(entries[1].title.as_deref(), Some("Second Post"));
    }

    #[test]
    fn test_parse_atom_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Atom Test Feed</title>
  <id>urn:uuid:test-feed</id>
  <updated>2025-03-29T10:00:00Z</updated>
  <link href="https://example.com" rel="alternate"/>
  <author><name>Test Author</name></author>
  <entry>
    <title>Atom Entry</title>
    <id>urn:uuid:entry-1</id>
    <updated>2025-03-29T10:00:00Z</updated>
    <published>2025-03-28T10:00:00Z</published>
    <link href="https://example.com/atom-1" rel="alternate"/>
    <summary>An Atom entry summary</summary>
    <content type="html">&lt;p&gt;Full content here&lt;/p&gt;</content>
    <category term="Atom"/>
    <author><name>Entry Author</name></author>
  </entry>
</feed>"#;

        let feed = feed_rs::parser::parse(xml.as_bytes()).unwrap();
        assert!(matches!(feed.feed_type, FeedType::Atom));

        let feed_data = RssFeedChecker::convert_feed(&feed);
        assert_eq!(feed_data.title.as_deref(), Some("Atom Test Feed"));
        assert_eq!(feed_data.id, "urn:uuid:test-feed");
        assert!(feed_data.updated_timestamp.is_some());
        assert_eq!(feed_data.authors, vec!["Test Author"]);

        let entries: Vec<EntryData> = feed
            .entries
            .iter()
            .map(RssFeedChecker::convert_entry)
            .collect();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, "urn:uuid:entry-1");
        assert_eq!(entry.title.as_deref(), Some("Atom Entry"));
        assert_eq!(entry.summary.as_deref(), Some("An Atom entry summary"));
        assert!(entry.content.is_some());
        assert!(entry.published_timestamp.is_some());
        assert!(entry.updated_timestamp.is_some());
        assert_eq!(entry.categories, vec!["Atom"]);
        assert_eq!(entry.authors, vec!["Entry Author"]);
        assert!(!entry.links.is_empty());
        assert_eq!(entry.links[0].rel.as_deref(), Some("alternate"));
    }

    #[test]
    fn test_convert_link() {
        let link = Link {
            href: "https://example.com".to_string(),
            rel: Some("alternate".to_string()),
            media_type: Some("text/html".to_string()),
            href_lang: None,
            title: Some("Example".to_string()),
            length: Some(1024),
        };
        let ld = convert_link(&link);
        assert_eq!(ld.href, "https://example.com");
        assert_eq!(ld.rel.as_deref(), Some("alternate"));
        assert_eq!(ld.media_type.as_deref(), Some("text/html"));
        assert_eq!(ld.title.as_deref(), Some("Example"));
        assert_eq!(ld.length, Some(1024));
    }

    #[test]
    fn test_empty_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Empty Feed</title>
    <link>https://example.com</link>
    <description>No items</description>
  </channel>
</rss>"#;

        let feed = feed_rs::parser::parse(xml.as_bytes()).unwrap();
        let feed_data = RssFeedChecker::convert_feed(&feed);
        let entries: Vec<EntryData> = feed
            .entries
            .iter()
            .map(RssFeedChecker::convert_entry)
            .collect();

        assert_eq!(feed_data.title.as_deref(), Some("Empty Feed"));
        assert!(entries.is_empty());
    }
}
