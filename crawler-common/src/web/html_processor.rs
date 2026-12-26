use readability::extractor::Product;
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
        let readable = extract_readable(html, url)?;
        Ok((readable.title, readable.content))
    }

    pub fn html_to_readable_markdown(
        &self,
        html: &str,
        url: &str,
    ) -> CrawlerResult<(String, String)> {
        let readable = extract_readable(html, url)?;
        Ok((readable.title, self.html_to_markdown(&readable.content)?))
    }

    pub fn html_to_readable_text(&self, html: &str, url: &str) -> CrawlerResult<(String, String)> {
        let readable = extract_readable(html, url)?;
        Ok((readable.title, readable.text))
    }
}

/// Run Readability on a page and keep only what is inside its `<body>`.
fn extract_readable(html: &str, url: &str) -> CrawlerResult<Product> {
    let u = Url::parse(url)
        .map_err(|e| CrawlerError::ExtractionFailed(format!("Invalid URL: {url} - {e}")))?;
    let mut product = readability::extractor::extract(&mut html.as_bytes(), &u)
        .map_err(|e| CrawlerError::Extraction(format!("Readability extraction failed: {e}")))?;

    // Readability returns the whole document when no element stands out as the main
    // content, and it can also pick <html> itself. Both include <head>, which would
    // make the <title> part of the body.
    if includes_head(&product.content) {
        let document = scraper::Html::parse_document(&product.content);
        // A <frameset> page has no <body>.
        (product.content, product.text) = document
            .root_element()
            .child_elements()
            .find(|element| element.value().name() == "body")
            .map(|body| (body.inner_html(), body.text().collect()))
            .unwrap_or_default();
    }
    Ok(product)
}

/// Whether serialized Readability content starts at or above the `<head>` element.
fn includes_head(content: &str) -> bool {
    // "<head" alone would also match <header>.
    ["<!DOCTYPE", "<html", "<head>", "<head "]
        .iter()
        .any(|prefix| content.starts_with(prefix))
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

    const PAGE_URL: &str = "https://example.com/articles/1";

    /// Title and the body in every Readability format: Markdown, HTML and text.
    fn readable(html: &str) -> (String, [String; 3]) {
        let processor = HtmlProcessor::new();
        let (title, markdown) = processor.html_to_readable_markdown(html, PAGE_URL).unwrap();
        let (_, content) = processor.html_to_readable(html, PAGE_URL).unwrap();
        let (_, text) = processor.html_to_readable_text(html, PAGE_URL).unwrap();
        (title, [markdown, content, text])
    }

    #[test]
    fn readable_body_is_empty_when_readability_finds_no_content() {
        for html in [
            r#"<!DOCTYPE html><html><head><title>App</title></head><body><div id="root"></div><script>var a = 1;</script></body></html>"#,
            r#"<html lang="en"><head prefix="og: https://ogp.me/ns#"><title>App</title></head><body><noscript>Enable JavaScript.</noscript></body></html>"#,
            r#"<html><head><title>App</title></head><frameset><frame src="/a"></frameset></html>"#,
            r#"<html><head><title>App</title></head><body><h1>App</h1><form><label>User</label><input name="u"><button>Sign in</button></form></body></html>"#,
        ] {
            let (title, bodies) = readable(html);
            assert_eq!(title, "App", "{html}");
            assert_eq!(bodies, ["", "", ""], "{html}");
        }
    }

    #[test]
    fn readable_body_ignores_indentation_and_comments_around_the_document() {
        let prologue = "<?xml version=\"1.0\"?>\n<!-- before doctype -->\n<!DOCTYPE html>\n<!-- before html -->\n<html>\n  <!-- before head -->\n  <head>\n    <title>App</title>\n  </head>\n  <!-- before body -->\n";

        let (title, bodies) = readable(&format!(
            "{prologue}  <body>\n    <!-- root -->\n    <div id=\"root\">\n    </div>\n    <script>var a = 1;</script>\n  </body>\n</html>\n<!-- end -->\n"
        ));
        assert_eq!(title, "App");
        assert_eq!(bodies, ["", "", ""]);

        // The body class makes Readability pick <html>, whose first child is a comment.
        let (_, bodies) = readable(&format!(
            "{prologue}  <body class=\"comments-open\">\n    <p>A paragraph that is long enough to be a candidate, really.</p>\n  </body>\n</html>\n"
        ));
        for body in &bodies {
            assert!(!body.contains("App"), "{body}");
            assert!(body.contains("A paragraph that is long enough"), "{body}");
        }
    }

    #[test]
    fn readable_body_excludes_title_when_nothing_qualifies_as_main_content() {
        let (title, bodies) = readable(
            r#"<html><head prefix="og: https://ogp.me/ns#"><title>Old Site</title></head><body><div>An old style article in one block with a <a href="/ref">reference link</a>.<br>It continues on the next line.</div></body></html>"#,
        );

        assert_eq!(title, "Old Site");
        for body in &bodies {
            assert!(!body.contains("Old Site"), "{body}");
            assert!(body.contains("An old style article"), "{body}");
            assert!(body.contains("It continues"), "{body}");
        }
        let [markdown, content, _] = &bodies;
        assert!(
            markdown.contains("[reference link](https://example.com/ref)"),
            "{markdown}"
        );
        assert!(content.starts_with("<div>"), "{content}");
    }

    #[test]
    fn readable_body_excludes_title_when_the_html_element_is_the_main_content() {
        // The body class counts against <body>, so Readability picks <html> instead.
        let (_, bodies) = readable(
            r#"<html><head><title>Blog</title></head><body class="comments-open"><p>A paragraph that is long enough to be a candidate, really.</p></body></html>"#,
        );

        for body in &bodies {
            assert!(!body.contains("Blog"), "{body}");
            assert!(body.contains("A paragraph that is long enough"), "{body}");
        }
    }

    #[test]
    fn readable_body_keeps_text_that_equals_the_title() {
        let (_, [markdown, content, text]) = readable(
            "<html><head><title>Flash news</title></head><body><p>Flash news</p></body></html>",
        );

        assert_eq!(markdown.trim(), "Flash news");
        assert_eq!(content, "<p>Flash news</p>");
        assert_eq!(text, "Flash news");
    }

    #[test]
    fn readable_body_of_an_ordinary_article_is_the_article() {
        let (title, [markdown, content, text]) = readable(
            r#"<html><head><title>T | Site</title></head><body><nav><a href="/">Home</a></nav><article><p>First paragraph, long enough to be a candidate.</p><p>Second paragraph, also long enough for that.</p></article></body></html>"#,
        );

        assert_eq!(title, "T | Site");
        assert_eq!(
            content,
            "<p>First paragraph, long enough to be a candidate.</p><p>Second paragraph, also long enough for that.</p>"
        );
        assert!(markdown.contains("First paragraph"), "{markdown}");
        assert!(text.contains("Second paragraph"), "{text}");
    }

    #[test]
    fn html_to_markdown_handles_empty_input() {
        let md = to_markdown("");
        assert!(md.trim().is_empty(), "{md}");
    }
}
