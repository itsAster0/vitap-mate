//! Which of VTOP's static files the web view answers from its saved copies, and when a copy is
//! checked again. VTOP sends them all `no-store`, so the web view would download them on every
//! open; `VtopAssets.kt` keeps the files and makes the requests.

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;

/// What to do with one GET for a VTOP subresource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum VtopAssetPlan {
    /// Not a static file kept here: the web view loads it itself.
    Pass,
    /// Nothing saved yet: fetch it, then serve it.
    Fetch,
    /// A script: check it first (old JS on a new page can break it); the saved copy when the
    /// check fails.
    CheckFirst,
    /// Serve the saved copy; `recheck`: check it in the background too (a change shows next open).
    Serve { recheck: bool },
}

/// The plan for `path`, whose saved copy (if any) was last checked at `checked_ms`. Files under
/// `/vtop/webjars/` have the version in their path, so they are checked at most daily.
pub fn vtop_asset_plan(path: String, checked_ms: Option<i64>, now_ms: i64) -> VtopAssetPlan {
    let recheck_ms = if path.contains("..") {
        return VtopAssetPlan::Pass;
    } else if path.starts_with("/vtop/webjars/") {
        DAY_MS
    } else if path.starts_with("/vtop/assets/") {
        if path.to_ascii_lowercase().ends_with(".js") {
            return match checked_ms {
                None => VtopAssetPlan::Fetch,
                Some(_) => VtopAssetPlan::CheckFirst,
            };
        }
        MINUTE_MS
    } else {
        return VtopAssetPlan::Pass;
    };
    match checked_ms {
        None => VtopAssetPlan::Fetch,
        Some(at) => VtopAssetPlan::Serve {
            recheck: now_ms.saturating_sub(at) >= recheck_ms,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_files_wait_a_day_scripts_check_first() {
        let plan = |path: &str, checked| vtop_asset_plan(path.into(), checked, DAY_MS);
        assert_eq!(plan("/vtop/content", Some(0)), VtopAssetPlan::Pass);
        assert_eq!(plan("/vtop/assets/../x.css", None), VtopAssetPlan::Pass);
        assert_eq!(plan("/vtop/assets/a.css", None), VtopAssetPlan::Fetch);
        assert_eq!(
            plan("/vtop/assets/a.JS", Some(DAY_MS)),
            VtopAssetPlan::CheckFirst
        );
        assert_eq!(
            plan("/vtop/webjars/j.js", Some(1)),
            VtopAssetPlan::Serve { recheck: false }
        );
        assert_eq!(
            plan("/vtop/webjars/j.js", Some(0)),
            VtopAssetPlan::Serve { recheck: true }
        );
        assert_eq!(
            plan("/vtop/assets/a.png", Some(DAY_MS - 1)),
            VtopAssetPlan::Serve { recheck: false }
        );
    }
}
