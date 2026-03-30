use net_utils::net::webdriver::WebDriverConfig;
use std::time::Duration;

/// Protobuf WebdriverSettings fields for conversion to WebDriverConfig.
pub struct WebdriverSettingsParams<'a> {
    pub url: &'a str,
    pub user_agent: Option<&'a str>,
    pub page_load_timeout_sec: Option<i32>,
    pub script_timeout_sec: Option<i32>,
    pub pool_max_size: Option<i32>,
    pub pool_timeout_wait_sec: Option<i32>,
    pub pool_timeout_create_sec: Option<i32>,
    pub pool_timeout_recycle_sec: Option<i32>,
}

/// Convert protobuf WebdriverSettings to net-utils WebDriverConfig.
pub fn webdriver_config_from_settings(params: &WebdriverSettingsParams<'_>) -> WebDriverConfig {
    WebDriverConfig {
        url: Some(params.url.to_string()),
        user_agent: params.user_agent.map(|s| s.to_string()),
        page_load_timeout_sec: params
            .page_load_timeout_sec
            .map(|s| Duration::from_secs(s as u64)),
        script_timeout_sec: params
            .script_timeout_sec
            .map(|s| Duration::from_secs(s as u64)),
        pool_max_size: params.pool_max_size.unwrap_or(3) as usize,
        pool_timeout_wait_sec: params
            .pool_timeout_wait_sec
            .map(|s| Duration::from_secs(s as u64)),
        pool_timeout_create_sec: params
            .pool_timeout_create_sec
            .map(|s| Duration::from_secs(s as u64)),
        pool_timeout_recycle_sec: params
            .pool_timeout_recycle_sec
            .map(|s| Duration::from_secs(s as u64)),
    }
}
