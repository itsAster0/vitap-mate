//! Help pages the app reads from the server (`GET /guides/...`) instead of shipping them: JSON
//! and its images, kept in the cache folder as `guides/<path>` with the ETag beside it. A screen
//! shows the kept copy first (`cached_*`), then the server's (`fetch_*`, a 304 when unchanged),
//! so a fixed guide needs only a server deploy, not a release.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tracing::{Instrument, info, warn};
use vtop_client::client::Hop;

use crate::{Core, span};
use vmate_domain::guides::GuideError;
use vmate_domain::guides::GuideNote;
use vmate_domain::guides::GuidePage;
use vmate_domain::guides::GuideRelease;
use vmate_domain::guides::GuideSection;
use vmate_domain::guides::UpdatesGuide;

/// The JSON shape this app reads; the server bumps `schema` only for a change old apps can't read.
const SCHEMA: i64 = 1;
const UPDATES: &str = "updates.json";
const FORWARDING: &str = "forwarding.json";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(15);
/// Hard cap on a single guide JSON or image download (2 MiB).
const MAX_GUIDE_BYTES: usize = 2 * 1024 * 1024;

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
        self.shared
            .fs
            .exists(&file)
            .then(|| file.to_string_lossy().into_owned())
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
        serde_json::from_slice(&self.shared.fs.read_bytes(&self.guide_file(path)?).ok()?).ok()
    }

    async fn fetched_guide(&self, flow: &str, path: &str) -> Result<Value, GuideError> {
        let file = self.refresh_guide(flow, path).await?;
        let bytes = self
            .shared
            .fs
            .read_bytes(&file)
            .map_err(|_| GuideError::Unreachable)?;
        serde_json::from_slice(&bytes).map_err(|_| GuideError::Unreachable)
    }

    /// `path` as the server has it now: downloaded when the kept copy is missing or out of date
    /// (its ETag no longer matches), else the kept copy.
    async fn refresh_guide(&self, flow: &str, path: &str) -> Result<PathBuf, GuideError> {
        let span = span("fetch_guide", flow);
        async {
            let file = self.guide_file(path).ok_or(GuideError::Unreachable)?;
            let mut tag = file.clone().into_os_string();
            tag.push(".etag");
            self.download(
                flow,
                &format!("guides/{path}"),
                &file,
                Some(Path::new(&tag)),
            )
            .await?;
            Ok(file)
        }
        .instrument(span)
        .await
    }

    /// `GET {server}/{web_path}` written to `file` atomically, at most 2 MiB. With `tag`, the
    /// ETag is kept there and sent back, so an unchanged file answers 304 and stays as it is.
    pub(crate) async fn download(
        &self,
        flow: &str,
        web_path: &str,
        file: &Path,
        tag: Option<&Path>,
    ) -> Result<(), GuideError> {
        let transport = self.shared.http.clone().ok_or(GuideError::Unreachable)?;
        let mut headers = vec![("x-request-id".to_owned(), flow.to_owned())];
        if let Some(tag) = tag
            && self.shared.fs.exists(file)
            && let Ok(bytes) = self.shared.fs.read_bytes(tag)
            && let Ok(etag) = String::from_utf8(bytes)
        {
            headers.push(("If-None-Match".to_owned(), etag));
        }
        let server = self.configured_server().ok_or(GuideError::Unreachable)?;
        let started = self.shared.runtime.clock().now_ms();
        let hop = Hop {
            method: "GET".to_owned(),
            url: format!("{server}/{web_path}"),
            headers,
            body: Vec::new(),
            timeout: TIMEOUT,
            connect_timeout: CONNECT_TIMEOUT,
            download_to: None,
            retry: true,
        };
        let response = transport.send(hop).await.map_err(|error| {
            warn!(path = web_path, %error, "not downloaded");
            GuideError::Unreachable
        })?;
        let status = response.status;
        let ms = self.shared.runtime.clock().now_ms() - started;
        info!(path = web_path, status, ms, "download");
        match status {
            304 if tag.is_some() && self.shared.fs.exists(file) => Ok(()),
            200 => {
                let etag = response.header("ETag").map(str::to_owned);
                if response
                    .content_length()
                    .is_some_and(|len| len > MAX_GUIDE_BYTES as u64)
                {
                    warn!(path = web_path, "download exceeds size limit");
                    return Err(GuideError::Unreachable);
                }
                let mut response = response;
                let mut bytes = Vec::new();
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| GuideError::Unreachable)?
                {
                    if bytes.len().saturating_add(chunk.len()) > MAX_GUIDE_BYTES {
                        warn!(path = web_path, "download exceeds size limit");
                        return Err(GuideError::Unreachable);
                    }
                    bytes.extend_from_slice(&chunk);
                }
                let keep = || -> std::io::Result<()> {
                    if let Some(parent) = file.parent() {
                        self.shared.fs.create_dir_all(parent)?;
                    }
                    self.shared.fs.write_atomic(file, &bytes)?;
                    let Some(tag) = tag else { return Ok(()) };
                    match &etag {
                        Some(etag) => self.shared.fs.write_atomic(tag, etag.as_bytes()),
                        None => self.shared.fs.remove_file(tag).or_else(|e| {
                            if e.kind() == std::io::ErrorKind::NotFound {
                                Ok(())
                            } else {
                                Err(e)
                            }
                        }),
                    }
                };
                keep().map_err(|error| {
                    warn!(path = web_path, %error, "download not kept");
                    GuideError::Unreachable
                })
            }
            _ => Err(GuideError::Unreachable),
        }
    }
}
