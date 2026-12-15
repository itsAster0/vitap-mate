//! VIT-AP faculty directory and per-faculty detail caching, fetching, and timetable lookup.

use std::collections::HashMap;

use tracing::info;
use vtop_analytics::faculty::{
    FacultyDetail, FacultyDirectory, FacultyLookup, build_lookup, match_faculty_entry,
};
use vtop_client::course_pages::plain_id;
use vtop_client::spec;
use vtop_client::types::{FacultyDetailData, FacultyDirectoryData};

use crate::{Core, PAGES, traced, traced_sync};
use vmate_domain::policy::problem::CoreError;

/// Not per semester: straight under `pages/`.
const DIRECTORY: &str = spec::FACULTY_DIRECTORY.file;
/// Per-faculty detail folder: `pages/faculty/<emp_id>.json`.
const DETAILS_DIR: &str = spec::FACULTY_DETAIL.file;

impl Core {
    /// Cached faculty directory, enriched with cabin/email from any cached detail pages.
    pub fn cached_faculty(&self, flow: String) -> Option<FacultyDirectory> {
        traced_sync("cached_faculty", &flow, || {
            Ok(self.read_faculty_directory_raw().map(|data| {
                let details = self.cached_faculty_details_map();
                logged_directory(FacultyDirectory::build(data, &details))
            }))
        })
        .ok()
        .flatten()
    }

    /// Fetches the faculty directory from VTOP and caches it under `pages/faculty.json`.
    pub async fn fetch_faculty(&self, flow: String) -> Result<FacultyDirectory, CoreError> {
        traced("fetch_faculty", &flow, async {
            let data = self
                .saved(
                    &spec::FACULTY_DIRECTORY,
                    None,
                    &[],
                    Some(format!("{PAGES}/{DIRECTORY}")),
                )
                .await?;
            let details = self.cached_faculty_details_map();
            Ok(logged_directory(FacultyDirectory::build(data, &details)))
        })
        .await
    }

    /// Cached detail record for `emp_id`, if already fetched.
    pub fn cached_faculty_detail(&self, flow: String, emp_id: String) -> Option<FacultyDetail> {
        traced_sync("cached_faculty_detail", &flow, || {
            let id = valid_emp_id(&emp_id)?;
            let Some(data) = self.read_kept::<FacultyDetailData>(&detail_path(id)) else {
                return Ok(None);
            };
            let dir = self.read_faculty_directory_raw();
            let summary = dir
                .as_ref()
                .and_then(|d| d.entries.iter().find(|e| e.emp_id == id));
            Ok(Some(logged_detail(FacultyDetail::from_data(data, summary))))
        })
        .ok()
        .flatten()
    }

    /// Fetches one faculty member's detail page (`hrms/EmployeeSearch1ForStudent`) and caches it.
    pub async fn fetch_faculty_detail(
        &self,
        flow: String,
        emp_id: String,
    ) -> Result<FacultyDetail, CoreError> {
        traced("fetch_faculty_detail", &flow, async {
            let id = valid_emp_id(&emp_id)?.to_owned();
            let data = self
                .saved(
                    &spec::FACULTY_DETAIL,
                    None,
                    &[("emp_id", &id)],
                    Some(detail_path(&id)),
                )
                .await?;
            let dir = self.read_faculty_directory_raw();
            let summary = dir
                .as_ref()
                .and_then(|d| d.entries.iter().find(|e| e.emp_id == id));
            Ok(logged_detail(FacultyDetail::from_data(data, summary)))
        })
        .await
    }

    /// Resolves a timetable or course faculty string against the cached directory and any cached
    /// detail page. Zero network calls.
    pub fn lookup_faculty(&self, flow: String, query: String) -> Option<FacultyLookup> {
        traced_sync("lookup_faculty", &flow, || {
            let Some(dir) = self.read_faculty_directory_raw() else {
                return Ok(None);
            };
            let Some(entry) = match_faculty_entry(&query, &dir.entries) else {
                return Ok(None);
            };
            let detail = self.read_kept::<FacultyDetailData>(&detail_path(&entry.emp_id));
            Ok(Some(build_lookup(entry, detail)))
        })
        .ok()
        .flatten()
    }

    /// Resolves a timetable or course faculty string and fetches their detail page on demand
    /// (fetching the directory first if not cached yet). Returns `Ok(None)` when no matching
    /// faculty exists in VTOP's directory.
    pub async fn fetch_faculty_for_name(
        &self,
        flow: String,
        query: String,
    ) -> Result<Option<FacultyDetail>, CoreError> {
        traced("fetch_faculty_for_name", &flow, async {
            let dir = match self.read_faculty_directory_raw() {
                Some(cached) => cached,
                None => {
                    self.saved(
                        &spec::FACULTY_DIRECTORY,
                        None,
                        &[],
                        Some(format!("{PAGES}/{DIRECTORY}")),
                    )
                    .await?
                }
            };
            let Some(entry) = match_faculty_entry(&query, &dir.entries).cloned() else {
                return Ok(None);
            };
            let data = self
                .saved(
                    &spec::FACULTY_DETAIL,
                    None,
                    &[("emp_id", &entry.emp_id)],
                    Some(detail_path(&entry.emp_id)),
                )
                .await?;
            Ok(Some(logged_detail(FacultyDetail::from_data(
                data,
                Some(&entry),
            ))))
        })
        .await
    }

    fn read_faculty_directory_raw(&self) -> Option<FacultyDirectoryData> {
        self.read_kept::<FacultyDirectoryData>(&format!("{PAGES}/{DIRECTORY}"))
    }

    /// Reads all locally cached `pages/faculty/<emp_id>.json` records so the directory view
    /// reflects known cabins and emails offline.
    fn cached_faculty_details_map(&self) -> HashMap<String, FacultyDetailData> {
        let prefix = format!("{PAGES}/{DETAILS_DIR}/");
        let mut details = HashMap::new();
        if let Some(ram_paths) = self.demo_preview_list_prefix(&prefix) {
            for rel in ram_paths {
                if rel.ends_with(".json")
                    && let Some(detail) = self.read_kept::<FacultyDetailData>(&rel)
                    && !detail.emp_id.is_empty()
                {
                    details.insert(detail.emp_id.clone(), detail);
                }
            }
            return details;
        }
        let dir_path = self.at(format!("{PAGES}/{DETAILS_DIR}"));
        let Ok(entries) = self.shared.fs.list_dir(&dir_path) else {
            return details;
        };
        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let Some(file_name) = entry.name.to_str() else {
                continue;
            };
            if !file_name.ends_with(".json") {
                continue;
            }
            let rel = format!("{prefix}{file_name}");
            if let Some(detail) = self.read_kept::<FacultyDetailData>(&rel)
                && !detail.emp_id.is_empty()
            {
                details.insert(detail.emp_id.clone(), detail);
            }
        }
        details
    }
}

fn valid_emp_id(raw: &str) -> Result<&str, CoreError> {
    plain_id(raw, "faculty id").map_err(|error| CoreError::Other {
        reason: error.to_string(),
    })
}

fn detail_path(emp_id: &str) -> String {
    format!("{PAGES}/{DETAILS_DIR}/{emp_id}.json")
}

/// Counts and flags only: never a name, email, cabin or phone number.
fn logged_directory(dir: FacultyDirectory) -> FacultyDirectory {
    let with_cabin = dir.entries.iter().filter(|e| e.cabin.is_some()).count();
    info!(
        entries = dir.entries.len(),
        schools = dir.schools.len(),
        with_cabin,
        "faculty directory"
    );
    dir
}

/// Counts and flags only: never a name, email, cabin or phone number.
fn logged_detail(detail: FacultyDetail) -> FacultyDetail {
    info!(
        has_cabin = detail.cabin.is_some(),
        has_email = detail.email.is_some(),
        has_photo = !detail.photo.is_empty(),
        open_hours = detail.open_hours.len(),
        "faculty detail"
    );
    detail
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use vtop_client::types::{FacultyDirectoryEntry, FacultyOpenHour as RawOpenHour};

    fn test_core() -> Arc<Core> {
        let fs: Arc<dyn crate::store::fs::FileSystem> =
            Arc::new(crate::store::fs::InMemoryFs::new());
        let clock = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
        let runtime = Arc::new(crate::runtime::Runtime::simulated(clock));
        let shared = crate::Shared::for_sim(fs.clone(), runtime.clone());
        Core::open_with_fs_and_runtime(
            std::path::PathBuf::from("/sim/faculty/data"),
            std::path::PathBuf::from("/sim/faculty/cache"),
            fs,
            runtime,
            shared,
        )
        .unwrap()
    }

    #[test]
    fn cached_directory_merges_cached_details_and_resolves_timetable_names() {
        let core = test_core();
        let dir = FacultyDirectoryData {
            entries: vec![
                FacultyDirectoryEntry {
                    emp_id: "70123".into(),
                    name: "Dr. Asha Rao".into(),
                    designation: "Associate Professor".into(),
                    school: "SCOPE".into(),
                },
                FacultyDirectoryEntry {
                    emp_id: "70456".into(),
                    name: "Kankanala Srinivas".into(),
                    designation: "Professor".into(),
                    school: "SENSE".into(),
                },
            ],
            update_time: 1_750_000_000,
        };
        let dir_file = format!("{PAGES}/{DIRECTORY}");
        core.make_folder_of(&dir_file);
        core.try_write_plain(&dir_file, &dir).expect("write dir");

        let before = core.cached_faculty("f1".into()).expect("cached dir");
        assert_eq!(before.entries.len(), 2);
        assert_eq!(before.schools, vec!["SCOPE", "SENSE"]);
        assert!(before.entries.iter().all(|e| e.cabin.is_none()));

        let detail = FacultyDetailData {
            emp_id: "70123".into(),
            name: "Dr. Asha Rao".into(),
            designation: "Associate Professor".into(),
            department: "CSE".into(),
            school: "SCOPE".into(),
            email: "asha.rao@vitap.ac.in".into(),
            cabin: "CB-214".into(),
            intercom: "5124".into(),
            mobile: String::new(),
            research: "Distributed Systems".into(),
            photo: String::new(),
            open_hours: vec![RawOpenHour {
                day: "MON".into(),
                timings: "02:00 PM - 04:00 PM".into(),
            }],
            extra: Vec::new(),
            update_time: 1_750_000_050,
        };
        let detail_file = detail_path("70123");
        core.make_folder_of(&detail_file);
        core.try_write_plain(&detail_file, &detail)
            .expect("write detail");

        let after = core.cached_faculty("f2".into()).expect("enriched dir");
        let asha = after
            .entries
            .iter()
            .find(|e| e.emp_id == "70123")
            .expect("asha");
        assert_eq!(asha.cabin.as_deref(), Some("CB-214"));
        assert_eq!(asha.email.as_deref(), Some("asha.rao@vitap.ac.in"));

        let lookup = core
            .lookup_faculty("f3".into(), "Asha Rao - SCOPE".into())
            .expect("matched");
        assert_eq!(lookup.emp_id, "70123");
        assert_eq!(lookup.cabin.as_deref(), Some("CB-214"));
        assert!(lookup.detail.is_some());

        let uncached_lookup = core
            .lookup_faculty("f4".into(), "KANKANALA SRINIVAS - SENSE".into())
            .expect("matched uncached");
        assert_eq!(uncached_lookup.emp_id, "70456");
        assert!(uncached_lookup.detail.is_none());

        assert!(
            core.cached_faculty_detail("f5".into(), "../bad".into())
                .is_none()
        );
    }
}
