//! Grades and the grade history, read and fetched; [`vmate_domain::pages::grades_plan`] builds
//! the records and does the GPA arithmetic.

use tracing::{info, warn};
use vmate_domain::pages::grades_plan::{
    GradeDetails, GradeHistory, Grades, PlanCourse, plan_courses,
};
use vtop_core::spec;
use vtop_core::types::{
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

#[uniffi::export]
impl Core {
    /// `semester_id`'s cached grades. With an empty id the picked semester's,
    /// or, while it has none (grades come once a semester ends), the one
    /// before it, as the Flutter app opens the page.
    pub fn cached_grades(&self, flow: String, semester_id: String) -> Option<Grades> {
        traced_sync("cached_grades", &flow, || {
            let (semester, previous) = self.grade_semesters(&semester_id)?;
            let own = self.cached_grade_view(&semester);
            let fallback = || {
                previous
                    .as_deref()
                    .and_then(|previous| self.cached_grade_view(previous))
                    .filter(|grades| !grades.courses.is_empty())
            };
            Ok(match own {
                Some(grades) if !grades.courses.is_empty() => Some(grades),
                own => fallback().or(own),
            }
            .map(logged))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s grades and caches them. With an empty id the
    /// picked semester's, and the one before it while the picked one has
    /// none (that one's cached copy when its fetch fails).
    pub async fn fetch_grades(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<Grades, CoreError> {
        traced("fetch_grades", &flow, async {
            let (semester, previous) = self.grade_semesters(&semester_id)?;
            let own = self.fetch_grade_view(&semester).await?;
            let Some(previous) = previous.filter(|_| own.courses.is_empty()) else {
                return Ok(logged(own));
            };
            info!(semester = %semester, previous = %previous, "no grades yet, the semester before");
            match self.fetch_grade_view(&previous).await {
                Ok(grades) if !grades.courses.is_empty() => Ok(logged(grades)),
                Ok(_) => Ok(logged(own)),
                Err(error) => {
                    warn!(error = error.kind(), "semester before not fetched");
                    Ok(logged(
                        self.cached_grade_view(&previous)
                            .filter(|grades| !grades.courses.is_empty())
                            .unwrap_or(own),
                    ))
                }
            }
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
    /// The semester to show and, for an empty `requested`, the one before
    /// the pick to fall back to.
    fn grade_semesters(&self, requested: &str) -> Result<(String, Option<String>), CoreError> {
        let list = self
            .read_kept::<SemesterData>(SEMESTERS)
            .ok_or(CoreError::SemesterNeeded)?;
        if !requested.is_empty() {
            return Ok((self.semester_of(requested)?, None));
        }
        let picked = self.pick(&list).ok_or(CoreError::SemesterNeeded)?;
        let previous = list
            .semesters
            .iter()
            .position(|semester| semester.id == picked)
            .and_then(|at| list.semesters.get(at + 1))
            .map(|semester| semester.id.clone());
        Ok((picked, previous))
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
        self.grade_semesters(semester)?;
        let known = self
            .cached_grade_view(semester)
            .is_some_and(|grades| grades.courses.iter().any(|c| c.course_id == course_id));
        if semester.is_empty() || !known {
            return Err(CoreError::Other {
                reason: format!("no course {course_id} in {semester}'s grades"),
            });
        }
        let file = course_id.replace(['/', '\\', '.'], "_");
        Ok(format!("{PAGES}/{semester}/{DETAILS}/{file}.json"))
    }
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
