//! Grades and the grade history, read and fetched; [`vtop_analytics::grades_plan`] builds
//! the records and does the GPA arithmetic.

use tracing::info;
use vtop_analytics::grades_plan::{GradeDetails, GradeHistory, Grades, PlanCourse, plan_courses};
use vtop_client::spec;
use vtop_client::types::{
    GradeDetailsData, GradeHistoryData, GradeViewData, SemesterData, TimetableData,
};

use crate::{Core, PAGES, SEMESTERS, TIMETABLE, traced, traced_sync};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

pub(crate) const GRADES: &str = spec::GRADES.file;

/// One course's breakdown: `pages/<semester>/grade_details/<course id>.json`.
const DETAILS: &str = spec::GRADE_DETAILS.file;

/// Not per semester: `pages/grade_history.json`.
const HISTORY: &str = spec::GRADE_HISTORY.file;

impl Core {
    /// `semester_id`'s cached grades. With an empty id, defaults to the second-to-last
    /// semester chronologically (falling back to the only semester when there is just one).
    pub fn cached_grades(&self, flow: String, semester_id: String) -> Option<Grades> {
        traced_sync("cached_grades", &flow, || {
            let semester = self.grade_semester(&semester_id)?;
            Ok(self.cached_grade_view(&semester).map(logged))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s grades and caches them. With an empty id, defaults to the
    /// second-to-last semester chronologically (falling back to the only semester when there
    /// is just one).
    pub async fn fetch_grades(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<Grades, CoreError> {
        traced("fetch_grades", &flow, async {
            let semester = self.grade_semester(&semester_id)?;
            let grades = self.fetch_grade_view(&semester).await?;
            Ok(logged(grades))
        })
        .await
    }

    /// The cached breakdown of `course_id` in `semester_id`'s grades.
    pub fn cached_grade_details(
        &self,
        flow: String,
        semester_id: String,
        course_id: String,
    ) -> Option<GradeDetails> {
        traced_sync("cached_grade_details", &flow, || {
            let path = self.details_path(&semester_id, &course_id)?;
            Ok(self
                .read_kept::<GradeDetailsData>(&path)
                .map(GradeDetails::from))
        })
        .ok()
        .flatten()
    }

    /// Fetches the breakdown of `course_id` (in `semester_id`'s cached
    /// grades) and caches it.
    pub async fn fetch_grade_details(
        &self,
        flow: String,
        semester_id: String,
        course_id: String,
    ) -> Result<GradeDetails, CoreError> {
        traced("fetch_grade_details", &flow, async {
            let path = self.details_path(&semester_id, &course_id)?;
            let data = self
                .saved(
                    &spec::GRADE_DETAILS,
                    Some(&semester_id),
                    &[("course_id", &course_id)],
                    Some(path),
                )
                .await?;
            let details = GradeDetails::from(data);
            info!(
                cutoffs = details.cutoffs.len(),
                sections = details.sections.len(),
                placeholder = details.placeholder,
                "grade details"
            );
            Ok(details)
        })
        .await
    }

    /// The cached grade history (not per semester).
    pub fn cached_grade_history(&self, flow: String) -> Option<GradeHistory> {
        traced_sync("cached_grade_history", &flow, || {
            Ok(self
                .read_kept::<GradeHistoryData>(&format!("{PAGES}/{HISTORY}"))
                .map(|data| logged_history(GradeHistory::from(data))))
        })
        .ok()
        .flatten()
    }

    /// Fetches the grade history and caches it.
    pub async fn fetch_grade_history(&self, flow: String) -> Result<GradeHistory, CoreError> {
        traced("fetch_grade_history", &flow, async {
            let path = format!("{PAGES}/{HISTORY}");
            let data = self
                .saved(&spec::GRADE_HISTORY, None, &[], Some(path))
                .await?;
            Ok(logged_history(GradeHistory::from(data)))
        })
        .await
    }

    /// The picked semester's courses from the cached timetable, for the
    /// planner; empty without one. No network.
    pub fn planner_courses(&self, flow: String) -> Vec<PlanCourse> {
        traced_sync("planner_courses", &flow, || {
            let courses = self
                .read_page::<TimetableData>(TIMETABLE)
                .map_or_default(|data| plan_courses(&data));
            info!(courses = courses.len(), "planner courses");
            Ok(courses)
        })
        .unwrap_or_default()
    }
}

impl Core {
    /// The semester to show for `requested`: `requested` when given, otherwise the
    /// second-to-last semester chronologically (index 1 in VTOP's newest-first list),
    /// falling back to the only semester when there is just one.
    fn grade_semester(&self, requested: &str) -> Result<String, CoreError> {
        let list = self
            .read_kept::<SemesterData>(SEMESTERS)
            .ok_or(CoreError::SemesterNeeded)?;
        if !requested.is_empty() {
            return self.semester_of(requested);
        }
        let picked = self.pick(&list).ok_or(CoreError::SemesterNeeded)?;
        Ok(default_grade_semester(&list).map_or(picked, str::to_owned))
    }

    fn cached_grade_view(&self, semester: &str) -> Option<Grades> {
        self.read_kept::<GradeViewData>(&format!("{PAGES}/{semester}/{GRADES}"))
            .map(|data| Grades::new(data, semester))
    }

    /// `semester` (one VTOP lists) fetched and cached.
    async fn fetch_grade_view(&self, semester: &str) -> Result<Grades, CoreError> {
        let path = format!("{PAGES}/{semester}/{GRADES}");
        let data = self
            .saved_as(
                Some(self.run_key(PageId::Grades, semester)),
                &spec::GRADES,
                Some(semester),
                &[],
                Some(path),
            )
            .await?;
        Ok(Grades::new(data, semester))
    }

    /// The breakdown's cache file, named from the course found in the
    /// semester's cached grades, never from the caller's text alone.
    fn details_path(&self, semester: &str, course_id: &str) -> Result<String, CoreError> {
        self.grade_semester(semester)?;
        let known = self
            .cached_grade_view(semester)
            .is_some_and(|grades| grades.courses.iter().any(|c| c.course_id == course_id));
        if semester.is_empty() || !known {
            return Err(CoreError::Other {
                reason: "Grade breakdown isn't available for this course.".into(),
            });
        }
        let file = course_id.replace(['/', '\\', '.'], "_");
        Ok(format!("{PAGES}/{semester}/{DETAILS}/{file}.json"))
    }
}

/// Second-to-last semester chronologically (index 1 in VTOP's newest-first list),
/// falling back to the only semester when there is just one.
fn default_grade_semester(list: &SemesterData) -> Option<&str> {
    list.semesters
        .get(1)
        .or_else(|| list.semesters.first())
        .map(|semester| semester.id.as_str())
}

fn logged(grades: Grades) -> Grades {
    info!(semester = %grades.semester_id, courses = grades.courses.len(), "grades");
    grades
}

/// Counts only: never the name or number.
fn logged_history(history: GradeHistory) -> GradeHistory {
    info!(
        courses = history.course_count,
        sessions = history.sessions.len(),
        "grade history"
    );
    history
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use vtop_client::types::{SemesterData, SemesterInfo};

    use super::{GRADES, default_grade_semester};
    use crate::{Core, PAGES, SEMESTERS};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "vmate-core-grades-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_grades(dir: &std::path::Path, semester: &str, code: &str) {
        let folder = dir.join(PAGES).join(semester);
        fs::create_dir_all(&folder).unwrap();
        let json = format!(
            r#"{{"courses":[{{"serial":"1","course_code":"{code}","course_title":"Course","course_type":"ETH","credits":"3.0","grade":"A","grand_total":"85","grading_type":"RG","course_id":"{semester}001"}}],"semesters":[],"semester_id":"{semester}","update_time":1}}"#
        );
        fs::write(folder.join(GRADES), json).unwrap();
    }

    #[test]
    fn default_grade_semester_picks_second_to_last_and_falls_back_for_single() {
        let sem = |id: &str| SemesterInfo {
            id: id.into(),
            name: id.into(),
        };
        let empty = SemesterData {
            semesters: vec![],
            update_time: 1,
        };
        assert_eq!(default_grade_semester(&empty), None);

        let one = SemesterData {
            semesters: vec![sem("AP2026271")],
            update_time: 1,
        };
        assert_eq!(default_grade_semester(&one), Some("AP2026271"));

        let two = SemesterData {
            semesters: vec![sem("AP2026272"), sem("AP2025264")],
            update_time: 1,
        };
        assert_eq!(default_grade_semester(&two), Some("AP2025264"));

        let three = SemesterData {
            semesters: vec![sem("AP2026271"), sem("AP2025264"), sem("AP2025261")],
            update_time: 1,
        };
        assert_eq!(default_grade_semester(&three), Some("AP2025264"));
    }

    #[test]
    fn cached_grades_defaults_to_second_to_last_regardless_of_global_pick() {
        let dir = temp_dir("multi");
        let list = r#"{"semesters":[{"id":"AP2026271","name":"Fall Semester 2026-27"},{"id":"AP2025264","name":"Winter Semester 2025-26"},{"id":"AP2025261","name":"Fall Semester 2025-26"}],"update_time":1}"#;
        fs::write(dir.join(SEMESTERS), list).unwrap();
        write_grades(&dir, "AP2026271", "CURR1001");
        write_grades(&dir, "AP2025264", "PREV2001");
        write_grades(&dir, "AP2025261", "OLD3001");

        let core = Core::for_test(&dir);

        // No global semester picked yet: refuses default grades.
        assert!(core.cached_grades("f".into(), String::new()).is_none());

        // Regardless of which semester is picked globally, default grades is the second-to-last.
        for picked in ["AP2026271", "AP2025264", "AP2025261"] {
            core.select_semester("f".into(), picked.into()).unwrap();
            let grades = core.cached_grades("f".into(), String::new()).unwrap();
            assert_eq!(grades.semester_id, "AP2025264", "picked={picked}");
            assert_eq!(grades.courses[0].code, "PREV2001", "picked={picked}");
        }

        // Explicit semester id still returns that exact semester.
        let explicit = core.cached_grades("f".into(), "AP2026271".into()).unwrap();
        assert_eq!(explicit.semester_id, "AP2026271");
        assert_eq!(explicit.courses[0].code, "CURR1001");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cached_grades_falls_back_to_only_semester_when_just_one() {
        let dir = temp_dir("single");
        let list =
            r#"{"semesters":[{"id":"AP2026271","name":"Fall Semester 2026-27"}],"update_time":1}"#;
        fs::write(dir.join(SEMESTERS), list).unwrap();
        write_grades(&dir, "AP2026271", "ONLY1001");

        let core = Core::for_test(&dir);
        core.select_semester("f".into(), "AP2026271".into())
            .unwrap();

        let grades = core.cached_grades("f".into(), String::new()).unwrap();
        assert_eq!(grades.semester_id, "AP2026271");
        assert_eq!(grades.courses[0].code, "ONLY1001");

        let _ = fs::remove_dir_all(&dir);
    }
}
