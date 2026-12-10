use crate::error::{CrawlerError, CrawlerResult};
use crate::web::ReadabilityService;

/// Whether robots.txt is honored before fetching a page.
///
/// Disabled by default because the plugins are primarily used for personal,
/// user-initiated fetching rather than autonomous crawling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RobotsTxtPolicy {
    enabled: bool,
}

impl RobotsTxtPolicy {
    pub fn new(enabled: bool) -> Self {
        Self { enabled }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Return an error if the policy is enabled and robots.txt disallows `url`.
    /// An unreachable or missing robots.txt is treated as allowed.
    pub async fn ensure_allowed(&self, url: &str) -> CrawlerResult<()> {
        if !self.enabled
            || ReadabilityService::new()
                .check_robots_txt_permission(url)
                .await?
        {
            return Ok(());
        }
        Err(CrawlerError::RobotsTxtDisallowed(url.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{start_test_server, DISALLOW_ALL_ROBOTS_TXT};

    #[test]
    fn default_policy_is_disabled() {
        assert!(!RobotsTxtPolicy::default().is_enabled());
    }

    #[tokio::test]
    async fn disabled_policy_allows_url_disallowed_by_robots_txt() {
        let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));
        let result = RobotsTxtPolicy::new(false).ensure_allowed(&url).await;
        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }

    #[tokio::test]
    async fn enabled_policy_rejects_url_disallowed_by_robots_txt() {
        let url = start_test_server(Some(DISALLOW_ALL_ROBOTS_TXT));
        let result = RobotsTxtPolicy::new(true).ensure_allowed(&url).await;
        match result {
            Err(CrawlerError::RobotsTxtDisallowed(denied)) => assert_eq!(denied, url),
            other => panic!("expected RobotsTxtDisallowed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn enabled_policy_allows_url_allowed_by_robots_txt() {
        let url = start_test_server(Some("User-agent: *\nAllow: /\n"));
        let result = RobotsTxtPolicy::new(true).ensure_allowed(&url).await;
        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }

    #[tokio::test]
    async fn enabled_policy_allows_url_when_robots_txt_is_missing() {
        let url = start_test_server(None);
        let result = RobotsTxtPolicy::new(true).ensure_allowed(&url).await;
        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }
}
