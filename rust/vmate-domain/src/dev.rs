//! Developer launch config, cache scope, in-app WebView session and recent VTOP sidebar pages.

use serde::{Deserialize, Serialize};

use crate::client_config::InstallChannel;

/// Signed-in URLs for the in-app VTOP WebView.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct WebSession {
    pub base_url: String,
    pub start_url: String,
}

/// A recently opened in-app VTOP sidebar page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct VtopRecentPage {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub section: String,
}

/// Launch-time client tuning configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct DevConfig {
    pub session_reuse_minutes: u32,
    pub request_timeout_s: u32,
    pub debuggable: bool,
    pub clock_shift_min: i64,
}

/// Platform configuration passed into `Core::new` alongside the 4 platform I/O ports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PlatformConfig {
    pub dev: DevConfig,
    /// The name the server shows for this phone ("OnePlus CPH2573").
    pub device_label: String,
    pub app_version_code: u64,
    pub app_version_name: String,
    pub install_channel: InstallChannel,
    /// When set (e.g. on web/PWA where browsers cannot connect directly to VTOP),
    /// every VTOP hop goes exclusively through this proxy origin with no Direct fallback.
    pub proxy_only_origin: Option<String>,
}

/// Which cached pages to clear in Developer settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CacheScope {
    Semester,
    All,
}
