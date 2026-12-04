//! The exam schedule, read and fetched; [`vmate_domain::pages::exams`] builds the groups.

use tracing::info;
use vmate_domain::pages::exams::Exams;
use vtop_client::types::ExamScheduleData;

use crate::{Core, traced, traced_sync};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

pub(crate) const EXAMS: &str = vtop_client::spec::EXAM_SCHEDULE.file;

impl Core {
    /// `semester_id`'s cached exam schedule (empty: the selected semester's).
    pub fn cached_exams(&self, flow: String, semester_id: String) -> Option<Exams> {
        traced_sync("cached_exams", &flow, || {
            Ok(self
                .read_page_in::<ExamScheduleData>(&semester_id, EXAMS)
                .map(|data| logged(Exams::new(data, self.ist_now()))))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s exam schedule (empty: the selected
    /// semester's) and caches it; the timetable's days read their papers
    /// from the selected one's copy.
    pub async fn fetch_exams(&self, flow: String, semester_id: String) -> Result<Exams, CoreError> {
        traced("fetch_exams", &flow, async {
            let data = self
                .fetch_in(
                    PageId::Exams,
                    &vtop_client::spec::EXAM_SCHEDULE,
                    &semester_id,
                )
                .await?;
            Ok(logged(Exams::new(data, self.ist_now())))
        })
        .await
    }
}

fn logged(exams: Exams) -> Exams {
    info!(
        groups = exams.groups.len(),
        papers = exams
            .groups
            .iter()
            .map(|group| group.papers.len())
            .sum::<usize>(),
        opens = exams.opens,
        "exams"
    );
    exams
}
