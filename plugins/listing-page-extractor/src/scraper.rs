use crate::crawler::{FetchMode, ListingPageCrawler};
use crate::protobuf::{settings::ScrapingRule, Result as PluginResult, Settings};
use crawler_common::web::{
    webdriver_config_from_settings, HttpClient, WebDriverManager, WebdriverSettingsParams,
};
use crawler_common::CrawlerResult;

/// Orchestration layer that configures and drives the crawler.
pub struct ListingPageScraper {
    crawler: ListingPageCrawler,
    scraping_rule: ScrapingRule,
    max_pages: i32,
    delay_ms: i32,
}

impl ListingPageScraper {
    /// Create a scraper using HTTP client fetch mode.
    pub fn new_http(settings: &Settings) -> CrawlerResult<Self> {
        let client_settings = match &settings.fetch_settings {
            Some(crate::protobuf::settings::FetchSettings::ClientSettings(cs)) => Some(cs),
            _ => None,
        };

        let client = HttpClient::new(
            client_settings.and_then(|cs| cs.user_agent.as_deref()),
            client_settings.and_then(|cs| cs.timeout_seconds.map(|s| s as u32)),
        )?;

        let scraping_rule = settings.scraping_rule.clone().unwrap_or_default();

        Ok(Self {
            crawler: ListingPageCrawler::new(FetchMode::Http(client)),
            scraping_rule,
            max_pages: settings.max_pages.unwrap_or(10),
            delay_ms: settings.delay_ms.unwrap_or(1000),
        })
    }

    /// Create a scraper using WebDriver fetch mode.
    pub async fn new_webdriver(settings: &Settings) -> CrawlerResult<Self> {
        let wd_settings = match &settings.fetch_settings {
            Some(crate::protobuf::settings::FetchSettings::WebdriverSettings(ws)) => ws,
            _ => {
                return Err(crawler_common::CrawlerError::Configuration(
                    "WebDriver settings required for WebDriver mode".to_string(),
                ));
            }
        };

        let config = webdriver_config_from_settings(&WebdriverSettingsParams {
            url: &wd_settings.url,
            user_agent: wd_settings.user_agent.as_deref(),
            page_load_timeout_sec: wd_settings.page_load_timeout_sec,
            script_timeout_sec: wd_settings.script_timeout_sec,
            pool_max_size: wd_settings.pool_max_size,
            pool_timeout_wait_sec: wd_settings.pool_timeout_wait_sec,
            pool_timeout_create_sec: wd_settings.pool_timeout_create_sec,
            pool_timeout_recycle_sec: wd_settings.pool_timeout_recycle_sec,
        });

        let manager = WebDriverManager::new(config).await?;

        let scraping_rule = settings.scraping_rule.clone().unwrap_or_default();

        Ok(Self {
            crawler: ListingPageCrawler::new(FetchMode::WebDriver(manager)),
            scraping_rule,
            max_pages: settings.max_pages.unwrap_or(10),
            delay_ms: settings.delay_ms.unwrap_or(1000),
        })
    }

    /// Run the scraping pipeline and return a protobuf Result.
    pub async fn scrape(&self, url: &str) -> CrawlerResult<PluginResult> {
        let start = std::time::Instant::now();
        let (items, pages_crawled, crawled_urls) = self
            .crawler
            .crawl(url, &self.scraping_rule, self.max_pages, self.delay_ms)
            .await?;

        Ok(PluginResult {
            items,
            pages_crawled,
            processing_time_ms: start.elapsed().as_millis() as i64,
            crawled_urls,
        })
    }
}
