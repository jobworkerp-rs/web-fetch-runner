use thiserror::Error;

#[derive(Debug, Error)]
pub enum CrawlerError {
    #[error("Content extraction failed: {0}")]
    ExtractionFailed(String),

    #[error("Content extraction error: {0}")]
    Extraction(String),

    #[error("WebDriver error: {0}")]
    WebDriver(#[from] net_utils::net::webdriver::WebDriverWrapperError),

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
