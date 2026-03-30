use crate::error::{CrawlerError, CrawlerResult};
use net_utils::net::readability;

pub struct ReadabilityService;

impl ReadabilityService {
    pub fn new() -> Self {
        Self
    }

    pub async fn check_robots_txt_permission(&self, url: &str) -> CrawlerResult<bool> {
        match readability::readable_by_robots_txt(url, Some("Mozilla/5.0")).await {
            Ok(Some(allowed)) => Ok(allowed),
            Ok(None) => Ok(true),
            Err(e) => {
                tracing::warn!("Failed to check robots.txt for {}: {}", url, e);
                Ok(true)
            }
        }
    }

    pub async fn extract_content(&self, url: &str) -> CrawlerResult<String> {
        let product = readability::request_to_utf8(url, Some("Mozilla/5.0"), false)
            .await
            .map_err(|e| {
                CrawlerError::ExtractionFailed(format!("Readability extraction failed: {e}"))
            })?;
        Ok(product.text)
    }

    pub async fn extract_markdown(&self, url: &str) -> CrawlerResult<String> {
        let product = readability::request_to_utf8(url, Some("Mozilla/5.0"), false)
            .await
            .map_err(|e| {
                CrawlerError::ExtractionFailed(format!(
                    "Readability markdown extraction failed: {e}"
                ))
            })?;
        let html_processor = crate::web::HtmlProcessor::new();
        html_processor.html_to_markdown(&product.content)
    }

    pub fn extract_html(&self, html: &str, _url: &str) -> CrawlerResult<String> {
        self.clean_html_content(html)
    }

    pub fn clean_html(&self, html: &str) -> CrawlerResult<String> {
        self.clean_html_content(html)
    }

    fn clean_html_content(&self, html: &str) -> CrawlerResult<String> {
        let cleaned = html
            .replace(r"<script[^>]*>.*?</script>", "")
            .replace(r"<style[^>]*>.*?</style>", "")
            .replace(r"<!--.*?-->", "");

        let further_cleaned = cleaned
            .replace(r"<nav[^>]*>.*?</nav>", "")
            .replace(r"<footer[^>]*>.*?</footer>", "")
            .replace(r"<header[^>]*>.*?</header>", "")
            .replace(r"<aside[^>]*>.*?</aside>", "");

        Ok(further_cleaned)
    }
}

impl Default for ReadabilityService {
    fn default() -> Self {
        Self::new()
    }
}
