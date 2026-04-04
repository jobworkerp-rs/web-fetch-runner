use crate::protobuf::{
    result::ListingItemData,
    settings::{SelectorRule, SelectorType as ProtoSelectorType},
};
use crawler_common::web::{HttpClient, SelectorType, WebDriverManager};
use crawler_common::{CrawlerError, CrawlerResult};
use std::collections::HashSet;
use url::Url;

pub enum FetchMode {
    Http(HttpClient),
    WebDriver(WebDriverManager),
}

pub struct ListingPageCrawler {
    fetch_mode: FetchMode,
}

impl ListingPageCrawler {
    pub fn new(fetch_mode: FetchMode) -> Self {
        Self { fetch_mode }
    }

    /// Crawl listing pages with pagination support, deduplicating by link URL.
    pub async fn crawl(
        &self,
        url: &str,
        selector_rule: &SelectorRule,
        max_pages: i32,
        delay_ms: i32,
    ) -> CrawlerResult<(Vec<ListingItemData>, i32, Vec<String>)> {
        let mut all_items = Vec::new();
        let mut seen_links = HashSet::new();
        let mut crawled_urls = Vec::new();
        let mut current_url = url.to_string();

        for _ in 0..max_pages {
            crawled_urls.push(current_url.clone());

            let html = self.fetch_html(&current_url).await?;
            let items = self.extract_items_from_html(&html, &current_url, selector_rule)?;

            for item in items {
                if seen_links.insert(item.link.clone()) {
                    all_items.push(item);
                }
            }

            let next_url = self.extract_next_page_url(&html, &current_url, selector_rule)?;
            match next_url {
                Some(next) => {
                    if delay_ms > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms as u64)).await;
                    }
                    current_url = next;
                }
                None => break,
            }
        }

        let pages_crawled = crawled_urls.len() as i32;
        Ok((all_items, pages_crawled, crawled_urls))
    }

    async fn fetch_html(&self, url: &str) -> CrawlerResult<String> {
        match &self.fetch_mode {
            FetchMode::Http(client) => client.fetch_html(url).await,
            FetchMode::WebDriver(manager) => manager.extract_html(url).await,
        }
    }

    /// Extract listing items from HTML using scraper crate CSS selectors.
    fn extract_items_from_html(
        &self,
        html: &str,
        source_url: &str,
        rule: &SelectorRule,
    ) -> CrawlerResult<Vec<ListingItemData>> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);
        let container_css = convert_selector_to_css(
            rule.item_container_selector_type(),
            &rule.item_container_selector,
        );
        let container_selector = Selector::parse(&container_css).map_err(|_| {
            CrawlerError::InvalidSelector(format!("Invalid container selector: {}", container_css))
        })?;

        let mut items = Vec::new();
        for container in document.select(&container_selector) {
            match self.extract_item_from_element(&container, source_url, rule) {
                Ok(item) => items.push(item),
                Err(e) => {
                    tracing::warn!("Skipping container: {}", e);
                }
            }
        }
        Ok(items)
    }

    /// Extract a single listing item from an HTML element.
    fn extract_item_from_element(
        &self,
        container: &scraper::ElementRef,
        source_url: &str,
        rule: &SelectorRule,
    ) -> CrawlerResult<ListingItemData> {
        let title =
            extract_text_from_element(container, rule.title_selector_type(), &rule.title_selector)
                .unwrap_or_default();

        let raw_link = extract_attr_from_element(
            container,
            rule.link_selector_type(),
            &rule.link_selector,
            "href",
        )
        .unwrap_or_default();

        if title.is_empty() {
            return Err(CrawlerError::ExtractionFailed("Title is empty".to_string()));
        }
        if raw_link.is_empty() {
            return Err(CrawlerError::ExtractionFailed("Link is empty".to_string()));
        }

        let link = resolve_url(source_url, &raw_link)?;

        let description = rule
            .description_selector
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|sel| {
                extract_text_from_element(container, rule.description_selector_type(), sel)
            });

        let author = rule
            .author_selector
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|sel| extract_text_from_element(container, rule.author_selector_type(), sel));

        let thumbnail_url = rule
            .thumbnail_selector
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|sel| {
                extract_attr_from_element(container, rule.thumbnail_selector_type(), sel, "src")
            })
            .and_then(|raw| resolve_url(source_url, &raw).ok());

        let (published_timestamp, published_raw) = rule
            .datetime_selector
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|sel| {
                // Try datetime attribute first, then text content
                let raw_text = rule
                    .datetime_attribute
                    .as_deref()
                    .filter(|a| !a.is_empty())
                    .and_then(|attr| {
                        extract_attr_from_element(
                            container,
                            rule.datetime_selector_type(),
                            sel,
                            attr,
                        )
                    })
                    .or_else(|| {
                        extract_text_from_element(container, rule.datetime_selector_type(), sel)
                    });

                let timestamp = raw_text
                    .as_deref()
                    .and_then(|t| parse_datetime(t, rule.datetime_regex.as_deref()));

                (timestamp, raw_text)
            })
            .unwrap_or((None, None));

        let categories = rule
            .category_selector
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|sel| extract_all_text_from_element(container, rule.category_selector_type(), sel))
            .unwrap_or_default();

        Ok(ListingItemData {
            title,
            link,
            description,
            author,
            thumbnail_url,
            published_timestamp,
            published_raw,
            categories,
            source_url: source_url.to_string(),
        })
    }

    /// Extract the next page URL from pagination selector.
    fn extract_next_page_url(
        &self,
        html: &str,
        current_url: &str,
        rule: &SelectorRule,
    ) -> CrawlerResult<Option<String>> {
        let pagination_selector = match rule.pagination_selector.as_deref() {
            Some(sel) if !sel.is_empty() => sel,
            _ => return Ok(None),
        };

        use scraper::{Html, Selector};
        let document = Html::parse_document(html);
        let css = convert_selector_to_css(rule.pagination_selector_type(), pagination_selector);
        let selector = match Selector::parse(&css) {
            Ok(s) => s,
            Err(_) => return Ok(None),
        };

        if let Some(element) = document.select(&selector).next() {
            if let Some(href) = element.value().attr("href") {
                let resolved = resolve_url(current_url, href)?;
                return Ok(Some(resolved));
            }
        }

        Ok(None)
    }
}

/// Convert proto SelectorType enum + selector string to a CSS selector string.
fn convert_selector_to_css(selector_type: ProtoSelectorType, selector: &str) -> String {
    match convert_proto_selector(selector_type) {
        Some(st) => st.to_css_selector(selector),
        // Default to CSS if type is NONE
        None => selector.to_string(),
    }
}

/// Map proto SelectorType to crawler-common SelectorType.
fn convert_proto_selector(proto_type: ProtoSelectorType) -> Option<SelectorType> {
    SelectorType::from_i32(proto_type as i32)
}

/// Extract text from a sub-element within a container.
fn extract_text_from_element(
    container: &scraper::ElementRef,
    selector_type: ProtoSelectorType,
    selector: &str,
) -> Option<String> {
    use scraper::Selector;

    if selector.is_empty() {
        // Extract text from the container itself
        let text: String = container.text().collect::<Vec<_>>().join(" ");
        let trimmed = text.trim().to_string();
        return if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }

    let css = convert_selector_to_css(selector_type, selector);
    let sel = Selector::parse(&css).ok()?;
    let element = container.select(&sel).next()?;
    let text: String = element.text().collect::<Vec<_>>().join(" ");
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Extract all text entries from matching sub-elements.
fn extract_all_text_from_element(
    container: &scraper::ElementRef,
    selector_type: ProtoSelectorType,
    selector: &str,
) -> Vec<String> {
    use scraper::Selector;

    let css = convert_selector_to_css(selector_type, selector);
    let sel = match Selector::parse(&css) {
        Ok(s) => s,
        Err(_) => return vec![],
    };

    container
        .select(&sel)
        .filter_map(|el| {
            let text: String = el.text().collect::<Vec<_>>().join(" ");
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        })
        .collect()
}

/// Extract an attribute value from a sub-element.
fn extract_attr_from_element(
    container: &scraper::ElementRef,
    selector_type: ProtoSelectorType,
    selector: &str,
    attribute: &str,
) -> Option<String> {
    use scraper::Selector;

    if selector.is_empty() {
        return container.value().attr(attribute).map(|s| s.to_string());
    }

    let css = convert_selector_to_css(selector_type, selector);
    let sel = Selector::parse(&css).ok()?;
    let element = container.select(&sel).next()?;
    element.value().attr(attribute).map(|s| s.to_string())
}

/// Resolve a potentially relative URL against a base URL.
pub fn resolve_url(base_url: &str, url: &str) -> CrawlerResult<String> {
    if url.is_empty() {
        return Ok(url.to_string());
    }

    // Already absolute
    if url.starts_with("http://") || url.starts_with("https://") {
        return Ok(url.to_string());
    }

    // Protocol-relative URL
    if url.starts_with("//") {
        let base = Url::parse(base_url).map_err(|e| {
            CrawlerError::ExtractionFailed(format!("Invalid base URL '{}': {}", base_url, e))
        })?;
        return Ok(format!("{}:{}", base.scheme(), url));
    }

    // Relative path
    let base = Url::parse(base_url).map_err(|e| {
        CrawlerError::ExtractionFailed(format!("Invalid base URL '{}': {}", base_url, e))
    })?;
    let resolved = base.join(url).map_err(|e| {
        CrawlerError::ExtractionFailed(format!(
            "Failed to resolve URL '{}' against '{}': {}",
            url, base_url, e
        ))
    })?;

    Ok(resolved.to_string())
}

/// Parse a datetime string, optionally applying a regex to extract the date portion first.
pub fn parse_datetime(date_str: &str, regex_pattern: Option<&str>) -> Option<i64> {
    let text = if let Some(pattern) = regex_pattern.filter(|p| !p.is_empty()) {
        match regex::Regex::new(pattern) {
            Ok(re) => re
                .captures(date_str)
                .and_then(|caps| caps.get(1).or(caps.get(0)))
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| date_str.to_string()),
            Err(_) => date_str.to_string(),
        }
    } else {
        date_str.to_string()
    };

    parse_datetime_formats(&text)
}

/// Try multiple datetime formats.
fn parse_datetime_formats(date_str: &str) -> Option<i64> {
    use chrono::{DateTime, NaiveDate, NaiveDateTime};

    // Try RFC2822 first (common in web)
    if let Ok(dt) = DateTime::parse_from_rfc2822(date_str) {
        return Some(dt.timestamp());
    }
    // Try RFC3339 / ISO 8601
    if let Ok(dt) = DateTime::parse_from_rfc3339(date_str) {
        return Some(dt.timestamp());
    }

    let formats = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d",
        "%d/%m/%Y %H:%M:%S",
        "%d/%m/%Y",
        "%Y年%m月%d日",
        "%Y年%m月%d日 %H:%M",
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%dT%H:%M:%SZ",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d",
    ];

    for format in &formats {
        if let Ok(dt) = DateTime::parse_from_str(date_str, &format!("{format} %z")) {
            return Some(dt.timestamp());
        }
        if let Ok(naive_dt) = NaiveDateTime::parse_from_str(date_str, format) {
            return Some(naive_dt.and_utc().timestamp());
        }
        if let Ok(naive_date) = NaiveDate::parse_from_str(date_str, format) {
            if let Some(dt) = naive_date.and_hms_opt(0, 0, 0) {
                return Some(dt.and_utc().timestamp());
            }
        }
    }

    tracing::warn!("Failed to parse datetime: {}", date_str);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- URL resolution tests ---

    #[test]
    fn test_resolve_url_absolute() {
        let base = "https://example.com/page";
        assert_eq!(
            resolve_url(base, "https://other.com/path").unwrap(),
            "https://other.com/path"
        );
        assert_eq!(
            resolve_url(base, "http://other.com/path").unwrap(),
            "http://other.com/path"
        );
    }

    #[test]
    fn test_resolve_url_protocol_relative() {
        let base = "https://example.com/page";
        assert_eq!(
            resolve_url(base, "//cdn.example.com/image.jpg").unwrap(),
            "https://cdn.example.com/image.jpg"
        );
    }

    #[test]
    fn test_resolve_url_root_relative() {
        let base = "https://example.com/papers";
        assert_eq!(
            resolve_url(base, "/papers/123").unwrap(),
            "https://example.com/papers/123"
        );
    }

    #[test]
    fn test_resolve_url_path_relative() {
        let base = "https://example.com/papers/";
        assert_eq!(
            resolve_url(base, "detail/123").unwrap(),
            "https://example.com/papers/detail/123"
        );
    }

    #[test]
    fn test_resolve_url_parent_dir() {
        let base = "https://example.com/papers/category/";
        assert_eq!(
            resolve_url(base, "../other").unwrap(),
            "https://example.com/papers/other"
        );
    }

    #[test]
    fn test_resolve_url_empty() {
        let base = "https://example.com/page";
        assert_eq!(resolve_url(base, "").unwrap(), "");
    }

    #[test]
    fn test_resolve_url_invalid_base() {
        assert!(resolve_url("not-a-url", "/test").is_err());
    }

    #[test]
    fn test_resolve_url_with_query_params() {
        let base = "https://example.com/page";
        assert_eq!(
            resolve_url(base, "/search?page=2&sort=date").unwrap(),
            "https://example.com/search?page=2&sort=date"
        );
    }

    // --- Datetime parsing tests ---

    #[test]
    fn test_parse_datetime_rfc2822() {
        let ts = parse_datetime("Sat, 29 Mar 2025 10:00:00 +0000", None);
        assert!(ts.is_some());
        assert!(ts.unwrap() > 0);
    }

    #[test]
    fn test_parse_datetime_rfc3339() {
        let ts = parse_datetime("2025-03-29T10:00:00+00:00", None);
        assert!(ts.is_some());
    }

    #[test]
    fn test_parse_datetime_ymd() {
        let ts = parse_datetime("2025-03-29", None);
        assert!(ts.is_some());
    }

    #[test]
    fn test_parse_datetime_with_regex() {
        // Extract date from surrounding text
        let ts = parse_datetime(
            "Published: 2025-03-29 10:00:00 UTC",
            Some(r"(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})"),
        );
        assert!(ts.is_some());
    }

    #[test]
    fn test_parse_datetime_invalid() {
        assert!(parse_datetime("not-a-date", None).is_none());
    }

    #[test]
    fn test_parse_datetime_japanese() {
        let ts = parse_datetime("2025年03月29日", None);
        assert!(ts.is_some());
    }

    // --- HTML extraction tests ---

    #[test]
    fn test_extract_items_from_html() {
        let html = r#"
        <html><body>
            <div class="item">
                <h2 class="title">Article 1</h2>
                <a class="link" href="/articles/1">Read more</a>
                <p class="desc">Description 1</p>
                <span class="author">Author 1</span>
            </div>
            <div class="item">
                <h2 class="title">Article 2</h2>
                <a class="link" href="https://example.com/articles/2">Read more</a>
                <p class="desc">Description 2</p>
            </div>
        </body></html>
        "#;

        let rule = SelectorRule {
            item_container_selector: ".item".to_string(),
            item_container_selector_type: ProtoSelectorType::Css as i32,
            title_selector: ".title".to_string(),
            title_selector_type: ProtoSelectorType::Css as i32,
            link_selector: ".link".to_string(),
            link_selector_type: ProtoSelectorType::Css as i32,
            description_selector: Some(".desc".to_string()),
            description_selector_type: ProtoSelectorType::Css as i32,
            author_selector: Some(".author".to_string()),
            author_selector_type: ProtoSelectorType::Css as i32,
            datetime_selector: None,
            datetime_selector_type: ProtoSelectorType::None as i32,
            datetime_attribute: None,
            datetime_regex: None,
            category_selector: None,
            category_selector_type: ProtoSelectorType::None as i32,
            thumbnail_selector: None,
            thumbnail_selector_type: ProtoSelectorType::None as i32,
            pagination_selector: None,
            pagination_selector_type: ProtoSelectorType::None as i32,
        };

        let crawler =
            ListingPageCrawler::new(FetchMode::Http(HttpClient::new(None, None).unwrap()));
        let items = crawler
            .extract_items_from_html(html, "https://example.com/page", &rule)
            .unwrap();

        assert_eq!(items.len(), 2);

        assert_eq!(items[0].title, "Article 1");
        assert_eq!(items[0].link, "https://example.com/articles/1");
        assert_eq!(items[0].description, Some("Description 1".to_string()));
        assert_eq!(items[0].author, Some("Author 1".to_string()));

        assert_eq!(items[1].title, "Article 2");
        assert_eq!(items[1].link, "https://example.com/articles/2");
        assert_eq!(items[1].author, None);
    }

    #[test]
    fn test_extract_next_page_url() {
        let html = r#"
        <html><body>
            <a class="next-page" href="/page/2">Next</a>
        </body></html>
        "#;

        let rule = SelectorRule {
            item_container_selector: ".item".to_string(),
            item_container_selector_type: ProtoSelectorType::Css as i32,
            title_selector: ".title".to_string(),
            title_selector_type: ProtoSelectorType::Css as i32,
            link_selector: ".link".to_string(),
            link_selector_type: ProtoSelectorType::Css as i32,
            description_selector: None,
            description_selector_type: ProtoSelectorType::None as i32,
            author_selector: None,
            author_selector_type: ProtoSelectorType::None as i32,
            datetime_selector: None,
            datetime_selector_type: ProtoSelectorType::None as i32,
            datetime_attribute: None,
            datetime_regex: None,
            category_selector: None,
            category_selector_type: ProtoSelectorType::None as i32,
            thumbnail_selector: None,
            thumbnail_selector_type: ProtoSelectorType::None as i32,
            pagination_selector: Some(".next-page".to_string()),
            pagination_selector_type: ProtoSelectorType::Css as i32,
        };

        let crawler =
            ListingPageCrawler::new(FetchMode::Http(HttpClient::new(None, None).unwrap()));
        let next = crawler
            .extract_next_page_url(html, "https://example.com/page/1", &rule)
            .unwrap();

        assert_eq!(next, Some("https://example.com/page/2".to_string()));
    }

    #[test]
    fn test_extract_no_pagination() {
        let html = "<html><body><p>No pagination</p></body></html>";

        let rule = SelectorRule {
            item_container_selector: ".item".to_string(),
            item_container_selector_type: ProtoSelectorType::Css as i32,
            title_selector: ".title".to_string(),
            title_selector_type: ProtoSelectorType::Css as i32,
            link_selector: ".link".to_string(),
            link_selector_type: ProtoSelectorType::Css as i32,
            description_selector: None,
            description_selector_type: ProtoSelectorType::None as i32,
            author_selector: None,
            author_selector_type: ProtoSelectorType::None as i32,
            datetime_selector: None,
            datetime_selector_type: ProtoSelectorType::None as i32,
            datetime_attribute: None,
            datetime_regex: None,
            category_selector: None,
            category_selector_type: ProtoSelectorType::None as i32,
            thumbnail_selector: None,
            thumbnail_selector_type: ProtoSelectorType::None as i32,
            pagination_selector: None,
            pagination_selector_type: ProtoSelectorType::None as i32,
        };

        let crawler =
            ListingPageCrawler::new(FetchMode::Http(HttpClient::new(None, None).unwrap()));
        let next = crawler
            .extract_next_page_url(html, "https://example.com/page", &rule)
            .unwrap();

        assert_eq!(next, None);
    }

    #[test]
    fn test_extract_items_with_categories_and_thumbnail() {
        let html = r#"
        <html><body>
            <article class="card">
                <h3 class="card-title">ML Paper</h3>
                <a class="card-link" href="/papers/42">View</a>
                <img class="thumb" src="/images/thumb42.jpg" />
                <span class="cat">AI</span>
                <span class="cat">ML</span>
                <time class="date" datetime="2025-03-29T10:00:00Z">Mar 29</time>
            </article>
        </body></html>
        "#;

        let rule = SelectorRule {
            item_container_selector: "article.card".to_string(),
            item_container_selector_type: ProtoSelectorType::Css as i32,
            title_selector: ".card-title".to_string(),
            title_selector_type: ProtoSelectorType::Css as i32,
            link_selector: ".card-link".to_string(),
            link_selector_type: ProtoSelectorType::Css as i32,
            description_selector: None,
            description_selector_type: ProtoSelectorType::None as i32,
            author_selector: None,
            author_selector_type: ProtoSelectorType::None as i32,
            datetime_selector: Some(".date".to_string()),
            datetime_selector_type: ProtoSelectorType::Css as i32,
            datetime_attribute: Some("datetime".to_string()),
            datetime_regex: None,
            category_selector: Some(".cat".to_string()),
            category_selector_type: ProtoSelectorType::Css as i32,
            thumbnail_selector: Some(".thumb".to_string()),
            thumbnail_selector_type: ProtoSelectorType::Css as i32,
            pagination_selector: None,
            pagination_selector_type: ProtoSelectorType::None as i32,
        };

        let crawler =
            ListingPageCrawler::new(FetchMode::Http(HttpClient::new(None, None).unwrap()));
        let items = crawler
            .extract_items_from_html(html, "https://example.com/papers", &rule)
            .unwrap();

        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.title, "ML Paper");
        assert_eq!(item.link, "https://example.com/papers/42");
        assert_eq!(
            item.thumbnail_url,
            Some("https://example.com/images/thumb42.jpg".to_string())
        );
        assert_eq!(item.categories, vec!["AI", "ML"]);
        assert!(item.published_timestamp.is_some());
        assert_eq!(item.published_raw, Some("2025-03-29T10:00:00Z".to_string()));
    }
}
