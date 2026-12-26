use crate::protobuf::{extract_content_settings::SelectorRule, ExtractContentResult};
use crawler_common::web::{
    webdriver_config_from_settings, ExtractWithSession, HtmlProcessor, HttpClient, RobotsTxtPolicy,
    SelectorType, WebDriverManager, WebdriverSettingsParams,
};
use crawler_common::{CrawlerError, CrawlerResult};
use net_utils::net::webdriver::UseWebDriver;

/// Fetch mode determines how HTML is retrieved from the target URL.
pub enum FetchMode {
    Http(HttpClient),
    WebDriver(WebDriverManager),
}

/// Extracts structured content from web pages using CSS/XPath selectors.
/// Readability+Markdown is used for the whole page when there is no selector rule,
/// and for the body alone when the rule has no content selector.
pub struct ContentExtractor {
    fetch_mode: FetchMode,
    selector_rule: Option<SelectorRule>,
    html_processor: HtmlProcessor,
    robots_txt_policy: RobotsTxtPolicy,
}

impl ContentExtractor {
    pub fn new_http(
        user_agent: Option<&str>,
        timeout_seconds: Option<u32>,
        selector_rule: Option<SelectorRule>,
    ) -> CrawlerResult<Self> {
        let client = HttpClient::new(user_agent, timeout_seconds)?;
        Ok(Self {
            fetch_mode: FetchMode::Http(client),
            selector_rule,
            html_processor: HtmlProcessor::new(),
            robots_txt_policy: RobotsTxtPolicy::default(),
        })
    }

    pub async fn new_webdriver(
        wd_params: &WebdriverSettingsParams<'_>,
        selector_rule: Option<SelectorRule>,
    ) -> CrawlerResult<Self> {
        let config = webdriver_config_from_settings(wd_params);
        let manager = WebDriverManager::new(config).await?;
        Ok(Self {
            fetch_mode: FetchMode::WebDriver(manager),
            selector_rule,
            html_processor: HtmlProcessor::new(),
            robots_txt_policy: RobotsTxtPolicy::default(),
        })
    }

    /// Enable or disable the robots.txt check performed before each fetch.
    pub fn with_robots_txt_check(mut self, enabled: bool) -> Self {
        self.robots_txt_policy = RobotsTxtPolicy::new(enabled);
        self
    }

    pub fn selector_rule(&self) -> Option<&SelectorRule> {
        self.selector_rule.as_ref()
    }

    /// Extract content using the stored selector_rule (from settings).
    pub async fn extract_content(&self, url: &str) -> CrawlerResult<ExtractContentResult> {
        self.extract_content_with_selector(url, self.selector_rule.as_ref())
            .await
    }

    /// Extract content using the given selector_rule (supports per-call override).
    pub async fn extract_content_with_selector(
        &self,
        url: &str,
        selector_rule: Option<&SelectorRule>,
    ) -> CrawlerResult<ExtractContentResult> {
        self.robots_txt_policy.ensure_allowed(url).await?;

        if let Some(setting) = selector_rule {
            match &self.fetch_mode {
                FetchMode::Http(client) => {
                    let html = client.fetch_html(url).await?;
                    self.extract_with_selectors_http(&html, url, setting)
                }
                FetchMode::WebDriver(manager) => {
                    self.extract_with_selectors_webdriver(url, manager, setting)
                        .await
                }
            }
        } else {
            // Default strategy: Readability + Markdown
            let html = self.fetch_html(url).await?;
            self.extract_default(&html, url)
        }
    }

    async fn fetch_html(&self, url: &str) -> CrawlerResult<String> {
        match &self.fetch_mode {
            FetchMode::Http(client) => client.fetch_html(url).await,
            FetchMode::WebDriver(manager) => manager.extract_html(url).await,
        }
    }

    /// HTTP mode extraction using CSS selectors via HtmlProcessor.
    fn extract_with_selectors_http(
        &self,
        html: &str,
        url: &str,
        setting: &SelectorRule,
    ) -> CrawlerResult<ExtractContentResult> {
        let title = if !setting.title_selector.is_empty() {
            let st = convert_selector_type(setting.title_selector_type);
            let css = st
                .map(|s| s.to_css_selector(&setting.title_selector))
                .unwrap_or_else(|| setting.title_selector.clone());
            self.html_processor
                .extract_by_css_selector(html, &css)?
                .unwrap_or_else(|| "No title".to_string())
        } else {
            self.infer_title(html)
        };

        let content = if !setting.content_selector.is_empty() {
            let st = convert_selector_type(setting.content_selector_type);
            let css = st
                .map(|s| s.to_css_selector(&setting.content_selector))
                .unwrap_or_else(|| setting.content_selector.clone());
            self.html_processor
                .extract_by_css_selector(html, &css)?
                .unwrap_or_default()
        } else {
            self.extract_default(html, url)?.content
        };

        let datetime = self.extract_datetime_http(html, setting)?;

        let tags = self.extract_tags_http(html, setting)?;

        let next_page_url = match setting.next_page_selector.as_deref() {
            Some(selector) if !selector.is_empty() => {
                let st = convert_selector_type(setting.next_page_selector_type);
                self.html_processor
                    .extract_link_href(html, selector, st)?
                    .and_then(|href| resolve_next_page(url, &href))
            }
            _ => None,
        };

        Ok(ExtractContentResult {
            url: url.to_string(),
            title,
            content,
            datetime,
            tags,
            next_page_url,
        })
    }

    fn extract_datetime_http(&self, html: &str, setting: &SelectorRule) -> CrawlerResult<i64> {
        if let Some(ref datetime_selector) = setting.datetime_selector {
            if !datetime_selector.is_empty() {
                let st = convert_selector_type(setting.datetime_selector_type);

                // Extract from attribute if specified
                if let Some(ref attr_name) = setting.datetime_attribute {
                    if !attr_name.is_empty() {
                        let css = st
                            .map(|s| s.to_css_selector(datetime_selector))
                            .unwrap_or_else(|| datetime_selector.clone());
                        if let Some(attr_value) = self
                            .html_processor
                            .extract_attribute_by_css(html, &css, attr_name)?
                        {
                            return Ok(parse_datetime_string(&attr_value, &setting.datetime_regex));
                        }
                    }
                }

                // Extract from text
                let css = st
                    .map(|s| s.to_css_selector(datetime_selector))
                    .unwrap_or_else(|| datetime_selector.clone());
                if let Some(text) = self.html_processor.extract_by_css_selector(html, &css)? {
                    return Ok(parse_datetime_string(&text, &setting.datetime_regex));
                }
            }
        }
        Ok(chrono::Utc::now().timestamp())
    }

    fn extract_tags_http(&self, html: &str, setting: &SelectorRule) -> CrawlerResult<Vec<String>> {
        if let Some(ref tags_selector) = setting.tags_selector {
            if !tags_selector.is_empty() {
                let st = convert_selector_type(setting.tags_selector_type);
                let css = st
                    .map(|s| s.to_css_selector(tags_selector))
                    .unwrap_or_else(|| tags_selector.clone());
                // Extract all matching elements' text
                return extract_all_text_by_css(&self.html_processor, html, &css);
            }
        }
        Ok(vec![])
    }

    /// WebDriver mode extraction using ExtractWithSession trait.
    async fn extract_with_selectors_webdriver(
        &self,
        url: &str,
        manager: &WebDriverManager,
        setting: &SelectorRule,
    ) -> CrawlerResult<ExtractContentResult> {
        let (session, shutdown_receiver) = manager.navigate_to(url).await?;

        let result = async {
            // Scripts can change the page at any time, so the title and body
            // defaults share one snapshot. It is not read when both selectors are set.
            let html = if setting.title_selector.is_empty() || setting.content_selector.is_empty() {
                let driver = session.webdriver.driver();
                driver.source().await.map_err(CrawlerError::WebDriver)?
            } else {
                String::new()
            };

            // Title
            let title = if !setting.title_selector.is_empty() {
                let st =
                    convert_selector_type(setting.title_selector_type).unwrap_or(SelectorType::Css);
                manager
                    .extract_element_text(&session, &setting.title_selector, st)
                    .await?
            } else {
                self.infer_title(&html)
            };

            // Content
            let content = if !setting.content_selector.is_empty() {
                let st = convert_selector_type(setting.content_selector_type)
                    .unwrap_or(SelectorType::Css);
                // Callers read an empty content as "the page has no body", so a lookup
                // that failed must not end up as one.
                manager
                    .find_element_text(&session, &setting.content_selector, st)
                    .await?
                    .unwrap_or_default()
            } else {
                self.extract_default(&html, url)?.content
            };

            // Datetime
            let datetime = self
                .extract_datetime_webdriver(manager, &session, setting)
                .await?;

            // Tags
            let tags = self
                .extract_tags_webdriver(manager, &session, setting)
                .await?;

            // Next page link
            let next_page_url = match setting.next_page_selector.as_deref() {
                Some(selector) if !selector.is_empty() => {
                    let st = convert_selector_type(setting.next_page_selector_type)
                        .unwrap_or(SelectorType::Css);
                    let href = manager
                        .extract_element_attribute(&session, selector, st, "href")
                        .await?;
                    resolve_next_page(url, &href)
                }
                _ => None,
            };

            Ok(ExtractContentResult {
                url: url.to_string(),
                title,
                content,
                datetime,
                tags,
                next_page_url,
            })
        }
        .await;

        drop(session);
        let _ = manager.wait_for_session_cleanup(shutdown_receiver).await;

        result
    }

    async fn extract_datetime_webdriver(
        &self,
        manager: &WebDriverManager,
        session: &crawler_common::web::WebDriverSession<'_>,
        setting: &SelectorRule,
    ) -> CrawlerResult<i64> {
        if let Some(ref datetime_selector) = setting.datetime_selector {
            if !datetime_selector.is_empty() {
                let st = convert_selector_type(setting.datetime_selector_type)
                    .unwrap_or(SelectorType::Css);

                // Attribute extraction
                if let Some(ref attr_name) = setting.datetime_attribute {
                    if !attr_name.is_empty() {
                        let attr_value = manager
                            .extract_element_attribute(session, datetime_selector, st, attr_name)
                            .await?;
                        if !attr_value.is_empty() {
                            return Ok(parse_datetime_string(&attr_value, &setting.datetime_regex));
                        }
                    }
                }

                // Text extraction
                let text = manager
                    .extract_element_text(session, datetime_selector, st)
                    .await?;
                if !text.is_empty() {
                    return Ok(parse_datetime_string(&text, &setting.datetime_regex));
                }
            }
        }
        Ok(chrono::Utc::now().timestamp())
    }

    async fn extract_tags_webdriver(
        &self,
        manager: &WebDriverManager,
        session: &crawler_common::web::WebDriverSession<'_>,
        setting: &SelectorRule,
    ) -> CrawlerResult<Vec<String>> {
        if let Some(ref tags_selector) = setting.tags_selector {
            if !tags_selector.is_empty() {
                let st =
                    convert_selector_type(setting.tags_selector_type).unwrap_or(SelectorType::Css);
                return manager
                    .extract_elements_text(session, tags_selector, st)
                    .await;
            }
        }
        Ok(vec![])
    }

    /// Default extraction: Readability + Markdown fallback.
    fn extract_default(&self, html: &str, url: &str) -> CrawlerResult<ExtractContentResult> {
        let (title, content) = self.html_processor.html_to_readable_markdown(html, url)?;

        let title = if title.is_empty() {
            self.infer_title(html)
        } else {
            title
        };

        Ok(ExtractContentResult {
            url: url.to_string(),
            title,
            content,
            datetime: chrono::Utc::now().timestamp(),
            tags: vec![],
            next_page_url: None,
        })
    }

    fn infer_title(&self, html: &str) -> String {
        self.html_processor
            .extract_title_from_meta(html)
            .or_else(|| self.html_processor.extract_title_from_h1(html))
            .unwrap_or_else(|| "Untitled".to_string())
    }
}

/// Convert proto SelectorType enum (i32) to crawler-common SelectorType.
fn convert_selector_type(proto_type: i32) -> Option<SelectorType> {
    SelectorType::from_i32(proto_type)
}

/// Parse a datetime string, optionally applying a regex to extract the date portion.
fn parse_datetime_string(datetime_str: &str, regex_pattern: &Option<String>) -> i64 {
    let processed_str = if let Some(pattern) = regex_pattern {
        match regex::Regex::new(pattern) {
            Ok(re) => re
                .find(datetime_str)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| datetime_str.to_string()),
            Err(e) => {
                tracing::warn!("Invalid datetime regex '{}': {}", pattern, e);
                datetime_str.to_string()
            }
        }
    } else {
        datetime_str.to_string()
    };

    let formats = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%SZ",
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%d",
        "%d/%m/%Y",
        "%m/%d/%Y",
    ];

    for format in &formats {
        if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(&processed_str, format) {
            return parsed.and_utc().timestamp();
        }
        if let Ok(parsed) = chrono::NaiveDate::parse_from_str(&processed_str, format) {
            if let Some(dt) = parsed.and_hms_opt(0, 0, 0) {
                return dt.and_utc().timestamp();
            }
        }
    }

    // Try chrono's DateTime parser for RFC 3339 / ISO 8601 with timezone
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(&processed_str) {
        return parsed.timestamp();
    }

    tracing::warn!(
        "Failed to parse datetime: '{}', using current time",
        processed_str
    );
    chrono::Utc::now().timestamp()
}

/// Absolute URL of a next page link. A blank href would resolve to the page itself.
fn resolve_next_page(page_url: &str, href: &str) -> Option<String> {
    if href.trim().is_empty() {
        return None;
    }
    let next_page = url::Url::parse(page_url).ok()?.join(href).ok()?;
    Some(next_page.into())
}

/// Extract text from all elements matching a CSS selector.
fn extract_all_text_by_css(
    _processor: &HtmlProcessor,
    html: &str,
    css_selector: &str,
) -> CrawlerResult<Vec<String>> {
    use scraper::{Html, Selector};

    let document = Html::parse_document(html);
    let selector = Selector::parse(css_selector).map_err(|_| {
        CrawlerError::InvalidSelector(format!("Invalid CSS selector: {css_selector}"))
    })?;

    let mut texts = Vec::new();
    for el in document.select(&selector) {
        let text: String = el.text().collect::<Vec<_>>().join(" ");
        let trimmed = text.trim().to_string();
        if !trimmed.is_empty() {
            texts.push(trimmed);
        }
    }

    Ok(texts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protobuf::extract_content_settings::SelectorType as ProtoSelectorType;

    #[test]
    fn test_parse_datetime_iso8601() {
        let ts = parse_datetime_string("2024-01-15 10:30:00", &None);
        assert!(ts > 0);

        let dt = chrono::DateTime::from_timestamp(ts, 0).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2024-01-15");
    }

    #[test]
    fn test_parse_datetime_with_regex() {
        let ts = parse_datetime_string(
            "Published on 2024-03-20 at noon",
            &Some(r"\d{4}-\d{2}-\d{2}".to_string()),
        );
        assert!(ts > 0);

        let dt = chrono::DateTime::from_timestamp(ts, 0).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2024-03-20");
    }

    #[test]
    fn test_parse_datetime_rfc3339() {
        let ts = parse_datetime_string("2024-06-01T12:00:00Z", &None);
        assert!(ts > 0);

        let dt = chrono::DateTime::from_timestamp(ts, 0).unwrap();
        assert_eq!(
            dt.format("%Y-%m-%dT%H:%M:%S").to_string(),
            "2024-06-01T12:00:00"
        );
    }

    #[test]
    fn test_parse_datetime_invalid_returns_current() {
        let now_before = chrono::Utc::now().timestamp();
        let ts = parse_datetime_string("not a date", &None);
        let now_after = chrono::Utc::now().timestamp();
        assert!(ts >= now_before && ts <= now_after);
    }

    #[test]
    fn test_convert_selector_type() {
        assert!(convert_selector_type(0).is_none());
        assert_eq!(convert_selector_type(1), Some(SelectorType::Id));
        assert_eq!(convert_selector_type(3), Some(SelectorType::Css));
        assert_eq!(convert_selector_type(4), Some(SelectorType::Xpath));
        assert!(convert_selector_type(99).is_none());
    }

    #[test]
    fn test_resolve_next_page() {
        let page = "https://example.com/articles/page1";
        for (href, expected) in [
            ("https://other.com/page2", Some("https://other.com/page2")),
            (
                "/articles/page2",
                Some("https://example.com/articles/page2"),
            ),
            ("?p=2", Some("https://example.com/articles/page1?p=2")),
            ("", None),
            (" \n", None),
            ("http://", None),
        ] {
            assert_eq!(resolve_next_page(page, href).as_deref(), expected, "{href}");
        }
    }

    #[test]
    fn test_extract_default_with_html() {
        let extractor = ContentExtractor::new_http(None, None, None).unwrap();

        let html = r#"
        <html>
        <head><title>Test Page</title><meta property="og:title" content="OG Title" /></head>
        <body>
            <h1>Hello World</h1>
            <p>This is test content.</p>
        </body>
        </html>"#;

        let result = extractor
            .extract_default(html, "https://example.com/test")
            .unwrap();
        assert_eq!(result.url, "https://example.com/test");
        assert!(!result.title.is_empty());
        assert!(!result.content.is_empty());
    }

    #[test]
    fn test_extract_with_selectors_http() {
        let extractor = ContentExtractor::new_http(None, None, None).unwrap();

        let html = r#"
        <html>
        <head><title>Test</title></head>
        <body>
            <h1 class="title">Article Title</h1>
            <div class="content"><p>Article body text here.</p></div>
            <time class="date" datetime="2024-06-15T10:00:00Z">June 15, 2024</time>
            <div class="tags"><span class="tag">rust</span><span class="tag">web</span></div>
        </body>
        </html>"#;

        let setting = SelectorRule {
            title_selector: ".title".to_string(),
            title_selector_type: ProtoSelectorType::Css as i32,
            content_selector: ".content".to_string(),
            content_selector_type: ProtoSelectorType::Css as i32,
            datetime_selector: Some(".date".to_string()),
            datetime_selector_type: ProtoSelectorType::Css as i32,
            datetime_attribute: Some("datetime".to_string()),
            datetime_regex: None,
            next_page_selector: None,
            next_page_selector_type: ProtoSelectorType::None as i32,
            tags_selector: Some(".tag".to_string()),
            tags_selector_type: ProtoSelectorType::Css as i32,
        };

        let result = extractor
            .extract_with_selectors_http(html, "https://example.com/article", &setting)
            .unwrap();

        assert_eq!(result.url, "https://example.com/article");
        assert_eq!(result.title, "Article Title");
        assert!(result.content.contains("Article body text here."));
        assert_eq!(result.tags, vec!["rust", "web"]);

        // Datetime should be parsed from attribute
        let dt = chrono::DateTime::from_timestamp(result.datetime, 0).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2024-06-15");
    }

    const ARTICLE_PAGE_HTML: &str = include_str!("../tests/fixtures/article.html");
    const ARTICLE_URL: &str = "https://example.com/articles/1";

    fn extract_article(rule: &SelectorRule) -> ExtractContentResult {
        ContentExtractor::new_http(None, None, None)
            .unwrap()
            .extract_with_selectors_http(ARTICLE_PAGE_HTML, ARTICLE_URL, rule)
            .unwrap()
    }

    fn default_article_body() -> String {
        let content = ContentExtractor::new_http(None, None, None)
            .unwrap()
            .extract_default(ARTICLE_PAGE_HTML, ARTICLE_URL)
            .unwrap()
            .content;
        assert!(content.contains("First paragraph"), "{content}");
        assert!(!content.contains("Latest News"), "{content}");
        content
    }

    #[test]
    fn test_empty_selector_rule_uses_default_body() {
        // Callers fill unset optional selectors with empty strings.
        let rule = SelectorRule {
            datetime_selector: Some(String::new()),
            datetime_attribute: Some(String::new()),
            datetime_regex: Some(String::new()),
            next_page_selector: Some(String::new()),
            tags_selector: Some(String::new()),
            ..Default::default()
        };

        let result = extract_article(&rule);

        assert_eq!(result.content, default_article_body());
        assert_eq!(result.title, "Open Graph Title");
        assert!(result.tags.is_empty());
    }

    #[test]
    fn test_empty_content_selector_keeps_other_selectors() {
        let rule = SelectorRule {
            title_selector: "headline".to_string(),
            title_selector_type: ProtoSelectorType::ClassName as i32,
            datetime_selector: Some(".published".to_string()),
            datetime_attribute: Some("datetime".to_string()),
            tags_selector: Some(".tag".to_string()),
            ..Default::default()
        };

        let result = extract_article(&rule);

        assert_eq!(result.content, default_article_body());
        assert_eq!(result.title, "Selected Headline");
        assert_eq!(
            result.datetime,
            chrono::DateTime::parse_from_rfc3339("2024-06-15T10:00:00Z")
                .unwrap()
                .timestamp()
        );
        assert_eq!(result.tags, vec!["rust", "web"]);
    }

    #[test]
    fn test_next_page_url_is_separate_from_content() {
        let extract_next = |selector: &str| {
            extract_article(&SelectorRule {
                next_page_selector: Some(selector.to_string()),
                ..Default::default()
            })
        };

        let matched = extract_next(".next");
        assert_eq!(
            matched.next_page_url.as_deref(),
            Some("https://example.com/articles/2")
        );
        assert_eq!(matched.content, default_article_body());

        // No match, a match without href, and no selector.
        for selector in [".missing", ".headline", ""] {
            assert_eq!(extract_next(selector).next_page_url, None, "{selector}");
        }
    }

    #[test]
    fn test_content_selector_is_not_replaced_by_default_body() {
        let with_content_selector = |selector: &str| {
            extract_article(&SelectorRule {
                content_selector: selector.to_string(),
                ..Default::default()
            })
            .content
        };

        assert_eq!(with_content_selector(".headline"), "Selected Headline");
        // Falling back here would hide a selector that no longer matches the site.
        assert_eq!(with_content_selector(".missing"), "");
    }

    #[test]
    fn test_page_without_content_has_empty_body() {
        let html =
            r#"<html><head><title>App</title></head><body><div id="root"></div></body></html>"#;
        let extractor = ContentExtractor::new_http(None, None, None).unwrap();

        let without_rule = extractor.extract_default(html, ARTICLE_URL).unwrap();
        let empty_rule = extractor
            .extract_with_selectors_http(html, ARTICLE_URL, &SelectorRule::default())
            .unwrap();

        for result in [without_rule, empty_rule] {
            assert_eq!(result.title, "App");
            assert_eq!(result.content, "");
        }
    }

    #[test]
    fn test_extract_all_text_by_css() {
        let processor = HtmlProcessor::new();
        let html = r#"<div><span class="tag">a</span><span class="tag">b</span><span class="tag">c</span></div>"#;
        let tags = extract_all_text_by_css(&processor, html, ".tag").unwrap();
        assert_eq!(tags, vec!["a", "b", "c"]);
    }

    #[test]
    fn test_args_to_settings_selector_rule_roundtrip() {
        use crate::protobuf::extract_content_args::SelectorRule as ArgsSelectorRule;
        use crate::protobuf::extract_content_args::SelectorType as ArgsSelectorType;
        use prost::Message;

        // Verify that args::SelectorRule and settings::SelectorRule are binary-compatible
        let args_rule = ArgsSelectorRule {
            title_selector: "h1.title".to_string(),
            title_selector_type: ArgsSelectorType::Css as i32,
            content_selector: "div.body".to_string(),
            content_selector_type: ArgsSelectorType::Css as i32,
            datetime_selector: Some(".date".to_string()),
            datetime_selector_type: ArgsSelectorType::Css as i32,
            datetime_attribute: Some("datetime".to_string()),
            datetime_regex: Some(r"\d{4}-\d{2}-\d{2}".to_string()),
            next_page_selector: Some(".next-page".to_string()),
            next_page_selector_type: ArgsSelectorType::Css as i32,
            tags_selector: Some(".tag".to_string()),
            tags_selector_type: ArgsSelectorType::Css as i32,
        };

        let bytes = args_rule.encode_to_vec();
        let settings_rule = SelectorRule::decode(bytes.as_slice()).unwrap();

        assert_eq!(settings_rule.title_selector, "h1.title");
        assert_eq!(
            settings_rule.title_selector_type,
            ProtoSelectorType::Css as i32
        );
        assert_eq!(settings_rule.content_selector, "div.body");
        assert_eq!(
            settings_rule.content_selector_type,
            ProtoSelectorType::Css as i32
        );
        assert_eq!(settings_rule.datetime_selector, Some(".date".to_string()));
        assert_eq!(
            settings_rule.datetime_attribute,
            Some("datetime".to_string())
        );
        assert_eq!(
            settings_rule.datetime_regex,
            Some(r"\d{4}-\d{2}-\d{2}".to_string())
        );
        assert_eq!(
            settings_rule.next_page_selector,
            Some(".next-page".to_string())
        );
        assert_eq!(settings_rule.tags_selector, Some(".tag".to_string()));
    }
}
