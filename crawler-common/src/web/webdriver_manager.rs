use crate::error::{CrawlerError, CrawlerResult};
use crate::web::SelectorType;
use async_trait::async_trait;
use deadpool::managed::Object;
use net_utils::net::webdriver::WebDriverManagerImpl;
use net_utils::net::webdriver::{UseWebDriver, WebDriverConfig, WebDriverPool};
use std::sync::Arc;
use std::time::Duration;
use thirtyfour::error::WebDriverErrorInner;
use thirtyfour::{IntoArcStr, WebElement};
use tokio::sync::oneshot;

pub struct WebDriverManager {
    pool: Arc<WebDriverPool>,
}

impl Drop for WebDriverManager {
    fn drop(&mut self) {
        tracing::info!("WebDriverManager dropping - checking pool status");
        let status = self.pool.pool.status();
        tracing::info!(
            "Pool status at drop: size={}, available={}",
            status.size,
            status.available
        );
        if status.size > status.available {
            tracing::warn!(
                "Pool has {} active connections during drop",
                status.size - status.available
            );
        }
    }
}

impl UseBrowserNavigations for WebDriverManager {}
impl ExtractWithSession for WebDriverManager {}

impl WebDriverManager {
    const MAX_RETRY: usize = 3;

    pub async fn new(config: WebDriverConfig) -> CrawlerResult<Self> {
        if config.url.is_none() {
            return Err(CrawlerError::Configuration(
                "WebDriver URL is required".to_string(),
            ));
        }
        let pool = Arc::new(WebDriverPool::new(config).await);
        Ok(Self { pool })
    }

    async fn acquire(&self) -> CrawlerResult<Object<WebDriverManagerImpl>> {
        Ok(self.pool.get_with_retry(Self::MAX_RETRY).await?)
    }

    pub async fn extract_html(&self, url: &str) -> CrawlerResult<String> {
        let webdriver = self.acquire().await?;

        let driver = webdriver.driver();
        self.navigate_to_with_driver(driver, url).await?;
        let html = driver.source().await.map_err(CrawlerError::WebDriver)?;
        Ok(html)
    }

    pub async fn take_screenshot(&self, url: &str) -> CrawlerResult<Vec<u8>> {
        let webdriver = self.acquire().await?;

        let driver = webdriver.driver();
        driver.goto(url).await.map_err(CrawlerError::WebDriver)?;
        self.execute_anti_detection_scripts_with_driver(driver)
            .await?;
        let screenshot_bytes = driver
            .screenshot_as_png()
            .await
            .map_err(CrawlerError::WebDriver)?;
        Ok(screenshot_bytes)
    }

    pub async fn navigate_to(
        &self,
        url: &str,
    ) -> CrawlerResult<(WebDriverSession<'_>, oneshot::Receiver<()>)> {
        let webdriver = self.acquire().await?;
        let driver = webdriver.driver();
        self.navigate_to_with_driver(driver, url).await?;

        let (shutdown_sender, shutdown_receiver) = oneshot::channel();
        let session = WebDriverSession {
            webdriver,
            _manager: self,
            shutdown_complete: Some(shutdown_sender),
        };
        Ok((session, shutdown_receiver))
    }

    pub async fn navigate_to_simple(&self, url: &str) -> CrawlerResult<WebDriverSession<'_>> {
        let (session, _receiver) = self.navigate_to(url).await?;
        Ok(session)
    }

    pub async fn shutdown_gracefully(&self) -> CrawlerResult<()> {
        tracing::info!("WebDriverManager shutting down gracefully");
        let status = self.pool.pool.status();
        tracing::info!(
            "Pool status before shutdown: size={}, available={}",
            status.size,
            status.available
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok(())
    }

    pub async fn wait_for_session_cleanup(
        &self,
        shutdown_receiver: oneshot::Receiver<()>,
    ) -> CrawlerResult<()> {
        const MAX_WAIT_TIME: Duration = Duration::from_secs(10);

        tracing::info!("Waiting for WebDriver session cleanup...");
        let start_time = std::time::Instant::now();

        match tokio::time::timeout(MAX_WAIT_TIME, shutdown_receiver).await {
            Ok(Ok(())) => {
                tracing::info!(
                    "WebDriver session cleanup completed in {:?}",
                    start_time.elapsed()
                );
                Ok(())
            }
            Ok(Err(_)) => {
                tracing::warn!("WebDriver session cleanup sender was dropped");
                Ok(())
            }
            Err(_) => {
                tracing::warn!(
                    "WebDriver session cleanup timeout after {:?}",
                    start_time.elapsed()
                );
                Err(CrawlerError::Configuration(
                    "WebDriver session cleanup timeout".to_string(),
                ))
            }
        }
    }
}

async fn normalized_text(element: &WebElement) -> CrawlerResult<String> {
    let text = element.text().await.map_err(CrawlerError::WebDriver)?;
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub trait ExtractWithSession {
    /// Text of the first matching element, or `None` if nothing matches.
    ///
    /// Unlike [`Self::extract_element_text`], a lookup that fails for another reason,
    /// such as a lost session or an invalid selector, is an error.
    fn find_element_text<'a>(
        &'a self,
        session: &'a WebDriverSession<'a>,
        selector: &'a str,
        selector_type: SelectorType,
    ) -> impl std::future::Future<Output = CrawlerResult<Option<String>>> + Send + 'a {
        async move {
            let driver = session.webdriver.driver();
            match driver.find(selector_type.to_by(selector)).await {
                Ok(element) => normalized_text(&element).await.map(Some),
                Err(e) if matches!(*e, WebDriverErrorInner::NoSuchElement(_)) => Ok(None),
                Err(e) => Err(CrawlerError::WebDriver(e)),
            }
        }
    }

    fn extract_element_text<'a>(
        &'a self,
        session: &'a WebDriverSession<'a>,
        selector: &'a str,
        selector_type: SelectorType,
    ) -> impl std::future::Future<Output = CrawlerResult<String>> + Send + 'a {
        async move {
            let driver = session.webdriver.driver();
            let by_selector = selector_type.to_by(selector);

            match driver.find(by_selector).await {
                Ok(element) => normalized_text(&element).await,
                Err(_) => Ok(String::new()),
            }
        }
    }

    fn extract_elements_text<'a>(
        &'a self,
        session: &'a WebDriverSession<'a>,
        selector: &'a str,
        selector_type: SelectorType,
    ) -> impl std::future::Future<Output = CrawlerResult<Vec<String>>> + Send + 'a {
        async move {
            let driver = session.webdriver.driver();
            let by_selector = selector_type.to_by(selector);

            match driver.find_all(by_selector).await {
                Ok(elements) => {
                    let mut texts = Vec::new();
                    for element in elements {
                        if let Ok(text) = element.text().await {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                texts.push(trimmed.to_string());
                            }
                        }
                    }
                    Ok(texts)
                }
                Err(_) => Ok(vec![]),
            }
        }
    }

    fn extract_element_attribute<'a>(
        &'a self,
        session: &'a WebDriverSession<'a>,
        selector: &'a str,
        selector_type: SelectorType,
        attribute_name: &'a str,
    ) -> impl std::future::Future<Output = CrawlerResult<String>> + Send + 'a {
        async move {
            let driver = session.webdriver.driver();
            let by_selector = selector_type.to_by(selector);

            match driver.find(by_selector).await {
                Ok(element) => {
                    let attr_value = element
                        .attr(attribute_name)
                        .await
                        .map_err(CrawlerError::WebDriver)?
                        .unwrap_or_default();
                    Ok(attr_value)
                }
                Err(_) => Ok(String::new()),
            }
        }
    }
}

pub trait UseBrowserNavigations {
    fn navigate_to_with_driver<'a>(
        &'a self,
        driver: &'a thirtyfour::WebDriver,
        url: impl IntoArcStr + Send + 'a,
    ) -> impl std::future::Future<Output = CrawlerResult<()>> + Send + 'a
    where
        Self: Sync,
    {
        async move {
            driver.goto(url).await.map_err(CrawlerError::WebDriver)?;
            self.execute_anti_detection_scripts_with_driver(driver)
                .await?;
            self.wait_for_page_ready(driver).await?;
            Ok(())
        }
    }

    fn execute_anti_detection_scripts_with_driver(
        &self,
        driver: &thirtyfour::WebDriver,
    ) -> impl std::future::Future<Output = CrawlerResult<()>> + Send {
        async {
            let script = r#"
            Object.defineProperty(navigator, 'webdriver', {get: () => undefined});
            Object.defineProperty(navigator, 'plugins', {get: () => [1, 2, 3, 4, 5]});
            Object.defineProperty(navigator, 'languages', {get: () => ['en-US', 'en', 'ja']});
            window.chrome = {
                runtime: {},
                loadTimes: function() {},
                csi: function() {},
                app: {}
            };
        "#;
            driver
                .execute(script, vec![])
                .await
                .map_err(CrawlerError::WebDriver)?;
            tokio::time::sleep(Duration::from_millis(500)).await;
            Ok(())
        }
    }

    fn wait_for_page_ready(
        &self,
        driver: &thirtyfour::WebDriver,
    ) -> impl std::future::Future<Output = CrawlerResult<()>> + Send {
        async {
            let script = r#"return document.readyState === 'complete';"#;
            for _ in 0..30 {
                let ready: bool = driver
                    .execute(script, vec![])
                    .await
                    .map_err(CrawlerError::WebDriver)?
                    .json()
                    .as_bool()
                    .unwrap_or(false);
                if ready {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Err(CrawlerError::Configuration("Page load timeout".to_string()))
        }
    }
}

pub struct WebDriverSession<'a> {
    pub webdriver: Object<WebDriverManagerImpl>,
    pub _manager: &'a WebDriverManager,
    shutdown_complete: Option<oneshot::Sender<()>>,
}

impl UseBrowserNavigations for WebDriverSession<'_> {}

impl<'a> Drop for WebDriverSession<'a> {
    fn drop(&mut self) {
        tracing::info!("WebDriverSession dropping - scheduling graceful shutdown");
        let shutdown_sender = self.shutdown_complete.take();

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let driver = self.webdriver.driver().clone();
            handle.spawn(async move {
                let quit_result = tokio::time::timeout(Duration::from_secs(5), driver.quit()).await;
                match quit_result {
                    Ok(Ok(())) => tracing::info!("WebDriver quit successfully in Drop"),
                    Ok(Err(e)) => tracing::warn!("WebDriver quit failed in Drop: {:?}", e),
                    Err(_) => tracing::warn!("WebDriver quit timeout in Drop"),
                }
                if let Some(sender) = shutdown_sender {
                    let _ = sender.send(());
                }
            });
        } else {
            tracing::warn!("Tokio runtime not available in WebDriverSession::Drop");
            if let Some(sender) = shutdown_sender {
                let _ = sender.send(());
            }
        }
    }
}

impl<'a> WebDriverSession<'a> {
    pub async fn close_gracefully(&mut self) -> CrawlerResult<()> {
        tracing::info!("WebDriverSession closing gracefully");
        let driver = self.webdriver.driver().clone();
        let quit_result = tokio::time::timeout(Duration::from_secs(10), driver.quit()).await;
        match quit_result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(CrawlerError::WebDriver(e)),
            Err(_) => Err(CrawlerError::Configuration(
                "WebDriver quit timeout".to_string(),
            )),
        }
    }

    pub async fn extract_with_strategy<S: ExtractionStrategy>(
        &self,
        strategy: S,
    ) -> CrawlerResult<String> {
        strategy.extract(self).await
    }

    pub async fn extract_with_fallback_strategies(
        &self,
        strategies: Vec<Box<dyn ExtractionStrategy>>,
    ) -> CrawlerResult<String> {
        for strategy in strategies {
            if let Ok(result) = strategy.extract(self).await {
                if !result.trim().is_empty() {
                    return Ok(result);
                }
            }
        }
        Err(CrawlerError::Extraction(
            "All extraction strategies failed".to_string(),
        ))
    }

    pub async fn take_screenshot(&self) -> CrawlerResult<Vec<u8>> {
        let driver = self.webdriver.driver();
        let screenshot_bytes = driver
            .screenshot_as_png()
            .await
            .map_err(CrawlerError::WebDriver)?;
        Ok(screenshot_bytes)
    }

    pub async fn navigate_to(&self, url: impl IntoArcStr + Send) -> CrawlerResult<()> {
        self.navigate_to_with_driver(self.webdriver.driver(), url)
            .await
    }
}

#[async_trait]
pub trait ExtractionStrategy: Send + Sync {
    async fn extract(&self, session: &WebDriverSession<'_>) -> CrawlerResult<String>;
}

pub struct XPathExtractionStrategy {
    pub xpath: String,
}

#[async_trait]
impl ExtractionStrategy for XPathExtractionStrategy {
    async fn extract(&self, session: &WebDriverSession<'_>) -> CrawlerResult<String> {
        let driver = session.webdriver.driver();
        match driver.find(thirtyfour::By::XPath(&self.xpath)).await {
            Ok(element) => Ok(element.text().await.map_err(CrawlerError::WebDriver)?),
            Err(_) => Ok(String::new()),
        }
    }
}

pub struct CssExtractionStrategy {
    pub css_selector: String,
}

#[async_trait]
impl ExtractionStrategy for CssExtractionStrategy {
    async fn extract(&self, session: &WebDriverSession<'_>) -> CrawlerResult<String> {
        let driver = session.webdriver.driver();
        match driver.find(thirtyfour::By::Css(&self.css_selector)).await {
            Ok(element) => Ok(element.text().await.map_err(CrawlerError::WebDriver)?),
            Err(_) => Ok(String::new()),
        }
    }
}

pub struct HtmlSourceExtractionStrategy;

#[async_trait]
impl ExtractionStrategy for HtmlSourceExtractionStrategy {
    async fn extract(&self, session: &WebDriverSession<'_>) -> CrawlerResult<String> {
        let driver = session.webdriver.driver();
        Ok(driver.source().await.map_err(CrawlerError::WebDriver)?)
    }
}

pub struct ReadabilityExtractionStrategy {
    pub readability_service: crate::web::ReadabilityService,
}

#[async_trait]
impl ExtractionStrategy for ReadabilityExtractionStrategy {
    async fn extract(&self, session: &WebDriverSession<'_>) -> CrawlerResult<String> {
        let html_strategy = HtmlSourceExtractionStrategy;
        let html = html_strategy.extract(session).await?;
        self.readability_service.clean_html(&html)
    }
}
