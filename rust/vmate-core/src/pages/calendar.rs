//! The academic calendar, read and fetched; [`vtop_analytics::calendar`] builds the months.

use tracing::{Instrument, Span, info};
use vtop_analytics::calendar::{AcademicCalendar, SemesterCalendar};
use vtop_client::VtopError;
use vtop_client::dates::civil_date;
use vtop_client::spec;
use vtop_client::types::AcademicCalendarData;

use crate::{CALENDAR, Core, PAGES, traced, traced_sync, transport};
use vmate_domain::client_config::page_scope;
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;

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
    /// semester's; one request for the month list, then one per uncached or
    /// current/future month) and caches it.
    pub async fn fetch_calendar(
        &self,
        flow: String,
        semester_id: String,
    ) -> Result<AcademicCalendar, CoreError> {
        traced("fetch_calendar", &flow, async {
            let data = self.fetch_calendar_data(&semester_id).await?;
            Ok(calendar_view(&data, self.ist_now().0))
        })
        .await
    }

    async fn fetch_calendar_data(
        &self,
        semester_id: &str,
    ) -> Result<AcademicCalendarData, CoreError> {
        let use_incremental = !self.is_demo() && !self.is_demo_preview() && {
            #[cfg(test)]
            {
                self.shared.test_pages.is_none()
            }
            #[cfg(not(test))]
            {
                true
            }
        };
        if !use_incremental
            || self
                .scope_mode(&page_scope(spec::ACADEMIC_CALENDAR.name))
                .is_some()
        {
            return self
                .fetch_in(PageId::Calendar, &spec::ACADEMIC_CALENDAR, semester_id)
                .await;
        }
        let Some(cached) = self.read_page_in::<AcademicCalendarData>(semester_id, CALENDAR) else {
            return self
                .fetch_in(PageId::Calendar, &spec::ACADEMIC_CALENDAR, semester_id)
                .await;
        };
        if cached.entries.is_empty() {
            return self
                .fetch_in(PageId::Calendar, &spec::ACADEMIC_CALENDAR, semester_id)
                .await;
        }
        self.current()?;
        let semester = self.semester_of(semester_id)?;
        let path = format!("{PAGES}/{semester}/{CALENDAR}");
        let key = if semester_id.is_empty() {
            self.run_key(PageId::Calendar, "")
        } else {
            self.run_key(PageId::Calendar, semester.as_str())
        };
        let (year, month, _) = civil_date(i64::from(self.ist_now().0));
        let current_ym = (
            u32::try_from(year).unwrap_or(0),
            u32::try_from(month).unwrap_or(1),
        );
        let cached_entries = cached.entries;
        let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return self
                .fetch_calendar_incremental_now(semester, path, cached_entries, current_ym)
                .await;
        };
        let flow = transport::flow();
        let span = Span::current();
        Box::pin(self.schedule.flight.request(key, &flow, || {
            let core = core.clone();
            let semester = semester.clone();
            let path = path.clone();
            let cached_entries = cached_entries.clone();
            transport::with_flow(
                flow.clone(),
                async move {
                    core.fetch_calendar_incremental_now(semester, path, cached_entries, current_ym)
                        .await
                }
                .instrument(span.clone()),
            )
        }))
        .await
    }

    async fn fetch_calendar_incremental_now(
        &self,
        semester: String,
        path: String,
        cached_entries: Vec<vtop_client::types::CalendarEntry>,
        current_ym: (u32, u32),
    ) -> Result<AcademicCalendarData, CoreError> {
        self.require_scope(&page_scope(spec::ACADEMIC_CALENDAR.name))?;
        let clock = self.schedule.runtime.clock().clone();
        let start = clock.now_ms();
        let prompts = self.shared.otp.mark();
        self.ensure_proxy(&transport::flow()).await;
        let previous = serde_json::to_string(&cached_entries).map_err(crate::script::error)?;
        let month = format!("{:04}-{:02}", current_ym.0, current_ym.1);
        let query = spec::Query {
            semester: Some(&semester),
            args: &[("previous", &previous), ("current_month", &month)],
        };
        let data = signed_in!(self, |client| self.fetch_live(
            client,
            &spec::ACADEMIC_CALENDAR,
            &query
        ))?;
        if !self.shared.otp.opened_since(prompts) {
            let flow = transport::flow();
            self.schedule.flight.fetched(&flow, clock.now_ms() - start);
        }
        self.make_folder_of(&path);
        self.write(&path, &data);
        Ok(data)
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
