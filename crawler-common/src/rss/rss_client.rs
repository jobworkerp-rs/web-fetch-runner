use crate::error::{CrawlerError, CrawlerResult};
use std::time::Duration;

/// Feed HTTP client - fetches raw bytes for feed parsing.
/// Parsing is delegated to the caller (e.g., feed-rs or rss crate).
pub struct FeedClientManager {
    client: reqwest::Client,
    user_agent: String,
}

impl FeedClientManager {
    pub fn new(
        user_agent: &str,
        timeout: Duration,
        connect_timeout: Duration,
    ) -> CrawlerResult<Self> {
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(timeout)
            .connect_timeout(connect_timeout)
            .build()
            .map_err(|e| {
                CrawlerError::Configuration(format!("Failed to create HTTP client: {e}"))
            })?;

        Ok(Self {
            client,
            user_agent: user_agent.to_string(),
        })
    }

    /// Fetch feed content as raw bytes for downstream parsing.
    pub async fn fetch_feed_bytes(&self, url: &str) -> CrawlerResult<Vec<u8>> {
        tracing::debug!("Fetching feed from: {}", url);

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(CrawlerError::Network)?;

        if !response.status().is_success() {
            return Err(CrawlerError::RssProcessing(format!(
                "HTTP error {}: {}",
                response.status(),
                url
            )));
        }

        let bytes = response.bytes().await.map_err(CrawlerError::Network)?;
        tracing::debug!("Fetched {} bytes from {}", bytes.len(), url);
        Ok(bytes.to_vec())
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }
}
