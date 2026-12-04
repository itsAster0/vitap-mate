//! Marks, read and fetched; [`vmate_domain::pages::marks`] builds the courses.

use tracing::info;
use vmate_domain::pages::marks::{Marks, note_posted};
use vtop_core::types::MarksData;

use crate::{Core, PAGES, traced, traced_sync};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

pub(crate) const MARKS: &str = vtop_core::spec::MARKS.file;

/// When the app first saw each assessment posted (`<course key>/<title>` →
/// Unix seconds), next to the marks: `pages/<semester>/marks_seen.json`.
const SEEN: &str = "marks_seen.json";

#[uniffi::export]
impl Core {
    /// `semester_id`'s cached marks (empty: the selected semester's).
    pub fn cached_marks(&self, flow: String, semester_id: String) -> Option<Marks> {
        traced_sync("cached_marks", &flow, || {
            Ok(self
                .read_page_in::<MarksData>(&semester_id, MARKS)
                .map(|data| {
                    let seen = self.read_page_in(&semester_id, SEEN).unwrap_or_default();
                    logged(Marks::new(data, &seen))
                }))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s marks (empty: the selected semester's) and
    /// caches them, noting when each assessment first showed up.
    pub async fn fetch_marks(&self, flow: String, semester_id: String) -> Result<Marks, CoreError> {
        traced("fetch_marks", &flow, async {
            let data = self
                .fetch_in(PageId::Marks, &vtop_core::spec::MARKS, &semester_id)
                .await?;
            let path = format!("{PAGES}/{}/{SEEN}", data.semester_id);
            let mut seen = self.read_kept(&path).unwrap_or_default();
            if note_posted(&data, &mut seen) {
                self.write(&path, &seen);
            }
            Ok(logged(Marks::new(data, &seen)))
        })
        .await
    }
}

fn logged(marks: Marks) -> Marks {
    info!(
        courses = marks.courses.len(),
        assessments = marks
            .courses
            .iter()
            .map(|course| course.assessments.len())
            .sum::<usize>(),
        "marks"
    );
    marks
}
