//! Ready-to-draw course page, section, lecture plan, and download link records. Zero I/O.

use std::fmt;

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
