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
        // Non-CommonMark mode emits table header cells as plain text instead of
        // wrapping them in bold markers.
        Ok(fast_html2md::rewrite_html(html, false))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn to_markdown(html: &str) -> String {
        HtmlProcessor::new().html_to_markdown(html).unwrap()
    }

    /// Whether `md` marks `text` as a heading of `level` (1 or 2). Both ATX
    /// (`# text`) and setext (`text` underlined with `=` / `-`) styles count, so
    /// the tests pin the conversion's meaning rather than one library's style.
    fn has_heading(md: &str, text: &str, level: usize) -> bool {
        let atx = format!("{} {text}", "#".repeat(level));
        let underline = if level == 1 { '=' } else { '-' };
        let lines: Vec<&str> = md.lines().map(str::trim).collect();
        lines.iter().any(|l| *l == atx)
            || lines
                .windows(2)
                .any(|w| w[0] == text && !w[1].is_empty() && w[1].chars().all(|c| c == underline))
    }

    #[test]
    fn html_to_markdown_converts_headings_and_paragraphs() {
        let md = to_markdown("<h1>Title</h1><h2>Section</h2><p>Body text.</p>");
        assert!(has_heading(&md, "Title", 1), "{md}");
        assert!(has_heading(&md, "Section", 2), "{md}");
        assert!(md.contains("Body text."), "{md}");
    }

    #[test]
    fn html_to_markdown_converts_links_and_emphasis() {
        let md = to_markdown(
            r#"<p>See <a href="https://example.com/doc">the doc</a> and <strong>bold</strong> <em>it</em>.</p>"#,
        );
        assert!(md.contains("[the doc](https://example.com/doc)"), "{md}");
        assert!(md.contains("**bold**"), "{md}");
        assert!(md.contains("*it*") || md.contains("_it_"), "{md}");
    }

    #[test]
    fn html_to_markdown_converts_lists() {
        let md = to_markdown("<ul><li>first</li><li>second</li></ul>");
        let items: Vec<&str> = md
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with(['*', '-']))
            .collect();
        assert_eq!(items.len(), 2, "{md}");
        assert!(
            items[0].ends_with("first") && items[1].ends_with("second"),
            "{md}"
        );
    }

    #[test]
    fn html_to_markdown_drops_tags_and_keeps_text_of_full_document() {
        let md = to_markdown(
            "<html><head><title>T</title></head><body><div><p>Only text</p></div></body></html>",
        );
        assert!(md.contains("Only text"), "{md}");
        assert!(!md.contains("<div>") && !md.contains("<p>"), "{md}");
    }

    #[test]
    fn html_to_markdown_handles_empty_input() {
        let md = to_markdown("");
        assert!(md.trim().is_empty(), "{md}");
    }
}
