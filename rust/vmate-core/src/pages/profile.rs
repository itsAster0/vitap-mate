//! The student's profile and mentor, read and fetched; [`vtop_analytics::profile`]
//! builds the record.

use tracing::{info, warn};
use vtop_analytics::profile::Profile;
use vtop_client::spec;
use vtop_client::types::StudentProfile;

use crate::{Core, PAGES, traced, traced_sync};
use vmate_domain::policy::problem::CoreError;

/// Not per semester: straight under `pages/`.
const PROFILE: &str = spec::PROFILE.file;

const MENTOR: &str = spec::MENTOR.file;

impl Core {
    /// The signed-in account's cached profile and mentor.
    pub fn cached_profile(&self, flow: String) -> Option<Profile> {
        traced_sync("cached_profile", &flow, || {
            Ok(self
                .read_kept::<StudentProfile>(&format!("{PAGES}/{PROFILE}"))
                .map(|data| {
                    logged(Profile::new(
                        data,
                        self.read_kept(&format!("{PAGES}/{MENTOR}")),
                    ))
                }))
        })
        .ok()
        .flatten()
    }

    /// Fetches the profile, then the mentor (kept from the cache when that
    /// fails), and caches both.
    pub async fn fetch_profile(&self, flow: String) -> Result<Profile, CoreError> {
        traced("fetch_profile", &flow, async {
            let data = self
                .saved(
                    &spec::PROFILE,
                    None,
                    &[],
                    Some(format!("{PAGES}/{PROFILE}")),
                )
                .await?;
            let mentor = match self
                .saved(&spec::MENTOR, None, &[], Some(format!("{PAGES}/{MENTOR}")))
                .await
            {
                Ok(mentor) => Some(mentor),
                Err(error) => {
                    warn!(error = error.kind(), "mentor not fetched, cached copy kept");
                    self.read_kept(&format!("{PAGES}/{MENTOR}"))
                }
            };
            self.push_forwarding();
            Ok(logged(Profile::new(data, mentor)))
        })
        .await
    }
}

/// Counts only: never a name, number or address.
fn logged(profile: Profile) -> Profile {
    info!(
        sections = profile.details.len(),
        contacts = profile.contacts.len(),
        parents = profile.parents.len(),
        hostel = profile.hostel.is_some(),
        photo = !profile.photo.is_empty(),
        mentor = profile.mentor.as_ref().is_some_and(|m| m.name.is_some()),
        messages = profile.mentor.as_ref().map_or(0, |m| m.messages.len()),
        "profile"
    );
    profile
}
