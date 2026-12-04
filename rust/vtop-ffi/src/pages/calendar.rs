//! The academic calendar, read and fetched; [`vmate_domain::pages::calendar`] builds the months.

use tracing::info;
use vmate_domain::pages::calendar::{AcademicCalendar, SemesterCalendar};
use vtop_core::spec;
use vtop_core::types::AcademicCalendarData;

use crate::{CALENDAR, Core, traced, traced_sync};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

#[uniffi::export]
impl Core {
    /// `semester_id`'s cached academic calendar (empty: the selected
    /// semester's) as months, as of today in India.
    pub fn cached_calendar(&self, flow: String, semester_id: String) -> Option<AcademicCalendar> {
        traced_sync("cached_calendar", &flow, || {
            Ok(self
                .read_page_in::<AcademicCalendarData>(&semester_id, CALENDAR)
                .map(|data| calendar_view(&data, self.ist_now().0)))
        })
        .ok()
        .flatten()
    }

    /// Fetches `semester_id`'s academic calendar (empty: the selected
    /// semester's; one request for the month list, then one per month) and
    /// caches it.
    pub async fn fetch_calendar(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<AcademicCalendar, CoreError> {
        traced("fetch_calendar", &flow, async {
            let data = self
                .fetch_in(PageId::Calendar, &spec::ACADEMIC_CALENDAR, &semester_id)
                .await?;
            Ok(calendar_view(&data, self.ist_now().0))
        })
        .await
    }
}

/// The month view of `data` as of `today`, with what it holds logged.
fn calendar_view(data: &AcademicCalendarData, today: i32) -> AcademicCalendar {
    let view = SemesterCalendar::of(data).view(data, today);
    info!(
        entries = data.entries.len(),
        months = view.months.len(),
        days_left = view.days_left,
        "calendar"
    );
    view
}
