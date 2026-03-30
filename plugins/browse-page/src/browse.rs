use crate::protobuf::BrowsePageResult;
use crawler_common::web::{
    ContentProcessor, ExtractionType, HttpClient, ReadabilityService, WebDriverManager,
};
use crawler_common::CrawlerResult;

pub enum FetchMode {
    Http(HttpClient),
    WebDriver(WebDriverManager),
}

pub struct PageBrowser {
    fetch_mode: FetchMode,
    content_processor: ContentProcessor,
    readability_service: ReadabilityService,
}

impl PageBrowser {
    pub fn new_http(user_agent: Option<&str>, timeout_seconds: Option<i32>) -> CrawlerResult<Self> {
        let client = HttpClient::new(user_agent, timeout_seconds.map(|t| t as u32))?;
        Ok(Self {
            fetch_mode: FetchMode::Http(client),
            content_processor: ContentProcessor::new(),
            readability_service: ReadabilityService::new(),
        })
    }

    pub async fn new_webdriver(
        config: net_utils::net::webdriver::WebDriverConfig,
    ) -> CrawlerResult<Self> {
        let manager = WebDriverManager::new(config).await?;
        Ok(Self {
            fetch_mode: FetchMode::WebDriver(manager),
            content_processor: ContentProcessor::new(),
            readability_service: ReadabilityService::new(),
        })
    }

    pub async fn browse_page(
        &self,
        url: &str,
        extraction_type: ExtractionType,
        with_screenshot: bool,
    ) -> CrawlerResult<BrowsePageResult> {
        // Validate screenshot is only available in WebDriver mode
        if with_screenshot && matches!(self.fetch_mode, FetchMode::Http(_)) {
            return Err(crawler_common::CrawlerError::Configuration(
                "Screenshots are only supported in WebDriver mode".to_string(),
            ));
        }

        // Check robots.txt permission
        let allowed = self
            .readability_service
            .check_robots_txt_permission(url)
            .await?;
        if !allowed {
            return Err(crawler_common::CrawlerError::ExtractionFailed(format!(
                "robots.txt disallows access to {url}"
            )));
        }

        let (html, screenshot_bytes) = match &self.fetch_mode {
            FetchMode::Http(client) => {
                let html = client.fetch_html(url).await?;
                (html, None)
            }
            FetchMode::WebDriver(manager) => {
                let html = manager.extract_html(url).await?;
                let screenshot = if with_screenshot {
                    Some(manager.take_screenshot(url).await?)
                } else {
                    None
                };
                (html, screenshot)
            }
        };

        let (title, body) = self
            .content_processor
            .extract_content(&html, url, extraction_type)?;

        let screenshot = screenshot_bytes.map(|bytes| {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(bytes)
        });

        Ok(BrowsePageResult {
            url: url.to_string(),
            title,
            body,
            screenshot,
        })
    }
}

pub fn convert_extraction_type(proto_type: i32) -> ExtractionType {
    ExtractionType::from(proto_type)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    #[test]
    fn test_convert_extraction_type_values() {
        assert_eq!(convert_extraction_type(0), ExtractionType::None);
        assert_eq!(
            convert_extraction_type(1),
            ExtractionType::TextWithReadability
        );
        assert_eq!(
            convert_extraction_type(2),
            ExtractionType::HtmlWithReadability
        );
        assert_eq!(
            convert_extraction_type(3),
            ExtractionType::MdWithReadability
        );
        assert_eq!(convert_extraction_type(4), ExtractionType::Markdown);
    }

    #[test]
    fn test_convert_extraction_type_unknown_defaults_to_none() {
        assert_eq!(convert_extraction_type(99), ExtractionType::None);
        assert_eq!(convert_extraction_type(-1), ExtractionType::None);
    }

    #[test]
    fn test_browse_page_result_roundtrip() {
        let result = BrowsePageResult {
            url: "https://example.com".to_string(),
            title: "Example".to_string(),
            body: "<p>Hello</p>".to_string(),
            screenshot: Some("base64data".to_string()),
        };
        let encoded = result.encode_to_vec();
        let decoded = BrowsePageResult::decode(encoded.as_slice()).unwrap();
        assert_eq!(decoded.url, "https://example.com");
        assert_eq!(decoded.title, "Example");
        assert_eq!(decoded.body, "<p>Hello</p>");
        assert_eq!(decoded.screenshot, Some("base64data".to_string()));
    }

    #[test]
    fn test_browse_page_result_without_screenshot() {
        let result = BrowsePageResult {
            url: "https://example.com".to_string(),
            title: "Test".to_string(),
            body: "content".to_string(),
            screenshot: None,
        };
        let encoded = result.encode_to_vec();
        let decoded = BrowsePageResult::decode(encoded.as_slice()).unwrap();
        assert!(decoded.screenshot.is_none());
    }

    #[test]
    fn test_new_http_default_settings() {
        let browser = PageBrowser::new_http(None, None);
        assert!(browser.is_ok());
        let browser = browser.unwrap();
        assert!(matches!(browser.fetch_mode, FetchMode::Http(_)));
    }

    #[test]
    fn test_new_http_custom_settings() {
        let browser = PageBrowser::new_http(Some("TestAgent/1.0"), Some(60));
        assert!(browser.is_ok());
    }
}
