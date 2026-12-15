//! The demo account, for UI tests, demos and store reviews without a VTOP account. Signing in
//! with [`USERNAME`] and [`PASSWORD`] asks VTOP nothing: it reads the sample pages from the
//! server (`guides:demo`), and every read page comes from them
//! ([`Core::demo_page`]). Calls that need a real session (outing writes, downloads, the web view,
//! forwarding) answer [`unavailable`], and nothing goes to the server.
//!
//! The pages are recorded from a real account in a debuggable build: create `demo_record.json`
//! in the app's data folder and every page fetched is added to it ([`Core::record_demo`]); then
//! `bun dev/demo.ts` in `backend/` swaps out the personal details.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tracing::{info, warn};

use crate::device::EdgeError;
use crate::remote::backend::Kind;
use crate::{Account, Core, Slot, dev, obs, traced};
use vmate_domain::account::SignIn;
use vmate_domain::policy::problem::CoreError;

/// Not a VTOP registration number, so no student lands here by mistake.
pub(crate) const USERNAME: &str = "DEMO2026";
pub(crate) const PASSWORD: &str = "vitapmate-demo";

/// The downloaded pages, in the data folder (used by persistent demo sign-in from LoginScreen).
pub(crate) const FILE: &str = "demo.json";
/// Pure-RAM state for temporary demo preview (zero disk writes).
pub(crate) struct DemoPreview {
    bundle: Arc<RawBundle>,
    files: HashMap<String, Vec<u8>>,
}
/// Present (debuggable builds only): every fetched page is added to it.
const RECORD: &str = "demo_record.json";
/// The JSON shape this app reads; the edge bumps it only for a change old apps can't read.
const SCHEMA: u32 = 1;

#[derive(Default, Serialize, Deserialize)]
struct Bundle {
    schema: u32,
    /// Each page's data, as the server route answers it, by [`key`].
    pages: BTreeMap<String, Value>,
}

/// Compact read-only form of [`Bundle`] keeping each page as a raw JSON slice instead of a
/// materialized [`serde_json::Value`] tree, cached in [`crate::store::decoded::Decoded`].
/// Both `schema` and `pages` are required so malformed payloads are rejected identically to [`Bundle`].
#[derive(Deserialize)]
struct RawBundle {
    schema: u32,
    pages: BTreeMap<String, Box<RawValue>>,
}

/// `name`, `name@semester`, then `?key=value&…` for the arguments, in the caller's order.
fn key(name: &str, semester: Option<&str>, args: &[(&str, &str)]) -> String {
    let mut key = name.to_string();
    if let Some(semester) = semester {
        key.push('@');
        key.push_str(semester);
    }
    for (i, (arg, value)) in args.iter().enumerate() {
        key.push(if i == 0 { '?' } else { '&' });
        key.push_str(arg);
        key.push('=');
        key.push_str(value);
    }
    key
}

pub(crate) fn is(account: &Account) -> bool {
    account.username == USERNAME
}

pub(crate) fn unavailable() -> CoreError {
    CoreError::Other {
        reason: "This feature isn't available in the demo account.".into(),
    }
}

/// Err for the demo account: it has no VTOP session to call with.
pub(crate) fn refuse(account: &Account) -> Result<(), CoreError> {
    if is(account) {
        Err(unavailable())
    } else {
        Ok(())
    }
}

impl Core {
    /// Signed in as the demo account (Kotlin hears it as [`vmate_domain::account::Standing::Demo`]).
    pub(crate) fn is_demo(&self) -> bool {
        self.student().is_some_and(|username| username == USERNAME)
    }

    /// True while temporarily previewing the demo account from `InviteGate` (100% in RAM;
    /// real credentials and files on disk are untouched).
    pub(crate) fn is_demo_preview(&self) -> bool {
        self.shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Reads `file` from the in-memory preview store. Returns `None` when not in demo preview,
    /// `Some(None)` when in preview and the file hasn't been written yet, `Some(Some(bytes))`
    /// when present in RAM.
    pub(crate) fn demo_preview_read(&self, file: &str) -> Option<Option<Vec<u8>>> {
        let guard = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard
            .as_ref()
            .map(|preview| preview.files.get(file).cloned())
    }

    /// Lists RAM files whose relative path starts with `prefix` when demo preview is active.
    pub(crate) fn demo_preview_list_prefix(&self, prefix: &str) -> Option<Vec<String>> {
        let guard = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().map(|preview| {
            preview
                .files
                .keys()
                .filter(|k| k.starts_with(prefix))
                .cloned()
                .collect()
        })
    }

    /// Writes `file` into RAM when demo preview is active; returns `true` if handled in RAM.
    pub(crate) fn demo_preview_write(&self, file: &str, bytes: &[u8]) -> bool {
        let mut guard = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(preview) = guard.as_mut() else {
            return false;
        };
        preview.files.insert(file.to_owned(), bytes.to_vec());
        true
    }

    /// Removes `file` from RAM when demo preview is active; returns `true` if handled in RAM.
    pub(crate) fn demo_preview_remove(&self, file: &str) -> bool {
        let mut guard = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(preview) = guard.as_mut() else {
            return false;
        };
        preview.files.remove(file);
        true
    }

    /// Enters the demo account temporarily in RAM without writing anything to disk. Reopening
    /// the app (or signing out of the preview) restores the student's saved account cleanly.
    pub async fn enter_demo_preview(&self, flow: String) -> Result<(), CoreError> {
        traced("enter_demo_preview", &flow, async {
            let bytes = self.download_demo_bundle(&flow).await?;
            self.open_demo_preview(&flow, bytes).await
        })
        .await
    }

    pub(crate) async fn open_demo_preview(
        &self,
        _flow: &str,
        bytes: Vec<u8>,
    ) -> Result<(), CoreError> {
        let raw_bundle: RawBundle = serde_json::from_slice(&bytes).map_err(|error| {
            warn!(%error, "unreadable demo bundle");
            CoreError::Other {
                reason: "Couldn't load the demo account data. Try again in a moment.".into(),
            }
        })?;
        if raw_bundle.schema > SCHEMA {
            return Err(CoreError::Other {
                reason: "Update Vitap Mate to use the demo account.".into(),
            });
        }
        let account = Account {
            username: USERNAME.into(),
            password: vmate_domain::foundations::secret::SecretString::from(PASSWORD.to_owned()),
            registration_number: Some(USERNAME.into()),
        };
        let session = crate::Session::new(account, &self.shared)?;

        // Pre-populate semesters & the initial pick in RAM BEFORE `install(session)` triggers
        // `account_changed()` -> `follow_account`, so `on_account` always sees a picked semester
        // and lands directly in `AppPhase::Ready` instead of racing onto `ChooseSemester`.
        let mut files = HashMap::new();
        if let Some(semesters_raw) = raw_bundle.pages.get(vtop_client::spec::SEMESTERS.name)
            && let Ok(list) =
                serde_json::from_str::<vtop_client::types::SemesterData>(semesters_raw.get())
            && let Some(first) = list.semesters.first()
            && let (Ok(semesters_bytes), Ok(selected_bytes)) =
                (serde_json::to_vec(&list), serde_json::to_vec(&first.id))
        {
            files.insert(crate::SEMESTERS.to_owned(), semesters_bytes);
            files.insert(crate::SELECTED.to_owned(), selected_bytes);
        }

        let pages = raw_bundle.pages.len();
        *self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(DemoPreview {
            bundle: Arc::new(raw_bundle),
            files,
        });
        // Reset cached ChangeStore so the real student's unseen count never leaks into demo preview.
        *self
            .shared
            .locks
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.push_unseen();
        obs::set_regno(Some(USERNAME.into()));
        // Never call `save` or activate shared cookies: disk credentials & real VTOP cookies stay untouched.
        // `install` notifies `account_changed()`, which wakes `follow_account` with semesters already in RAM.
        self.install(session);
        info!(pages, "demo preview started (in-memory)");
        Ok(())
    }

    /// Exits temporary demo preview if active, dropping all RAM-only demo state and restoring
    /// the real student's saved account from disk. Returns `true` if a preview was active.
    pub(crate) fn exit_demo_preview(&self) -> bool {
        let was_preview = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some();
        if !was_preview {
            return false;
        }
        self.stop_live_watches();
        self.schedule.cancel_all();
        *self
            .shared
            .locks
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.push_unseen();
        let restored = self.restore_saved().unwrap_or(crate::Signed::Out);
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = restored;
        self.shared.account_epoch.fetch_add(1, Ordering::Release);
        obs::set_regno(self.saved_regno());
        self.account_changed();
        info!("demo preview ended; restored saved account");
        true
    }

    async fn download_demo_bundle(&self, flow: &str) -> Result<Vec<u8>, CoreError> {
        let bundle = self
            .public_call(flow, Kind::Query, "guides:demo", json!({}))
            .await
            .map_err(|error| {
                match &error {
                    EdgeError::Offline => warn!(code = error.code(), "demo not downloaded"),
                    EdgeError::Status { message, .. } => {
                        warn!(
                            code = error.code(),
                            message = message.as_str(),
                            "demo not downloaded"
                        );
                    }
                }
                match error {
                    EdgeError::Offline => CoreError::Offline,
                    EdgeError::Status { .. } => CoreError::VtopUnavailable {
                        reason:
                            "The demo account isn't available right now. Try again in a moment."
                                .into(),
                    },
                }
            })?;
        Ok(bundle.to_string().into_bytes())
    }

    /// Signs in as the demo account: the sample pages from `server`, then the account saved
    /// like any other (another student's cached pages go).
    pub(crate) async fn sign_in_demo(
        &self,
        flow: &str,
        account: Account,
    ) -> Result<SignIn, CoreError> {
        let bytes = self.download_demo_bundle(flow).await?;
        self.open_demo(account, bytes).await
    }

    /// Signs in as the demo account on `bytes`, the downloaded sample pages.
    async fn open_demo(&self, account: Account, bytes: Vec<u8>) -> Result<SignIn, CoreError> {
        let bundle: RawBundle = serde_json::from_slice(&bytes).map_err(|error| {
            warn!(%error, "unreadable demo bundle");
            CoreError::Other {
                reason: "Couldn't load the demo account data. Try again in a moment.".into(),
            }
        })?;
        if bundle.schema > SCHEMA {
            return Err(CoreError::Other {
                reason: "Update Vitap Mate to use the demo account.".into(),
            });
        }
        let slot = self.install(crate::Session::new(account, &self.shared)?);
        self.save(&slot, &*slot.read().await);
        // After the save, which drops the last account's files (this one among them).
        if let Err(error) = self.write_bytes(FILE, &bytes) {
            tracing::warn!(file = FILE, %error, "not saved");
        }
        obs::set_regno(Some(USERNAME.into()));
        info!(pages = bundle.pages.len(), "demo signed in");
        Ok(SignIn::Done)
    }

    /// For the demo account, the page from the sample pages (the first of that name and
    /// semester when these arguments weren't recorded, as for another day's biometrics);
    /// None for any other account.
    pub(crate) async fn demo_page<T: DeserializeOwned>(
        &self,
        name: &str,
        semester: Option<&str>,
        args: &[(&str, &str)],
    ) -> Option<Result<T, CoreError>> {
        let slot: Arc<Slot> = self.current().ok()?;
        if !is(&slot.read().await.account) {
            return None;
        }
        let preview_bundle = self
            .shared
            .demo_preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|preview| preview.bundle.clone());
        let bundle = preview_bundle.or_else(|| {
            self.shared
                .decoded
                .read_arc(&*self.shared.fs, &self.at(FILE), |bytes| {
                    serde_json::from_slice::<RawBundle>(bytes).ok()
                })
        });
        let wanted = key(name, semester, args);
        let base = key(name, semester, &[]);
        let found = bundle.as_ref().and_then(|bundle| {
            bundle.pages.get(&wanted).or_else(|| {
                let prefix = format!("{base}?");
                bundle
                    .pages
                    .iter()
                    .find(|(key, _)| **key == base || key.starts_with(&prefix))
                    .map(|(_, page)| page)
            })
        });
        info!(page = wanted.as_str(), found = found.is_some(), "demo page");
        Some(
            found
                .ok_or_else(unavailable)
                .and_then(|raw| serde_json::from_str(raw.get()).map_err(|_| unavailable())),
        )
    }

    /// Adds `data` to the recording when one was started (see the module's docs).
    pub(crate) fn record_demo(
        &self,
        name: &str,
        semester: Option<&str>,
        args: &[(&str, &str)],
        data: &impl Serialize,
    ) {
        if !dev::debuggable(&self.shared) || !self.shared.fs.exists(&self.at(RECORD)) {
            return;
        }
        let _lock = self
            .shared
            .locks
            .demo
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut bundle = self.read::<Bundle>(RECORD).unwrap_or_default();
        bundle.schema = SCHEMA;
        match serde_json::to_value(data) {
            Ok(value) => {
                bundle.pages.insert(key(name, semester, args), value);
                self.write_plain(RECORD, &bundle);
            }
            Err(error) => warn!(%error, "demo page not recorded"),
        }
    }
}

#[cfg(test)]
mod tests;
