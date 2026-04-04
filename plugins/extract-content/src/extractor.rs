use crate::protobuf::{extract_content_settings::SelectorRule, ExtractContentResult};
use crawler_common::web::{
    webdriver_config_from_settings, ExtractWithSession, HtmlProcessor, HttpClient,
    ReadabilityService, SelectorType, WebDriverManager, WebdriverSettingsParams,
};
use crawler_common::{CrawlerError, CrawlerResult};
use net_utils::net::webdriver::UseWebDriver;

/// Fetch mode determines how HTML is retrieved from the target URL.
pub enum FetchMode {
    Http(HttpClient),
    WebDriver(WebDriverManager),
}

/// Extracts structured content from web pages using CSS/XPath selectors,
/// falling back to Readability+Markdown when no selectors are configured.
pub struct ContentExtractor {
    fetch_mode: FetchMode,
    selector_rule: Option<SelectorRule>,
    html_processor: HtmlProcessor,
    readability_service: ReadabilityService,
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
            readability_service: ReadabilityService::new(),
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
            readability_service: ReadabilityService::new(),
        })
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
        // 1. robots.txt check
        if !self
            .readability_service
            .check_robots_txt_permission(url)
            .await?
        {
            return Err(CrawlerError::Configuration(format!(
                "Access denied by robots.txt for URL: {url}"
            )));
        }

        // 2. Strategy dispatch based on fetch mode and selector availability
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
            self.html_processor
                .extract_title_from_meta(html)
                .or_else(|| self.html_processor.extract_title_from_h1(html))
                .unwrap_or_else(|| "Untitled".to_string())
        };

        let content = if !setting.content_selector.is_empty() {
            let st = convert_selector_type(setting.content_selector_type);
            let css = st
                .map(|s| s.to_css_selector(&setting.content_selector))
                .unwrap_or_else(|| setting.content_selector.clone());
            self.html_processor
                .extract_by_css_selector(html, &css)?
                .unwrap_or_else(|| "No content".to_string())
        } else {
            "No content".to_string()
        };

        let datetime = self.extract_datetime_http(html, setting)?;

        let tags = self.extract_tags_http(html, setting)?;

        // Handle next_page_selector for multi-page content
        let content = if let Some(ref next_page_selector) = setting.next_page_selector {
            if !next_page_selector.is_empty() {
                let st = convert_selector_type(setting.next_page_selector_type);
                if let Some(next_url) =
                    self.html_processor
                        .extract_link_href(html, next_page_selector, st)?
                {
                    let resolved = resolve_url(url, &next_url);
                    format!("{content}\n\n[Next page: {resolved}]")
                } else {
                    content
                }
            } else {
                content
            }
        } else {
            content
        };

        Ok(ExtractContentResult {
            url: url.to_string(),
            title,
            content,
            datetime,
            tags,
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
            // Title
            let title = if !setting.title_selector.is_empty() {
                let st =
                    convert_selector_type(setting.title_selector_type).unwrap_or(SelectorType::Css);
                manager
                    .extract_element_text(&session, &setting.title_selector, st)
                    .await?
            } else {
                // Fallback: get page source and extract from meta/h1
                let driver = session.webdriver.driver();
                let html: String = driver.source().await.map_err(CrawlerError::WebDriver)?;
                self.html_processor
                    .extract_title_from_meta(&html)
                    .or_else(|| self.html_processor.extract_title_from_h1(&html))
                    .unwrap_or_else(|| "Untitled".to_string())
            };

            // Content
            let content = if !setting.content_selector.is_empty() {
                let st = convert_selector_type(setting.content_selector_type)
                    .unwrap_or(SelectorType::Css);
                manager
                    .extract_element_text(&session, &setting.content_selector, st)
                    .await?
            } else {
                "No content".to_string()
            };

            // Datetime
            let datetime = self
                .extract_datetime_webdriver(manager, &session, setting)
                .await?;

            // Tags
            let tags = self
                .extract_tags_webdriver(manager, &session, setting)
                .await?;

            // Next page link (informational only)
            let content = if let Some(ref next_page_selector) = setting.next_page_selector {
                if !next_page_selector.is_empty() {
                    let st = convert_selector_type(setting.next_page_selector_type)
                        .unwrap_or(SelectorType::Css);
                    let next_href = manager
                        .extract_element_attribute(&session, next_page_selector, st, "href")
                        .await?;
                    if !next_href.is_empty() {
                        let resolved = resolve_url(url, &next_href);
                        format!("{content}\n\n[Next page: {resolved}]")
                    } else {
                        content
                    }
                } else {
                    content
                }
            } else {
                content
            };

            Ok(ExtractContentResult {
                url: url.to_string(),
                title,
                content,
                datetime,
                tags,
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
            self.html_processor
                .extract_title_from_meta(html)
                .or_else(|| self.html_processor.extract_title_from_h1(html))
                .unwrap_or_else(|| "Untitled".to_string())
        } else {
            title
        };

        Ok(ExtractContentResult {
            url: url.to_string(),
            title,
            content,
            datetime: chrono::Utc::now().timestamp(),
            tags: vec![],
        })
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

/// Resolve a potentially relative URL against a base URL.
fn resolve_url(base: &str, href: &str) -> String {
    match url::Url::parse(base) {
        Ok(base_url) => match base_url.join(href) {
            Ok(resolved) => resolved.to_string(),
            Err(_) => href.to_string(),
        },
        Err(_) => href.to_string(),
    }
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
    fn test_resolve_url_absolute() {
        let resolved = resolve_url("https://example.com/page", "https://other.com/page2");
        assert_eq!(resolved, "https://other.com/page2");
    }

    #[test]
    fn test_resolve_url_relative() {
        let resolved = resolve_url("https://example.com/articles/page1", "/articles/page2");
        assert_eq!(resolved, "https://example.com/articles/page2");
    }

    #[test]
    fn test_extract_default_with_html() {
        let extractor = ContentExtractor {
            fetch_mode: FetchMode::Http(HttpClient::new(None, None).unwrap()),
            selector_rule: None,
            html_processor: HtmlProcessor::new(),
            readability_service: ReadabilityService::new(),
        };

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
        let extractor = ContentExtractor {
            fetch_mode: FetchMode::Http(HttpClient::new(None, None).unwrap()),
            selector_rule: None,
            html_processor: HtmlProcessor::new(),
            readability_service: ReadabilityService::new(),
        };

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
