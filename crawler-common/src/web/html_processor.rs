use url::Url;

use crate::error::{CrawlerError, CrawlerResult};
use crate::web::SelectorType;

/// HTML processing utilities.
/// Provides CSS selector and simplified XPath-based HTML element extraction.
pub struct HtmlProcessor;

impl HtmlProcessor {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_by_css_selector(
        &self,
        html: &str,
        selector: &str,
    ) -> CrawlerResult<Option<String>> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);
        let css_selector = Selector::parse(selector).map_err(|_| {
            CrawlerError::InvalidSelector(format!("Invalid CSS selector: {selector}"))
        })?;

        if let Some(element) = document.select(&css_selector).next() {
            let text = element.text().collect::<Vec<_>>().join(" ");
            Ok(Some(text.trim().to_string()))
        } else {
            Ok(None)
        }
    }

    /// Simplified XPath extraction via CSS conversion.
    /// Only basic patterns like `//div[@class='foo']` are supported.
    pub fn extract_by_xpath(&self, html: &str, xpath: &str) -> CrawlerResult<Option<String>> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);
        let css_selector = SelectorType::Xpath.to_css_selector(xpath);

        let result = match Selector::parse(&css_selector) {
            Ok(sel) => {
                let element = document.select(&sel).next();
                Ok(element.map(|e| e.text().collect::<Vec<_>>().join(" ")))
            }
            Err(_) => {
                tracing::warn!("Failed to parse XPath as CSS selector: {}", xpath);
                Ok(None)
            }
        };
        result
    }

    pub fn extract_by_selector(
        &self,
        html: &str,
        selector: &str,
        selector_type: Option<SelectorType>,
    ) -> CrawlerResult<Option<String>> {
        match selector_type {
            Some(SelectorType::Xpath) => self.extract_by_xpath(html, selector),
            _ => self.extract_by_css_selector(html, selector),
        }
    }

    /// Extract HTML attribute value using CSS selector.
    pub fn extract_attribute_by_css(
        &self,
        html: &str,
        selector: &str,
        attribute: &str,
    ) -> CrawlerResult<Option<String>> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);
        let css_selector = Selector::parse(selector).map_err(|_| {
            CrawlerError::InvalidSelector(format!("Invalid CSS selector: {selector}"))
        })?;

        if let Some(element) = document.select(&css_selector).next() {
            Ok(element.value().attr(attribute).map(|s| s.to_string()))
        } else {
            Ok(None)
        }
    }

    /// Extract href from a link element found by selector.
    pub fn extract_link_href(
        &self,
        html: &str,
        selector: &str,
        selector_type: Option<SelectorType>,
    ) -> CrawlerResult<Option<String>> {
        let css = match selector_type {
            Some(st) => st.to_css_selector(selector),
            None => selector.to_string(),
        };
        self.extract_attribute_by_css(html, &css, "href")
    }

    pub fn extract_title_from_meta(&self, html: &str) -> Option<String> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);

        // og:title first
        if let Ok(selector) = Selector::parse(r#"meta[property="og:title"]"#) {
            if let Some(element) = document.select(&selector).next() {
                if let Some(content) = element.value().attr("content") {
                    return Some(content.to_string());
                }
            }
        }

        // <title> tag
        if let Ok(selector) = Selector::parse("title") {
            if let Some(element) = document.select(&selector).next() {
                let title = element.text().collect::<Vec<_>>().join(" ");
                return Some(title.trim().to_string());
            }
        }

        None
    }

    pub fn extract_title_from_h1(&self, html: &str) -> Option<String> {
        use scraper::{Html, Selector};

        let document = Html::parse_document(html);

        if let Ok(selector) = Selector::parse("h1") {
            if let Some(element) = document.select(&selector).next() {
                let title = element.text().collect::<Vec<_>>().join(" ");
                return Some(title.trim().to_string());
            }
        }

        None
    }

    pub fn html_to_markdown(&self, html: &str) -> CrawlerResult<String> {
        let markdown = html2md::parse_html(html);
        Ok(markdown)
    }

    pub fn html_to_readable(&self, html: &str, url: &str) -> CrawlerResult<(String, String)> {
        let u = Url::parse(url)
            .map_err(|e| CrawlerError::ExtractionFailed(format!("Invalid URL: {url} - {e}")))?;
        let cleaned = readability::extractor::extract(&mut html.as_bytes(), &u)
            .map_err(|e| CrawlerError::Extraction(format!("Readability extraction failed: {e}")))?;
        Ok((cleaned.title, cleaned.content))
    }

    pub fn html_to_readable_markdown(
        &self,
        html: &str,
        url: &str,
    ) -> CrawlerResult<(String, String)> {
        let u = Url::parse(url)
            .map_err(|e| CrawlerError::ExtractionFailed(format!("Invalid URL: {url} - {e}")))?;
        let cleaned = readability::extractor::extract(&mut html.as_bytes(), &u)
            .map_err(|e| CrawlerError::Extraction(format!("Readability extraction failed: {e}")))?;
        Ok((
            cleaned.title,
            self.html_to_markdown(cleaned.content.as_str())?,
        ))
    }

    pub fn html_to_readable_text(&self, html: &str, url: &str) -> CrawlerResult<(String, String)> {
        let u = Url::parse(url)
            .map_err(|e| CrawlerError::ExtractionFailed(format!("Invalid URL: {url} - {e}")))?;
        let cleaned = readability::extractor::extract(&mut html.as_bytes(), &u)
            .map_err(|e| CrawlerError::Extraction(format!("Readability extraction failed: {e}")))?;
        Ok((cleaned.title, cleaned.text))
    }
}

impl Default for HtmlProcessor {
    fn default() -> Self {
        Self::new()
    }
}
