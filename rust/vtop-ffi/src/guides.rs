//! Help pages the app reads from the server (`GET /guides/...`) instead of shipping them: JSON
//! and its images, kept in the cache folder as `guides/<path>` with the ETag beside it. A screen
//! shows the kept copy first (`cached_*`), then the server's (`fetch_*`, a 304 when unchanged),
//! so a fixed guide needs only a server deploy, not a release.

#[cfg(test)]
mod tests;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tracing::{Instrument, info, warn};
use vtop_core::client::Hop;

use crate::store::write_atomic;
use crate::{Core, span};

/// The JSON shape this app reads; the server bumps `schema` only for a change old apps can't read.
const SCHEMA: i64 = 1;
const UPDATES: &str = "updates.json";
const FORWARDING: &str = "forwarding.json";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(15);

/// Why a guide didn't load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum GuideError {
    /// No answer, an error status, or a body this app can't read.
    Unreachable,
    /// The server's guide is a newer `schema`.
    NeedsUpdate,
}

impl std::fmt::Display for GuideError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Unreachable => "guide unreachable",
            Self::NeedsUpdate => "guide needs a newer app",
        })
    }
}

impl std::error::Error for GuideError {}

/// A titled list of notes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GuideSection {
    pub title: String,
    pub items: Vec<String>,
}

/// One version's notes: a line on what it is, then what changed, by section.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GuideRelease {
    pub version: String,
    pub summary: String,
    pub sections: Vec<GuideSection>,
}

/// `updates.json` for one app version: its releases and older ones, newest first, and what it does.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdatesGuide {
    pub releases: Vec<GuideRelease>,
    pub features: Vec<GuideSection>,
}

/// A note in a `tone` ("lab", "warning", ...) with an `icon` ("mail-check", ...).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, uniffi::Record)]
pub struct GuideNote {
    pub icon: String,
    pub tone: String,
    pub text: String,
}

/// One forwarding guide screen: what to do, maybe a note, then Gmail's screen for it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GuidePage {
    pub title: String,
    pub body: String,
    pub note: Option<GuideNote>,
    pub shot: Option<String>,
    pub caption: Option<String>,
}

#[derive(Deserialize)]
struct WireUpdates {
    releases: Vec<WireRelease>,
    features: Vec<WireSection>,
}

#[derive(Deserialize)]
struct WireRelease {
    version: String,
    code: i64,
    summary: String,
    sections: Vec<WireSection>,
}

/// An item is a string, or `{ text, since }` for a feature only apps from `since` have.
#[derive(Deserialize)]
struct WireSection {
    title: String,
    items: Vec<Value>,
}

#[derive(Deserialize)]
struct WireStep {
    step: Option<i32>,
    title: String,
    body: String,
    callout: Option<GuideNote>,
    image: Option<String>,
    caption: Option<String>,
}

/// The parsed `json`, after its `schema` says this app can read it.
fn parse<T: DeserializeOwned>(json: Value) -> Result<T, GuideError> {
    if json.get("schema").and_then(Value::as_i64) != Some(SCHEMA) {
        return Err(GuideError::NeedsUpdate);
    }
    serde_json::from_value(json).map_err(|_| GuideError::Unreachable)
}

/// The releases up to app `code` (newer ones aren't on this phone) and the features it has.
fn updates(json: Value, code: i64) -> Result<UpdatesGuide, GuideError> {
    let wire: WireUpdates = parse(json)?;
    let sections = |list: Vec<WireSection>| -> Vec<GuideSection> {
        list.into_iter()
            .map(|s| GuideSection {
                title: s.title,
                items: s
                    .items
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::String(text) => Some(text),
                        item => {
                            let since = item.get("since").and_then(Value::as_i64).unwrap_or(0);
                            let text = item.get("text").and_then(Value::as_str)?;
                            (since <= code).then(|| text.to_owned())
                        }
                    })
                    .collect(),
            })
            .filter(|s| !s.items.is_empty())
            .collect()
    };
    Ok(UpdatesGuide {
        releases: wire
            .releases
            .into_iter()
            .filter(|r| r.code <= code)
            .map(|r| GuideRelease {
                version: r.version,
                summary: r.summary,
                sections: sections(r.sections),
            })
            .collect(),
        features: sections(wire.features),
    })
}

/// The forwarding guide's screens for setup `step`, with `{sender}` filled in. A guide kept from
/// before steps were tagged shows all its untagged screens; unknown blocks are skipped.
fn forwarding(json: Value, sender: &str, step: i32) -> Result<Vec<GuidePage>, GuideError> {
    let blocks: Vec<Value> = parse::<WireBlocks>(json)?.blocks;
    let steps = blocks
        .into_iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("step"))
        .map(serde_json::from_value::<WireStep>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| GuideError::Unreachable)?;
    let tagged = steps.iter().any(|s| s.step == Some(step));
    Ok(steps
        .into_iter()
        .filter(|s| s.step == if tagged { Some(step) } else { None })
        .map(|s| GuidePage {
            title: s.title,
            body: s.body.replace("{sender}", sender),
            note: s.callout,
            shot: s.image,
            caption: s.caption,
        })
        .collect())
}

#[derive(Deserialize)]
struct WireBlocks {
    blocks: Vec<Value>,
}

/// `path` as a file under the guides folder; None for one that would leave it.
fn safe(path: &str) -> Option<&str> {
    let bad = path.is_empty()
        || path.starts_with('/')
        || path.split('/').any(|part| part.is_empty() || part == "..");
    (!bad).then_some(path)
}

#[uniffi::export]
impl Core {
    /// The kept `updates.json` for app version `code`, or None.
    pub fn cached_updates_guide(&self, code: i64) -> Option<UpdatesGuide> {
        updates(self.kept_guide(UPDATES)?, code).ok()
    }

    /// The server's `updates.json` for app version `code`.
    pub async fn fetch_updates_guide(
        &self,
        flow: String,
        code: i64,
    ) -> Result<UpdatesGuide, GuideError> {
        updates(self.fetched_guide(&flow, UPDATES).await?, code)
    }

    /// The kept forwarding guide's screens for `step`, or None.
    pub fn cached_forwarding_guide(&self, sender: String, step: i32) -> Option<Vec<GuidePage>> {
        forwarding(self.kept_guide(FORWARDING)?, &sender, step).ok()
    }

    /// The server's forwarding guide's screens for `step`.
    pub async fn fetch_forwarding_guide(
        &self,
        flow: String,
        sender: String,
        step: i32,
    ) -> Result<Vec<GuidePage>, GuideError> {
        forwarding(self.fetched_guide(&flow, FORWARDING).await?, &sender, step)
    }

    /// Where the kept image at `path` (beside a guide) is, or None.
    pub fn cached_guide_image(&self, path: String) -> Option<String> {
        let file = self.guide_file(&path)?;
        file.is_file().then(|| file.to_string_lossy().into_owned())
    }

    /// Where the image at `path` is once fetched (or found unchanged).
    pub async fn fetch_guide_image(
        &self,
        flow: String,
        path: String,
    ) -> Result<String, GuideError> {
        let file = self.refresh_guide(&flow, &path).await?;
        Ok(file.to_string_lossy().into_owned())
    }
}

impl Core {
    fn guide_file(&self, path: &str) -> Option<PathBuf> {
        Some(self.cache.join("guides").join(safe(path)?))
    }

    fn kept_guide(&self, path: &str) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.guide_file(path)?).ok()?).ok()
    }

    async fn fetched_guide(&self, flow: &str, path: &str) -> Result<Value, GuideError> {
        let file = self.refresh_guide(flow, path).await?;
        let bytes = fs::read(file).map_err(|_| GuideError::Unreachable)?;
        serde_json::from_slice(&bytes).map_err(|_| GuideError::Unreachable)
    }

    /// `path` as the server has it now: downloaded when the kept copy is missing or out of date
    /// (its ETag no longer matches), else the kept copy.
    async fn refresh_guide(&self, flow: &str, path: &str) -> Result<PathBuf, GuideError> {
        let span = span("fetch_guide", flow);
        async {
            let file = self.guide_file(path).ok_or(GuideError::Unreachable)?;
            let mut tag_name = file.clone().into_os_string();
            tag_name.push(".etag");
            let tag = PathBuf::from(tag_name);
            let transport = self.shared.http.clone().ok_or(GuideError::Unreachable)?;
            let mut headers = vec![("x-request-id".to_owned(), flow.to_owned())];
            if file.is_file()
                && let Ok(etag) = fs::read_to_string(&tag)
            {
                headers.push(("If-None-Match".to_owned(), etag));
            }
            let started = self.shared.runtime.clock().now_ms();
            let hop = Hop {
                method: "GET".to_owned(),
                url: format!("{}/guides/{path}", self.forwarding_server()),
                headers,
                body: Vec::new(),
                timeout: TIMEOUT,
                connect_timeout: CONNECT_TIMEOUT,
                download_to: None,
            };
            let response = transport.send(hop).await.map_err(|error| {
                warn!(path, %error, "guide not fetched");
                GuideError::Unreachable
            })?;
            let status = response.status;
            let ms = self.shared.runtime.clock().now_ms() - started;
            info!(path, status, ms, "guide");
            match status {
                304 if file.is_file() => Ok(file),
                200 => {
                    let etag = response.header("ETag").map(str::to_owned);
                    let bytes = response
                        .bytes()
                        .await
                        .map_err(|_| GuideError::Unreachable)?;
                    let keep = || -> std::io::Result<()> {
                        if let Some(parent) = file.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        write_atomic(&file, &bytes)?;
                        match &etag {
                            Some(etag) => write_atomic(&tag, etag.as_bytes()),
                            None => fs::remove_file(&tag).or_else(|e| {
                                if e.kind() == std::io::ErrorKind::NotFound {
                                    Ok(())
                                } else {
                                    Err(e)
                                }
                            }),
                        }
                    };
                    keep().map_err(|error| {
                        warn!(path, %error, "guide not kept");
                        GuideError::Unreachable
                    })?;
                    Ok(file)
                }
                _ => Err(GuideError::Unreachable),
            }
        }
        .instrument(span)
        .await
    }
}
