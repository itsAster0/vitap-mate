//! Biometric history, read and fetched; [`vmate_domain::pages::biometric`] builds the days.
//! Cached per account and day (`pages/biometric/<epoch day>.json`; signing out removes
//! `pages/`), so a range reuses the days it already has. Port of the Flutter app's
//! `lib/features/biometric/` (`biometric_history_page.dart`).

use tracing::info;
use vmate_domain::pages::biometric::{BiometricDay, is_complete, validate_range, vtop_date};
use vtop_core::types::BiometricData;

use crate::{Core, PAGES, traced, traced_sync};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

const DIR: &str = vtop_core::spec::BIOMETRIC.file;

#[uniffi::export]
impl Core {
    /// `day`'s cached punches (days since 1970-01-01, in India).
    pub fn cached_biometric(&self, flow: String, day: i32) -> Option<BiometricDay> {
        traced_sync("cached_biometric", &flow, || {
            Ok(self
                .cached_day(day)
                .map(|data| logged(BiometricDay::new(day, &data))))
        })
        .ok()
        .flatten()
    }

    /// Whether a picked `day` is worth fetching again: its saved copy was fetched before the day
    /// ended (VTOP may add punches) and not within the last minute.
    pub fn biometric_refetch(&self, flow: String, day: i32) -> bool {
        let now = self.shared.runtime.clock().now_ms() / 1000;
        self.cached_biometric(flow, day)
            .is_some_and(|d| !d.complete && now - d.updated_at >= 60)
    }

    /// Fetches `day`'s punches and caches them.
    pub async fn fetch_biometric(&self, flow: String, day: i32) -> Result<BiometricDay, CoreError> {
        traced("fetch_biometric", &flow, async {
            Ok(logged(BiometricDay::new(day, &self.fetch_day(day).await?)))
        })
        .await
    }

    /// The cached days from `from` to `to` (both included), oldest first;
    /// days never fetched are left out.
    pub fn cached_biometric_range(&self, flow: String, from: i32, to: i32) -> Vec<BiometricDay> {
        traced_sync("cached_biometric_range", &flow, || {
            let days: Vec<_> = validate_range(from, to)?
                .filter_map(|day| {
                    self.cached_day(day)
                        .map(|data| BiometricDay::new(day, &data))
                })
                .collect();
            info!(days = days.len(), "biometric range cached");
            Ok(days)
        })
        .unwrap_or_default()
    }

    /// Every day from `from` to `to` (both included, at most 14), oldest
    /// first: complete days from the cache, the others fetched one at a
    /// time and cached.
    pub async fn fetch_biometric_range(
        &self,
        flow: String,
        from: i32,
        to: i32,
    ) -> Result<Vec<BiometricDay>, CoreError> {
        traced("fetch_biometric_range", &flow, async {
            let mut days = Vec::new();
            let mut fetched = 0;
            for day in validate_range(from, to)? {
                let data = match self.cached_day(day).filter(|data| is_complete(day, data)) {
                    Some(data) => data,
                    None => {
                        fetched += 1;
                        self.fetch_day(day).await?
                    }
                };
                days.push(BiometricDay::new(day, &data));
            }
            info!(
                days = days.len(),
                fetched,
                punches = days.iter().map(|day| day.punches.len()).sum::<usize>(),
                "biometric range"
            );
            Ok(days)
        })
        .await
    }
}

impl Core {
    pub(crate) fn cached_day(&self, day: i32) -> Option<BiometricData> {
        self.read_kept(&format!("{PAGES}/{DIR}/{day}.json"))
    }

    pub(crate) async fn fetch_day(&self, day: i32) -> Result<BiometricData, CoreError> {
        let text = vtop_date(day);
        self.saved_as(
            Some(self.run_key(PageId::Biometric, day.to_string())),
            &vtop_core::spec::BIOMETRIC,
            None,
            &[("date", &text)],
            Some(format!("{PAGES}/{DIR}/{day}.json")),
        )
        .await
    }
}

/// Counts only: never a time or place.
fn logged(day: BiometricDay) -> BiometricDay {
    info!(
        punches = day.punches.len(),
        entries = day.entries,
        exits = day.exits,
        complete = day.complete,
        "biometric"
    );
    day
}

#[cfg(test)]
mod tests;
