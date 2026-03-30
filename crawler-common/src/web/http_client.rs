use crate::error::{CrawlerError, CrawlerResult};
use std::time::Duration;

/// HTTP client wrapper for the `HttpClientSettings` fetch mode.
pub struct HttpClient {
    client: reqwest::Client,
}

impl HttpClient {
    pub fn new(user_agent: Option<&str>, timeout_seconds: Option<u32>) -> CrawlerResult<Self> {
        let timeout = Duration::from_secs(timeout_seconds.unwrap_or(30) as u64);
        let ua = user_agent.unwrap_or("crawler-common/1.0");

        let client = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| {
                CrawlerError::Configuration(format!("Failed to create HTTP client: {e}"))
            })?;

        Ok(Self { client })
    }

    pub async fn fetch_html(&self, url: &str) -> CrawlerResult<String> {
        tracing::debug!("Fetching HTML via HTTP client: {}", url);

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(CrawlerError::Network)?;

        if !response.status().is_success() {
            return Err(CrawlerError::ExtractionFailed(format!(
                "HTTP error {}: {}",
                response.status(),
                url
            )));
        }

        let html = response.text().await.map_err(CrawlerError::Network)?;
        tracing::debug!("Fetched {} bytes from {}", html.len(), url);
        Ok(html)
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }
}
