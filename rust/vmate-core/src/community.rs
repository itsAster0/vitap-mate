//! Community projects page, a public `community:page` query: the last good answer kept in
//! `community.json` with the link hosts the student agreed to open, icons kept by name in
//! `cache/community/`, and the owner's draft (`community:preview`), never kept.
//!
//! Invariants:
//! - Runs signed out and in the demo, and never sends cookies, a JWT or the regno.
//! - Any failure (no internet, a bad answer, a newer schema, over 256 KB) leaves the kept page
//!   alone; a copy kept from another server is not shown.
//! - `community.json` survives sign-out (it is not one of `STUDENT_FILES`): the page is public
//!   and `opened` belongs to the phone.
//! - An icon's name changes with its picture, so a kept icon is never asked for again.
//!
//! Locks: `store::Locks::community` (Level 3) serialises the file's read-modify-write; it is never
//! held across `.await`.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::PoisonError;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{Instrument, info, warn};

use crate::remote::backend::{Kind, auth};
use crate::{Core, span};
use vmate_domain::community::{self, CommunityPage, CommunityProject};
use vmate_domain::guides::GuideError;

pub(crate) const FILE: &str = "community.json";
/// Icons in the cache folder: when Android clears it they download again, and the page itself is
/// safe in the data folder.
const ICONS: &str = "community";
const PAGE: &str = "community:page";
const PREVIEW: &str = "community:preview";
/// A page is a few KB; anything far bigger is not ours.
const MAX_BYTES: usize = 256 * 1024;

/// On-disk JSON shape of `community.json`. A damaged file reads as empty.
#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredCommunity {
    /// Normalized server URL `page` came from.
    #[serde(default)]
    server: String,
    /// The answer as it came, so a newer app can read fields an older one ignored.
    #[serde(default)]
    page: Option<Value>,
    /// Project id to the host of the link the student agreed to open.
    #[serde(default)]
    opened: BTreeMap<String, String>,
}

/// Every project on `page`, the big one first.
fn projects(page: &CommunityPage) -> impl Iterator<Item = &CommunityProject> {
    page.top.iter().chain(
        page.sections
            .iter()
            .flat_map(|s| &s.rows)
            .flat_map(|r| &r.projects),
    )
}

impl Core {
    /// The kept page, read again so ended projects are gone; None before the first good page or
    /// when it came from another server.
    pub fn cached_community(&self) -> Option<CommunityPage> {
        let server = self.community_server()?;
        let stored = self.read_community();
        if stored.server != server {
            return None;
        }
        community::read(stored.page.as_ref()?, self.shared.unix_now()).ok()
    }

    /// The server's page, kept when it reads and differs from the kept one. Cheap to repeat: an
    /// unchanged page writes and removes nothing.
    pub async fn fetch_community(&self, flow: String) -> Result<CommunityPage, GuideError> {
        let span = span("fetch_community", &flow);
        async {
            let server = self.community_server().ok_or(GuideError::Unreachable)?;
            let raw = self.community_call(&flow, PAGE, json!({})).await?;
            let page = community::read(&raw, self.shared.unix_now())?;
            if self.keep_community(&server, raw, &page) {
                info!("community page saved");
                self.drop_unused_icons(&page);
            }
            Ok(page)
        }
        .instrument(span)
        .await
    }

    /// Where the kept icon named `icon` is, or None.
    pub fn cached_community_icon(&self, icon: String) -> Option<String> {
        let file = self.icon_file(&icon)?;
        self.shared
            .fs
            .exists(&file)
            .then(|| file.to_string_lossy().into_owned())
    }

    /// Where the icon named `icon` is, downloaded only when not kept.
    pub async fn fetch_community_icon(
        &self,
        flow: String,
        icon: String,
    ) -> Result<String, GuideError> {
        let file = self.icon_file(&icon).ok_or(GuideError::Unreachable)?;
        if !self.shared.fs.exists(&file) {
            let web_path = format!("community/icons/{icon}");
            self.download(&flow, &web_path, &file, None)
                .instrument(span("fetch_community_icon", &flow))
                .await?;
        }
        Ok(file.to_string_lossy().into_owned())
    }

    /// Whether project `id`'s link `url` may open now: once the student agreed to its host
    /// (`agreed` records that). A link that moved to another host asks again.
    pub fn open_community(&self, flow: String, id: String, url: String, agreed: bool) -> bool {
        span("open_community", &flow).in_scope(|| {
            let Some(host) = community::host_of(&url).map(str::to_ascii_lowercase) else {
                warn!("community link has no host");
                return false;
            };
            let _file = self
                .shared
                .locks
                .community
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut stored = self.read_community();
            if stored.opened.get(&id) == Some(&host) {
                return true;
            }
            if !agreed {
                return false;
            }
            stored.opened.insert(id, host);
            self.write_plain(FILE, &stored);
            true
        })
    }

    /// The owner's unpublished page for preview `code`, never kept; None when the code is wrong
    /// or has run out.
    pub async fn fetch_community_draft(
        &self,
        flow: String,
        code: String,
    ) -> Result<Option<CommunityPage>, GuideError> {
        let span = span("fetch_community_draft", &flow);
        async {
            self.community_server().ok_or(GuideError::Unreachable)?;
            let raw = self
                .community_call(&flow, PREVIEW, json!({ "code": code }))
                .await?;
            if raw.is_null() {
                return Ok(None);
            }
            community::read(&raw, self.shared.unix_now()).map(Some)
        }
        .instrument(span)
        .await
    }
}

impl Core {
    fn community_server(&self) -> Option<String> {
        Some(auth::normalize_server(&self.configured_server()?))
    }

    fn read_community(&self) -> StoredCommunity {
        self.read(FILE).unwrap_or_default()
    }

    fn icon_file(&self, icon: &str) -> Option<PathBuf> {
        community::is_icon_name(icon).then(|| self.cache.join(ICONS).join(icon))
    }

    /// One public query's answer, refused past [`MAX_BYTES`].
    async fn community_call(
        &self,
        flow: &str,
        path: &str,
        args: Value,
    ) -> Result<Value, GuideError> {
        let raw = self
            .public_call(flow, Kind::Query, path, args)
            .await
            .map_err(|error| {
                info!(path, code = error.code(), "community page not fetched");
                GuideError::Unreachable
            })?;
        if raw.to_string().len() > MAX_BYTES {
            warn!(path, "community page exceeds size limit");
            return Err(GuideError::Unreachable);
        }
        Ok(raw)
    }

    /// Saves `raw` from `server` unless it is the kept page already; `opened` keeps only
    /// projects still on `page`. True when it was written.
    fn keep_community(&self, server: &str, raw: Value, page: &CommunityPage) -> bool {
        let _file = self
            .shared
            .locks
            .community
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut stored = self.read_community();
        if stored.server == server && stored.page.as_ref() == Some(&raw) {
            return false;
        }
        let ids: BTreeSet<&str> = projects(page).map(|p| p.id.as_str()).collect();
        stored.opened.retain(|id, _| ids.contains(id.as_str()));
        stored.server = server.to_owned();
        stored.page = Some(raw);
        match self.try_write_plain(FILE, &stored) {
            Ok(()) => true,
            Err(error) => {
                warn!(%error, "community page not saved");
                false
            }
        }
    }

    /// Removes kept icons `page` doesn't name. A failed removal stays until the next new page.
    fn drop_unused_icons(&self, page: &CommunityPage) {
        let names: BTreeSet<&str> = projects(page).filter_map(|p| p.icon.as_deref()).collect();
        let dir = self.cache.join(ICONS);
        // No folder yet: no icon was ever kept.
        let Ok(entries) = self.shared.fs.list_dir(&dir) else {
            return;
        };
        for entry in entries.iter().filter(|e| !e.is_dir) {
            if entry.name.to_str().is_some_and(|name| names.contains(name)) {
                continue;
            }
            if let Err(error) = self.shared.fs.remove_file(&dir.join(&entry.name)) {
                warn!(%error, "unused community icon not removed");
            }
        }
    }
}
