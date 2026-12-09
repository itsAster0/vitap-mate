//! Course page: this semester's courses grouped by code, a course's sections
//! (the student's one found from the timetable) and a section's lecture plan
//! with its material, and the files saved to the app's files dir.

use tracing::info;
use vtop_analytics::course_page::{
    CoursePage, CoursePart, CourseSection, CourseView, FileLink, is_lab, my_class,
};
use vtop_client::VtopError;
use vtop_client::inputs::{CourseFilePath, SemesterId};
use vtop_client::spec;
use vtop_client::types::{CoursePageClasses, CoursePageCourses, CoursePageDetail, TimetableData};

use crate::{Core, TIMETABLE, traced, traced_sync};
use vmate_domain::policy::problem::CoreError;

const COURSES: &str = spec::COURSE_PAGE_COURSES.file;
/// A course's sections: `course_page/classes/<course id>.json`.
const CLASSES: &str = spec::COURSE_PAGE_CLASSES.file;
/// A section's lecture plan: `course_page/plan/<class id>.json`.
const PLANS: &str = spec::COURSE_PAGE_DETAIL.file;

impl Core {
    /// The selected semester's cached course list.
    pub fn cached_course_page(&self, flow: String) -> Option<CoursePage> {
        traced_sync("cached_course_page", &flow, || {
            Ok(self
                .read_page::<CoursePageCourses>(COURSES)
                .map(|data| logged(CoursePage::from(data))))
        })
        .ok()
        .flatten()
    }

    /// Fetches the selected semester's course list and caches it.
    pub async fn fetch_course_page(&self, flow: String) -> Result<CoursePage, CoreError> {
        traced("fetch_course_page", &flow, async {
            let data = self.fetch(&spec::COURSE_PAGE_COURSES, None, &[]).await?;
            Ok(logged(data.into()))
        })
        .await
    }

    /// `course_id`'s saved sections and the shown one's plan ([`CourseView::selected`]);
    /// none until both are saved. When `match_timetable` is false, the student's section is
    /// not inferred from the timetable.
    pub fn cached_course_view(
        &self,
        flow: String,
        course_id: String,
        class_id: Option<String>,
        match_timetable: bool,
    ) -> Option<CourseView> {
        traced_sync("cached_course_view", &flow, || {
            let course_id = plain(&course_id)?;
            let Some(classes) = self.read_page::<CoursePageClasses>(&classes_file(course_id))
            else {
                return Ok(None);
            };
            let mut view = self.view(course_id, classes, class_id.as_deref(), match_timetable);
            if let Some(selected) = &view.selected {
                let Some(detail) = self.read_page::<CoursePageDetail>(&plan_file(selected)) else {
                    return Ok(None);
                };
                view.updated_at = view.updated_at.max(detail.update_time as i64);
                view.add_plan(detail);
            }
            Ok(Some(logged_view(view)))
        })
        .ok()
        .flatten()
    }

    /// Fetches `course_id`'s sections, then the plan of `class_id` (else the
    /// student's section when `match_timetable` is true, else the only one), and caches both.
    /// Reuses cached class sections (under 24 h old) when they already name the target class's
    /// `erp_id`, cutting repeat refreshes from 2 VTOP requests down to 1.
    pub async fn fetch_course_view(
        &self,
        flow: String,
        course_id: String,
        class_id: Option<String>,
        match_timetable: bool,
    ) -> Result<CourseView, CoreError> {
        const CLASSES_CACHE_SECS: i64 = 7 * 86_400;
        traced("fetch_course_view", &flow, async {
            let course_id = plain(&course_id)?;
            let now_s = self.schedule.runtime.clock().now_ms() / 1000;
            let cached_classes = self
                .read_page::<CoursePageClasses>(&classes_file(course_id))
                .filter(|c| now_s.saturating_sub(c.update_time as i64) < CLASSES_CACHE_SECS);
            let classes = match cached_classes {
                Some(cached) => {
                    let probe = self.view(
                        course_id,
                        cached.clone(),
                        class_id.as_deref(),
                        match_timetable,
                    );
                    let has_selected_erp = probe.selected.as_deref().is_some_and(|sel| {
                        cached
                            .classes
                            .iter()
                            .any(|c| c.class_id == sel && !c.erp_id.is_empty())
                    });
                    if has_selected_erp {
                        cached
                    } else {
                        self.fetch(
                            &spec::COURSE_PAGE_CLASSES,
                            Some(&classes_file(course_id)),
                            &[("course_id", course_id)],
                        )
                        .await?
                    }
                }
                None => {
                    self.fetch(
                        &spec::COURSE_PAGE_CLASSES,
                        Some(&classes_file(course_id)),
                        &[("course_id", course_id)],
                    )
                    .await?
                }
            };
            let mut view = self.view(
                course_id,
                classes.clone(),
                class_id.as_deref(),
                match_timetable,
            );
            if let Some(selected) = view.selected.clone() {
                let erp_id = classes
                    .classes
                    .iter()
                    .find(|class| class.class_id == selected)
                    .map_or_default(|class| class.erp_id.clone());
                let detail = self
                    .fetch(
                        &spec::COURSE_PAGE_DETAIL,
                        Some(&plan_file(&selected)),
                        &[("erp_id", &erp_id), ("class_id", &selected)],
                    )
                    .await?;
                view.updated_at = detail.update_time as i64;
                view.add_plan(detail);
            }
            Ok(logged_view(view))
        })
        .await
    }

    /// A course page file (a lecture's material, the syllabus, a material bundle; a `path` from
    /// [`CoursePlan`]) as a [`FileLink`], signing in first if needed.
    pub async fn course_file_link(
        &self,
        flow: String,
        path: String,
    ) -> Result<FileLink, CoreError> {
        traced("course_file_link", &flow, async {
            let path = CourseFilePath::parse(&path)?;
            let fallback = path
                .as_str()
                .rsplit('/')
                .next()
                .unwrap_or("file")
                .to_string();
            let link =
                async { signed_in!(self, |client| client.course_page_file_link(&path)) }.await?;
            Ok(file_link(link, &fallback))
        })
        .await
    }

    /// `class_id`'s course plan (an Excel sheet) as [`Self::course_file_link`].
    pub async fn course_plan_link(
        &self,
        flow: String,
        class_id: String,
    ) -> Result<FileLink, CoreError> {
        traced("course_plan_link", &flow, async {
            self.current()?;
            let semester = self
                .read_kept::<vtop_client::types::SemesterData>(crate::SEMESTERS)
                .and_then(|list| self.pick(&list))
                .ok_or(CoreError::SemesterNeeded)?;
            let semester = SemesterId::parse(&semester)?;
            let link =
                async { signed_in!(self, |client| client.course_plan_link(&semester, &class_id)) }
                    .await?;
            Ok(file_link(link, "course-plan"))
        })
        .await
    }
}

impl Core {
    fn view(
        &self,
        course_id: &str,
        classes: CoursePageClasses,
        asked: Option<&str>,
        match_timetable: bool,
    ) -> CourseView {
        let mine = if match_timetable {
            let timetable = self.read_page::<TimetableData>(TIMETABLE);
            my_class(&classes.classes, timetable.as_ref()).map(|c| c.class_id.clone())
        } else {
            None
        };
        let course = self
            .read_page::<CoursePageCourses>(COURSES)
            .and_then(|data| data.courses.into_iter().find(|c| c.id == course_id))
            .map(CoursePart::from)
            .or_else(|| {
                classes.classes.first().map(|class| CoursePart {
                    id: course_id.to_string(),
                    code: class.course_code.clone(),
                    title: class.course_title.clone(),
                    label: class.course_type.clone(),
                    lab: is_lab(&class.course_type),
                })
            })
            .unwrap_or_else(|| CoursePart {
                id: course_id.to_string(),
                code: String::new(),
                title: String::new(),
                label: String::new(),
                lab: false,
            });
        let has = |id: &str| classes.classes.iter().any(|class| class.class_id == id);
        let selected = asked
            .filter(|id| has(id))
            .map(str::to_string)
            .or_else(|| mine.clone())
            .or_else(|| match classes.classes.as_slice() {
                [only] => Some(only.class_id.clone()),
                _ => None,
            });
        CourseView {
            updated_at: classes.update_time as i64,
            course,
            sections: classes
                .classes
                .iter()
                .map(|class| CourseSection {
                    class_id: class.class_id.clone(),
                    faculty: class.faculty.trim().to_string(),
                    school: class.faculty_school.trim().to_string(),
                    slot: class.slot.trim().to_string(),
                    mine: mine.as_deref() == Some(class.class_id.as_str()),
                })
                .collect(),
            selected,
            plan: None,
        }
    }
}

/// `link` with VTOP's name, else `fallback`; its type without parameters.
pub(crate) fn file_link(link: vtop_client::client::FileLink, fallback: &str) -> FileLink {
    let mime = link
        .content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let mime = Some(mime).filter(|mime| !mime.is_empty());
    info!(?mime, "file link ready");
    FileLink {
        url: link.url,
        cookie: link.cookie,
        name: if link.file_name.trim().is_empty() {
            fallback.to_string()
        } else {
            link.file_name
        },
        mime,
    }
}

fn logged(page: CoursePage) -> CoursePage {
    info!(
        groups = page.groups.len(),
        parts = page.groups.iter().map(|g| g.parts.len()).sum::<usize>(),
        "course page"
    );
    page
}

fn logged_view(view: CourseView) -> CourseView {
    info!(
        sections = view.sections.len(),
        mine = view.sections.iter().any(|s| s.mine),
        selected = view.selected.is_some(),
        lectures = view.plan.as_ref().map(|p| p.lectures.len()),
        materials =
            view.plan
                .as_ref()
                .map(|p| p.lectures.iter().map(|l| l.materials.len()).sum::<usize>()),
        "course"
    );
    view
}

/// Ids name cache files and go back into form posts: letters and digits only.
fn plain(id: &str) -> Result<&str, CoreError> {
    let id = id.trim();
    if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(CoreError::Other {
            reason: "Couldn't open this course.".to_string(),
        });
    }
    Ok(id)
}

fn classes_file(course_id: &str) -> String {
    format!("{CLASSES}/{course_id}.json")
}

/// Only for ids from VTOP's class list, which [`plain`] would pass; anything
/// else is flattened so it can't leave the cache.
fn plan_file(class_id: &str) -> String {
    let safe: String = class_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{PLANS}/{safe}.json")
}

#[cfg(test)]
mod tests;
