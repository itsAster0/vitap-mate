//! What leaves the phone with a student, beyond the session, pages and forwarding that
//! [`Core::sign_out`] and a sign-in as someone else already drop: what was set up for them and
//! their photo.

#[cfg(test)]
mod tests;

use std::{fs, io};

use tracing::warn;

use crate::{Core, traced_sync};
use vmate_domain::policy::settings_rows::SettingChange;

#[uniffi::export]
impl Core {
    /// Whether `username` signing in replaces the student whose things are kept.
    pub fn is_another_student(&self, username: String) -> bool {
        self.settings()
            .student
            .is_some_and(|last| !last.eq_ignore_ascii_case(&username))
    }

    /// Forgets what was kept for the student who signed out or was replaced: their photo and
    /// what was set up for them (OTP source, sync, Wrapped, outing contact).
    pub fn forget_student(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("forget_student", &flow, || {
            if let Some(photo) = self.settings().avatar_path {
                match fs::remove_file(photo) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        warn!(%error, "photo not removed");
                    }
                    _ => {}
                }
            }
            self.settings.set(SettingChange::ForgetStudent);
            Ok(())
        });
    }
}
