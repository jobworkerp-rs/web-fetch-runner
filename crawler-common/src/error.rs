use thiserror::Error;

#[derive(Debug, Error)]
pub enum CrawlerError {
    #[error("Content extraction failed: {0}")]
    ExtractionFailed(String),

    #[error("Content extraction error: {0}")]
    Extraction(String),

    #[error("WebDriver error: {0}")]
    WebDriver(#[from] net_utils::net::webdriver::WebDriverWrapperError),

    /// No WebDriver session could be obtained, so the page was never tried.
    ///
    /// Plugin errors reach callers only as text, and callers tell this failure from a
    /// page failure by "WebDriver pool error". Keep that text stable.
    #[error("WebDriver pool error: {0}")]
    WebDriverPool(#[from] net_utils::net::webdriver::WebDriverPoolError),

    #[error("HTML processing error: {0}")]
    HtmlProcessing(String),

    #[error("Configuration error: {0}")]
    Configuration(String),

    #[error("RSS processing error: {0}")]
    RssProcessing(String),

    #[error("Access denied by robots.txt for URL: {0}")]
    RobotsTxtDisallowed(String),

    #[error("No content found")]
    NoContentFound,

    #[error("Invalid selector: {0}")]
    InvalidSelector(String),

    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("Protobuf decoding error: {0}")]
    ProtobufDecoding(#[from] prost::DecodeError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Anyhow(#[from] anyhow::Error),
}

pub type CrawlerResult<T> = Result<T, CrawlerError>;

#[cfg(test)]
mod tests {
    use super::*;
    use net_utils::net::webdriver::WebDriverPoolError;

    #[test]
    fn webdriver_pool_error_keeps_the_text_callers_match() {
        let error = CrawlerError::from(WebDriverPoolError::Closed).to_string();
        assert!(error.starts_with("WebDriver pool error: "), "{error}");
    }
}
