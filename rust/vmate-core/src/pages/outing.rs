//! Outings: applying, cancelling and the pass, over the records and checks in
//! [`vtop_analytics::outing`].
//!
//! Writes go to VTOP once (vtop-client never retries a post) and change
//! nothing here: the screen fetches the list again afterwards and shows what
//! VTOP has. Logs carry counts and outcomes only, never places, purposes,
//! phone numbers or ids.

use tracing::info;
use vtop_analytics::outing::form::{general_check, weekend_check};
use vtop_analytics::outing::time::{outing_date, outing_time};
use vtop_analytics::outing::*;
use vtop_client::VtopError;
use vtop_client::client::{
    GeneralOutingApplication, OutingKind as VtopOutingKind, WeekendOutingApplication,
};
use vtop_client::inputs::{ContactNumber, OutingPassId};
use vtop_client::outing::tidy;
use vtop_client::spec;
use vtop_client::types::{GeneralOutingData, OutingCancelResult, WeekendOutingData};

use vtop_analytics::course_page::FileLink;

use crate::pages::course_page::file_link;
use crate::{Core, PAGES, traced, traced_sync};
use vmate_domain::client_config::SCOPE_VTOP_WRITES;
use vmate_domain::policy::problem::CoreError;

/// Outings are not per semester; under `pages/` so signing out drops them.
pub(crate) const GENERAL: &str = spec::GENERAL_OUTING.file;
pub(crate) const WEEKEND: &str = spec::WEEKEND_OUTING.file;
pub(crate) const VACATION: &str = spec::VACATION_OUTING.file;

impl Core {
    pub fn cached_general_outing(&self, flow: String) -> Option<GeneralOuting> {
        traced_sync("cached_general_outing", &flow, || {
            Ok(self
                .read_kept::<GeneralOutingData>(&format!("{PAGES}/{GENERAL}"))
                .map(|data| self.general_view(OutingKind::General, data)))
        })
        .ok()
        .flatten()
    }

    /// Fetches the general outing page (form and requests) and caches it.
    pub async fn fetch_general_outing(&self, flow: String) -> Result<GeneralOuting, CoreError> {
        traced("fetch_general_outing", &flow, async {
            let path = format!("{PAGES}/{GENERAL}");
            let data = self
                .saved(&spec::GENERAL_OUTING, None, &[], Some(path))
                .await?;
            Ok(self.general_view(OutingKind::General, data))
        })
        .await
    }

    pub fn cached_vacation_outing(&self, flow: String) -> Option<GeneralOuting> {
        traced_sync("cached_vacation_outing", &flow, || {
            Ok(self
                .read_kept::<GeneralOutingData>(&format!("{PAGES}/{VACATION}"))
                .map(|data| self.general_view(OutingKind::Vacation, data)))
        })
        .ok()
        .flatten()
    }

    /// Fetches the vacation request page (form and requests) and caches it.
    pub async fn fetch_vacation_outing(&self, flow: String) -> Result<GeneralOuting, CoreError> {
        traced("fetch_vacation_outing", &flow, async {
            let path = format!("{PAGES}/{VACATION}");
            let data = self
                .saved(&spec::VACATION_OUTING, None, &[], Some(path))
                .await?;
            Ok(self.general_view(OutingKind::Vacation, data))
        })
        .await
    }

    fn general_view(&self, kind: OutingKind, data: GeneralOutingData) -> GeneralOuting {
        logged_general(kind, GeneralOuting::new(kind, data, self.ist_now()))
    }

    pub fn cached_weekend_outing(&self, flow: String) -> Option<WeekendOuting> {
        traced_sync("cached_weekend_outing", &flow, || {
            Ok(self
                .read_kept::<WeekendOutingData>(&format!("{PAGES}/{WEEKEND}"))
                .map(|data| logged_weekend(WeekendOuting::new(data, self.ist_now()))))
        })
        .ok()
        .flatten()
    }

    /// Fetches the weekend outing page (form and requests) and caches it.
    pub async fn fetch_weekend_outing(&self, flow: String) -> Result<WeekendOuting, CoreError> {
        traced("fetch_weekend_outing", &flow, async {
            let path = format!("{PAGES}/{WEEKEND}");
            let data = self
                .saved(&spec::WEEKEND_OUTING, None, &[], Some(path))
                .await?;
            Ok(logged_weekend(WeekendOuting::new(data, self.ist_now())))
        })
        .await
    }

    /// Sends a general outing application once. Checked first against the
    /// saved form as the app's sheet checks it, then by vtop-client against a
    /// fresh copy of VTOP's form; nothing is sent when either says no.
    pub async fn apply_general_outing(
        &self,
        flow: String,
        form: GeneralOutingForm,
    ) -> Result<OutingResult, CoreError> {
        traced(
            "apply_general_outing",
            &flow,
            self.apply_leave(OutingKind::General, form),
        )
        .await
    }

    /// [`Self::apply_general_outing`] for a vacation.
    pub async fn apply_vacation_outing(
        &self,
        flow: String,
        form: GeneralOutingForm,
    ) -> Result<OutingResult, CoreError> {
        traced(
            "apply_vacation_outing",
            &flow,
            self.apply_leave(OutingKind::Vacation, form),
        )
        .await
    }

    /// A general outing or vacation (`kind`), checked and sent.
    async fn apply_leave(
        &self,
        kind: OutingKind,
        form: GeneralOutingForm,
    ) -> Result<OutingResult, CoreError> {
        self.require_scope(SCOPE_VTOP_WRITES)?;
        let file = if kind == OutingKind::Vacation {
            VACATION
        } else {
            GENERAL
        };
        if let Some(saved) = self.read_kept::<GeneralOutingData>(&format!("{PAGES}/{file}")) {
            let rules = GeneralOutingRules::new(kind, &saved);
            general_check(
                &rules,
                &form.place,
                &form.purpose,
                form.leaving,
                form.returning,
                self.ist_now(),
            )
            .first()
            .map_or(Ok(()), refused)?;
        }
        let application = GeneralOutingApplication {
            place: tidy(&form.place),
            purpose: tidy(&form.purpose),
            out_date: outing_date(form.leaving.day)?,
            out_time: outing_time(form.leaving.minute)?,
            in_date: outing_date(form.returning.day)?,
            in_time: outing_time(form.returning.minute)?,
        };
        let result = signed_in!(self, |client| async {
            if kind == OutingKind::Vacation {
                client.apply_vacation_outing(&application).await
            } else {
                client.apply_general_outing(&application).await
            }
        })?;
        info!(?kind, applied = result.applied, "outing application sent");
        Ok(OutingResult::from(result))
    }

    /// [`Self::apply_general_outing`] for a weekend outing.
    pub async fn apply_weekend_outing(
        &self,
        flow: String,
        form: WeekendOutingForm,
    ) -> Result<OutingResult, CoreError> {
        traced("apply_weekend_outing", &flow, async {
            self.require_scope(SCOPE_VTOP_WRITES)?;
            if let Some(saved) = self.read_kept::<WeekendOutingData>(&format!("{PAGES}/{WEEKEND}"))
            {
                let rules = WeekendOutingRules::from(&saved);
                weekend_check(
                    &rules,
                    &form.purpose,
                    Some(form.day),
                    &form.contact,
                    self.ist_now().0,
                )
                .first()
                .map_or(Ok(()), refused)?;
            }
            let application = WeekendOutingApplication {
                place: form.place.clone(),
                purpose: tidy(&form.purpose),
                date: outing_date(form.day)?,
                time_slot: form.slot.clone(),
                contact_number: ContactNumber::parse(&form.contact)?,
            };
            let result = signed_in!(self, |client| client.apply_weekend_outing(&application))?;
            info!(applied = result.applied, "weekend outing application sent");
            Ok(OutingResult::from(result))
        })
        .await
    }

    /// Cancels a request VTOP still lets the student delete (`cancel_id`
    /// from its list). vtop-client checks a fresh copy of the list first, so an
    /// approved request is never touched.
    pub async fn cancel_outing(
        &self,
        flow: String,
        kind: OutingKind,
        cancel_id: String,
    ) -> Result<OutingResult, CoreError> {
        traced("cancel_outing", &flow, async {
            self.require_scope(SCOPE_VTOP_WRITES)?;
            let id = OutingPassId::parse(&cancel_id)?;
            let result: OutingCancelResult = signed_in!(self, |client| async {
                match kind {
                    OutingKind::General => client.cancel_general_outing(&id).await,
                    OutingKind::Vacation => client.cancel_vacation_outing(&id).await,
                    OutingKind::Weekend => client.cancel_weekend_outing(&id).await,
                }
            })?;
            info!(?kind, cancelled = result.cancelled, "outing cancel sent");
            Ok(OutingResult {
                done: result.cancelled,
                message: result.message,
            })
        })
        .await
    }

    /// An accepted request's PDF pass as a [`FileLink`] for Android's
    /// DownloadManager, named "Outing pass <id>.pdf"; signs in first if
    /// needed.
    pub async fn outing_pass_link(
        &self,
        flow: String,
        kind: OutingKind,
        pass_id: String,
    ) -> Result<FileLink, CoreError> {
        traced("outing_pass_link", &flow, async {
            let id = OutingPassId::parse(&pass_id)?;
            let vtop_kind = match kind {
                OutingKind::General => VtopOutingKind::General,
                OutingKind::Vacation => VtopOutingKind::Vacation,
                OutingKind::Weekend => VtopOutingKind::Weekend,
            };
            let link = async { signed_in!(self, |client| client.outing_pass_link(vtop_kind, &id)) }
                .await?;
            info!(?kind, "outing pass link ready");
            Ok(FileLink {
                name: format!("Outing pass {}.pdf", id.as_str()),
                ..file_link(link, "outing-pass")
            })
        })
        .await
    }
}

fn refused(message: String) -> Result<(), CoreError> {
    info!("outing refused before sending");
    Err(CoreError::Other { reason: message })
}

fn logged_general(kind: OutingKind, outing: GeneralOuting) -> GeneralOuting {
    info!(
        ?kind,
        open = outing.open,
        requests = outing.requests.len(),
        pending = count(&outing.requests, OutingStanding::Pending),
        approved = count(&outing.requests, OutingStanding::Approved),
        cancellable = outing
            .requests
            .iter()
            .filter(|r| r.cancel_id.is_some())
            .count(),
        "general outing"
    );
    outing
}

fn logged_weekend(outing: WeekendOuting) -> WeekendOuting {
    info!(
        open = outing.open,
        dates = outing.dates.len(),
        slots = outing.slots.len(),
        places = outing.places.len(),
        requests = outing.requests.len(),
        pending = count(&outing.requests, OutingStanding::Pending),
        approved = count(&outing.requests, OutingStanding::Approved),
        "weekend outing"
    );
    outing
}

fn count(requests: &[OutingRequest], standing: OutingStanding) -> usize {
    requests.iter().filter(|r| r.standing == standing).count()
}

#[cfg(test)]
mod tests;
