//! Account, session, OTP, semester and web-view exports on [`Core`].

use vmate_domain::account::{SavedAccount, SemesterState, SignIn};
use vmate_domain::dev::{VtopRecentPage, WebSession};
use vmate_domain::policy::problem::CoreError;
use vtop_analytics::records::Semesters;

use crate::{Core, catch_async_result, catch_async_unit};

#[boltffi::export]
impl Core {
    // --- Semesters ---

    pub fn cached_semesters(&self, flow: String) -> Option<Semesters> {
        self.0.cached_semesters(flow)
    }

    pub async fn fetch_semesters(&self, flow: String) -> Result<Semesters, CoreError> {
        catch_async_result(self.0.fetch_semesters(flow)).await
    }

    pub fn select_semester(&self, flow: String, id: String) -> Result<(), CoreError> {
        self.0.select_semester(flow, id)
    }

    pub fn semester_read_cache(&self, flow: String) -> SemesterState {
        self.0.semester_read_cache(flow)
    }

    pub async fn semester_refresh(&self, flow: String, trigger: String) {
        catch_async_unit(self.0.semester_refresh(flow, trigger)).await;
    }

    pub fn semester_pick(&self, flow: String, id: String) -> Result<bool, CoreError> {
        self.0.semester_pick(flow, id)
    }

    // --- Session, OTP & Account ---

    pub fn signed_in_user(&self, flow: String) -> Option<String> {
        self.0.signed_in_user(flow)
    }

    pub fn saved_account(&self, flow: String) -> Option<SavedAccount> {
        self.0.saved_account(flow)
    }

    pub fn saved_password(&self, flow: String) -> Option<String> {
        self.0.saved_password(flow)
    }

    pub async fn sign_in(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<SignIn, CoreError> {
        catch_async_result(self.0.sign_in(flow, username, password)).await
    }

    pub async fn submit_otp(&self, flow: String, code: String) -> Result<(), CoreError> {
        catch_async_result(self.0.submit_otp(flow, code)).await
    }

    pub async fn resend_otp(&self, flow: String) -> Result<Option<u64>, CoreError> {
        catch_async_result(self.0.resend_otp(flow)).await
    }

    pub async fn cancel_otp(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.cancel_otp(flow)).await
    }

    pub async fn await_otp(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.await_otp(flow)).await
    }

    pub async fn ensure_fresh_session(
        &self,
        flow: String,
        max_age_secs: u64,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.ensure_fresh_session(flow, max_age_secs)).await
    }

    pub async fn sign_out(&self, flow: String, everywhere: bool) {
        catch_async_unit(self.0.sign_out(flow, everywhere)).await;
    }

    pub fn password_rejected_on_server(&self, flow: String) {
        self.0.password_rejected_on_server(flow);
    }

    pub fn follow_account(&self, flow: String) {
        self.0.clone().follow_account(flow);
    }

    pub fn onboarding_done(&self, flow: String) {
        self.0.onboarding_done(flow);
    }

    // --- Web Session & VTOP Recent ---

    pub fn vtop_recent(&self, flow: String, legacy: Option<String>) -> Vec<VtopRecentPage> {
        self.0.vtop_recent(flow, legacy)
    }

    pub fn vtop_visited(&self, flow: String, page: VtopRecentPage) -> Vec<VtopRecentPage> {
        self.0.vtop_visited(flow, page)
    }

    pub async fn web_session(&self, flow: String, force: bool) -> Result<WebSession, CoreError> {
        catch_async_result(self.0.web_session(flow, force)).await
    }
}
