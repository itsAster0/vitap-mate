//! The VTOP pages the signed-in student opened lately in the in-app VTOP, newest first, in
//! `vtop_recent.json` (the JSON the Flutter app's `VtopRecentPages` kept in SharedPreferences);
//! another student's list reads as empty.

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::{Core, traced_sync};

pub(crate) const FILE: &str = "vtop_recent.json";
const KEEP: usize = 6;

/// A page in VTOP's sidebar, under its sidebar `section`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct VtopRecentPage {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub section: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StoredRecent {
    /// The student's username, upper case.
    #[serde(default)]
    user: String,
    #[serde(default)]
    pages: Vec<VtopRecentPage>,
}

impl StoredRecent {
    /// The pages, when they are `user`'s.
    fn of(self, user: &str) -> Vec<VtopRecentPage> {
        if !self.user.eq_ignore_ascii_case(user) {
            return Vec::new();
        }
        self.pages
            .into_iter()
            .filter(|page| !page.url.is_empty() && !page.title.is_empty())
            .collect()
    }

    /// `pages` with `page` first, for `user`.
    fn visited(self, user: &str, page: VtopRecentPage) -> Self {
        let mut pages = vec![page.clone()];
        pages.extend(self.of(user).into_iter().filter(|old| old.url != page.url));
        pages.truncate(KEEP);
        Self {
            user: user.to_uppercase(),
            pages,
        }
    }
}

#[uniffi::export]
impl Core {
    /// The signed-in student's recent VTOP pages. `legacy` is the list older versions kept in
    /// SharedPreferences, taken over once while there is no file yet.
    pub fn vtop_recent(&self, flow: String, legacy: Option<String>) -> Vec<VtopRecentPage> {
        let user = self.signed_in_user(flow.clone());
        traced_sync("vtop_recent", &flow, || {
            let stored = self.read::<StoredRecent>(FILE).or_else(|| {
                let taken: StoredRecent = serde_json::from_str(&legacy?).ok()?;
                self.write_plain(FILE, &taken);
                Some(taken)
            });
            Ok(user
                .zip(stored)
                .map(|(user, stored)| stored.of(&user))
                .unwrap_or_default())
        })
        .unwrap_or_default()
    }

    /// Puts `page` first in the signed-in student's list; returns the new list.
    pub fn vtop_visited(&self, flow: String, page: VtopRecentPage) -> Vec<VtopRecentPage> {
        let Some(user) = self.signed_in_user(flow.clone()) else {
            return Vec::new();
        };
        traced_sync("vtop_visited", &flow, || {
            let stored = self.read::<StoredRecent>(FILE).unwrap_or_default();
            if page.url.is_empty() {
                return Ok(stored.of(&user));
            }
            let next = stored.visited(&user, page);
            self.write_plain(FILE, &next);
            Ok(next.pages)
        })
        .unwrap_or_default()
    }
}
