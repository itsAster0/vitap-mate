//! In-app help guides and release notes view types.

use std::fmt;

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::error)]
pub enum GuideError {
    Unreachable,
    NeedsUpdate,
}

impl fmt::Display for GuideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreachable => {
                "Couldn't load the guide. Check your internet connection and try again."
            }
            Self::NeedsUpdate => "Update Vitap Mate to view this guide.",
        })
    }
}

impl std::error::Error for GuideError {}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GuideSection {
    pub title: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GuideRelease {
    pub version: String,
    pub summary: String,
    pub sections: Vec<GuideSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct UpdatesGuide {
    pub releases: Vec<GuideRelease>,
    pub features: Vec<GuideSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GuideNote {
    pub icon: String,
    pub tone: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GuidePage {
    pub title: String,
    pub body: String,
    pub note: Option<GuideNote>,
    pub shot: Option<String>,
    pub caption: Option<String>,
}
