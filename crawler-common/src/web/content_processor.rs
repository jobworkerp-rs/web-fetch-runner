use crate::error::CrawlerResult;
use crate::web::HtmlProcessor;

/// Content extraction type determining the output format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionType {
    None = 0,
    TextWithReadability = 1,
    HtmlWithReadability = 2,
    MdWithReadability = 3,
    Markdown = 4,
}

impl From<i32> for ExtractionType {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::TextWithReadability,
            2 => Self::HtmlWithReadability,
            3 => Self::MdWithReadability,
            4 => Self::Markdown,
            _ => Self::None,
        }
    }
}

/// Processes HTML content based on the selected ExtractionType.
/// Used by browse-page and extract-content plugins.
pub struct ContentProcessor {
    html_processor: HtmlProcessor,
}

impl ContentProcessor {
    pub fn new() -> Self {
        Self {
            html_processor: HtmlProcessor::new(),
        }
    }

    /// Extract and convert content from HTML based on the extraction type.
    /// Returns (title, body).
    pub fn extract_content(
        &self,
        html: &str,
        url: &str,
        extraction_type: ExtractionType,
    ) -> CrawlerResult<(String, String)> {
        match extraction_type {
            ExtractionType::None => {
                let title = self
                    .html_processor
                    .extract_title_from_meta(html)
                    .or_else(|| self.html_processor.extract_title_from_h1(html))
                    .unwrap_or_default();
                Ok((title, html.to_string()))
            }
            ExtractionType::Markdown => {
                let title = self
                    .html_processor
                    .extract_title_from_meta(html)
                    .or_else(|| self.html_processor.extract_title_from_h1(html))
                    .unwrap_or_default();
                let markdown = self.html_processor.html_to_markdown(html)?;
                Ok((title, markdown))
            }
            ExtractionType::TextWithReadability => {
                self.html_processor.html_to_readable_text(html, url)
            }
            ExtractionType::HtmlWithReadability => self.html_processor.html_to_readable(html, url),
            ExtractionType::MdWithReadability => {
                self.html_processor.html_to_readable_markdown(html, url)
            }
        }
    }
}

impl Default for ContentProcessor {
    fn default() -> Self {
        Self::new()
    }
}
