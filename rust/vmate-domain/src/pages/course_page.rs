//! Ready-to-draw course page, section, lecture plan, and download link records. Zero I/O.

use std::collections::HashSet;
use std::fmt;

use vtop_proto::types::{
    CoursePageClass, CoursePageCourse, CoursePageCourses, CoursePageDetail, TimetableData,
};

use crate::pages::records;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CoursePage {
    pub semester_id: String,
    /// Unix seconds.
    pub updated_at: i64,
    /// By code, in VTOP's order.
    pub groups: Vec<CourseGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CourseGroup {
    pub code: String,
    pub title: String,
    /// Theory, lab, project..., in VTOP's order.
    pub parts: Vec<CoursePart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CoursePart {
    pub id: String,
    pub code: String,
    pub title: String,
    /// "Theory", "Lab", "Project", "Soft skills", else VTOP's type.
    pub label: String,
    pub lab: bool,
}

/// One course part: its sections and the shown one's lecture plan.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CourseView {
    /// Unix seconds; the older of the sections and the plan.
    pub updated_at: i64,
    pub course: CoursePart,
    pub sections: Vec<CourseSection>,
    /// The class id shown: the one asked for, else the student's, else the only one.
    pub selected: Option<String>,
    /// The selected section's plan.
    pub plan: Option<CoursePlan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CourseSection {
    pub class_id: String,
    pub faculty: String,
    pub school: String,
    pub slot: String,
    /// The student's own, by the timetable.
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CoursePlan {
    pub class_id: String,
    pub syllabus_path: String,
    pub general_materials_path: String,
    pub all_materials_path: String,
    pub has_course_plan: bool,
    /// In VTOP's order (by date).
    pub lectures: Vec<Lecture>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Lecture {
    pub serial: String,
    /// Days since 1970-01-01.
    pub day: Option<i32>,
    /// "TUE".
    pub weekday: String,
    pub topic: String,
    pub materials: Vec<Material>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Material {
    /// "Material II" for VTOP's "Reference Material II".
    pub label: String,
    pub path: String,
}

/// A course page file or outing pass for DownloadManager. `url` (contains CSRF token) and `cookie`
/// are secrets and are redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FileLink {
    pub url: String,
    pub cookie: String,
    pub name: String,
    pub mime: Option<String>,
}

impl fmt::Debug for FileLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileLink")
            .field("name", &self.name)
            .field("mime", &self.mime)
            .finish_non_exhaustive()
    }
}

impl CourseView {
    pub fn add_plan(&mut self, detail: CoursePageDetail) {
        self.updated_at = self.updated_at.min(detail.update_time as i64);
        self.plan = Some(CoursePlan {
            class_id: detail.class.class_id,
            syllabus_path: detail.syllabus_path,
            general_materials_path: detail.general_materials_path,
            all_materials_path: detail.all_materials_path,
            has_course_plan: detail.has_course_plan,
            lectures: detail
                .lectures
                .into_iter()
                .map(|lecture| Lecture {
                    day: records::epoch_day(&lecture.date),
                    serial: lecture.serial,
                    weekday: lecture.day,
                    topic: lecture.topic.trim().to_string(),
                    materials: lecture
                        .materials
                        .into_iter()
                        .map(|material| Material {
                            label: material_label(&material.label),
                            path: material.path,
                        })
                        .collect(),
                })
                .collect(),
        });
    }
}

impl From<CoursePageCourses> for CoursePage {
    fn from(data: CoursePageCourses) -> Self {
        let mut groups: Vec<CourseGroup> = Vec::new();
        for course in data.courses {
            let part = CoursePart::from(course);
            match groups.iter_mut().find(|group| group.code == part.code) {
                Some(group) => group.parts.push(part),
                None => groups.push(CourseGroup {
                    code: part.code.clone(),
                    title: part.title.clone(),
                    parts: vec![part],
                }),
            }
        }
        Self {
            semester_id: data.semester_id,
            updated_at: data.update_time as i64,
            groups,
        }
    }
}

impl From<CoursePageCourse> for CoursePart {
    fn from(course: CoursePageCourse) -> Self {
        Self {
            label: type_label(&course.course_type),
            lab: is_lab(&course.course_type),
            id: course.id,
            code: course.code.trim().to_string(),
            title: course.title.trim().to_string(),
        }
    }
}

/// `ETH` → "Theory", `ELA` → "Lab"...
fn type_label(kind: &str) -> String {
    match kind.trim().to_ascii_uppercase().as_str() {
        "TH" | "ETH" => "Theory".to_string(),
        "LO" | "ELA" => "Lab".to_string(),
        "EPJ" | "PJT" => "Project".to_string(),
        "SS" => "Soft skills".to_string(),
        _ => kind.trim().to_string(),
    }
}

pub fn is_lab(kind: &str) -> bool {
    matches!(kind.trim().to_ascii_uppercase().as_str(), "LO" | "ELA")
        || kind.to_lowercase().contains("lab")
}

/// "Reference Material II" → "Material II".
fn material_label(label: &str) -> String {
    let label = label.trim();
    match label.get(..10) {
        Some(head) if head.eq_ignore_ascii_case("reference ") => {
            label.get(10..).unwrap_or_default().trim().to_string()
        }
        _ => label.to_string(),
    }
}

fn norm(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// "A1/TA1", "A2+TA2" → {a1, ta1}.
fn slot_tokens(value: &str) -> HashSet<String> {
    value
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

/// The class the student attends, judged from the timetable: same course
/// code and faculty, and when the faculty teaches several sections, the one
/// sharing a slot. None when the timetable does not settle it.
pub fn my_class<'a>(
    classes: &'a [CoursePageClass],
    timetable: Option<&TimetableData>,
) -> Option<&'a CoursePageClass> {
    let (timetable, first) = (timetable?, classes.first()?);
    let mine: Vec<_> = timetable
        .slots
        .iter()
        .filter(|slot| slot.course_code.trim() == first.course_code.trim())
        .collect();
    if mine.is_empty() {
        return None;
    }
    let faculty: HashSet<String> = mine
        .iter()
        .map(|slot| norm(slot.faculty.split(" - ").next().unwrap_or_default()))
        .collect();
    let slots: HashSet<String> = mine
        .iter()
        .flat_map(|slot| slot_tokens(&slot.slot))
        .collect();
    let by_faculty: Vec<_> = classes
        .iter()
        .filter(|class| faculty.contains(&norm(&class.faculty)))
        .collect();
    if let [only] = by_faculty.as_slice() {
        return Some(only);
    }
    let pool = if by_faculty.is_empty() {
        classes.iter().collect()
    } else {
        by_faculty
    };
    let by_slot: Vec<_> = pool
        .into_iter()
        .filter(|class| !slot_tokens(&class.slot).is_disjoint(&slots))
        .collect();
    match by_slot.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
