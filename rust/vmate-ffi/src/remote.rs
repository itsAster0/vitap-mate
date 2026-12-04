//! Remote routes, server account, connected apps/keys, handover, forwarding, consent, regno
//! sharing, live watch and account proof exports on [`Core`].

use std::sync::Arc;

use vmate_domain::activity::PageFetched;
use vmate_domain::forwarding::Forwarding;
use vmate_domain::gmail::GmailGrant;
use vmate_domain::policy::consent::{
    ConsentAnswer, CookieKind, RegnoAnswer, RegnoAsk, RegnoSharing,
};
use vmate_domain::policy::handover_board::{HandoverEffect, HandoverEvent};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::route_plan::{Route, RouteStatus};
use vmate_domain::server::{
    ConnectedApps, LiveTopic, MailPhone, NewKey, PairApp, ProofConnectivity, ServerAccount,
    ServerDevice, ServerSignIn, SessionRequest, VaultOptions,
};

use crate::host::{self, LiveListener};
use crate::{
    Core, LiveWatch, catch_async_default, catch_async_or, catch_async_result, catch_async_unit,
};

#[boltffi::export]
impl Core {
    // --- Identity, Live Watch & Proof ---

    pub async fn set_push_token(&self, flow: String, token: String) -> Result<(), CoreError> {
        catch_async_result(self.0.set_push_token(flow, token)).await
    }

    pub async fn has_server_identity(&self, flow: String) -> bool {
        catch_async_default(self.0.has_server_identity(flow)).await
    }

    pub async fn wait_server_identity(&self, flow: String) {
        catch_async_unit(self.0.wait_server_identity(flow)).await;
    }

    pub async fn live_watch(
        &self,
        flow: String,
        topic: LiveTopic,
        listener: Arc<dyn LiveListener>,
    ) -> Result<LiveWatch, CoreError> {
        catch_async_result(async move {
            let watch = self
                .0
                .clone()
                .live_watch(flow, topic, host::live_listener(listener))
                .await?;
            Ok(LiveWatch(watch))
        })
        .await
    }

    pub fn live_changes(&self, flow: String, topic: LiveTopic) -> u32 {
        self.0.live_changes(flow, topic)
    }

    pub async fn prove_in_background(
        &self,
        flow: String,
        network: ProofConnectivity,
    ) -> Result<bool, CoreError> {
        catch_async_result(self.0.clone().prove_in_background(flow, network)).await
    }

    // --- Consent & Routes ---

    pub fn consent_answer(&self, flow: String, id: u64, answer: ConsentAnswer) {
        self.0.consent_answer(flow, id, answer);
    }

    pub fn cookie_consent_remembered(&self, flow: String) -> Vec<CookieKind> {
        self.0.cookie_consent_remembered(flow)
    }

    pub fn remember_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        self.0.remember_cookie_consent(flow, kind)
    }

    pub fn forget_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        self.0.forget_cookie_consent(flow, kind)
    }

    pub fn reset_cookie_consent(&self, flow: String) -> Result<(), CoreError> {
        self.0.reset_cookie_consent(flow)
    }

    pub fn route_status(&self, flow: String) -> RouteStatus {
        self.0.route_status(flow)
    }

    pub fn set_route(&self, flow: String, route: Route) -> Result<(), CoreError> {
        self.0.set_route(flow, route)
    }

    pub async fn fetch_pages(
        &self,
        flow: String,
        names: Vec<String>,
    ) -> Result<Vec<PageFetched>, CoreError> {
        catch_async_result(self.0.fetch_pages(flow, names)).await
    }

    // --- Forwarding ---

    pub fn forwarding_status(&self, flow: String) -> Forwarding {
        self.0.forwarding_status(flow)
    }

    pub async fn set_up_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        catch_async_result(self.0.set_up_forwarding(flow)).await
    }

    pub async fn check_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        catch_async_result(self.0.check_forwarding(flow)).await
    }

    pub fn mark_forwarding_done(&self, flow: String) -> Forwarding {
        self.0.mark_forwarding_done(flow)
    }

    pub fn opened_forwarding_confirm(&self, flow: String) -> Forwarding {
        self.0.opened_forwarding_confirm(flow)
    }

    pub fn ignore_forwarding_confirm(&self, flow: String) -> Forwarding {
        self.0.ignore_forwarding_confirm(flow)
    }

    pub fn note_typed_otp(&self, flow: String, at: i64) -> Forwarding {
        self.0.note_typed_otp(flow, at)
    }

    pub fn dismiss_forwarding_hint(&self, flow: String) -> Forwarding {
        self.0.dismiss_forwarding_hint(flow)
    }

    pub async fn fetch_forwarded_otp(
        &self,
        flow: String,
        since: i64,
    ) -> Result<Option<String>, CoreError> {
        catch_async_result(self.0.fetch_forwarded_otp(flow, since)).await
    }

    pub async fn turn_off_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.turn_off_forwarding(flow)).await
    }

    pub async fn keep_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.keep_forwarding(flow)).await
    }

    pub async fn leave_old_forwarding(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.leave_old_forwarding(flow)).await
    }

    // --- Handover & Connected Apps / Keys ---

    pub fn handover(&self, flow: String, event: HandoverEvent) -> Vec<HandoverEffect> {
        self.0.handover(flow, event)
    }

    pub async fn answer_handover(
        &self,
        flow: String,
        request_id: String,
        attempt: u64,
        limit_secs: u32,
    ) -> Result<(), CoreError> {
        catch_async_result(
            self.0
                .answer_handover(flow, request_id, attempt, limit_secs),
        )
        .await
    }

    pub async fn connected_apps(&self, flow: String) -> Result<ConnectedApps, CoreError> {
        catch_async_result(self.0.connected_apps(flow)).await
    }

    pub async fn link_phone(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.link_phone(flow)).await
    }

    pub async fn create_key(
        &self,
        flow: String,
        outings: bool,
        pair_code: Option<String>,
        name: Option<String>,
    ) -> Result<NewKey, CoreError> {
        catch_async_result(self.0.create_key(flow, outings, pair_code, name)).await
    }

    pub async fn rename_key(
        &self,
        flow: String,
        id: String,
        name: String,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.rename_key(flow, id, name)).await
    }

    pub async fn pair_app(&self, flow: String, code: String) -> Result<Option<PairApp>, CoreError> {
        catch_async_result(self.0.pair_app(flow, code)).await
    }

    pub async fn revoke_key(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.revoke_key(flow, id)).await
    }

    pub async fn move_keys(&self, flow: String, from: Option<String>) -> Result<u32, CoreError> {
        catch_async_result(self.0.move_keys(flow, from)).await
    }

    pub async fn set_key_outings(
        &self,
        flow: String,
        id: String,
        outings: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_key_outings(flow, id, outings)).await
    }

    pub async fn set_key_session(
        &self,
        flow: String,
        id: String,
        session: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_key_session(flow, id, session)).await
    }

    pub async fn pending_session_requests(
        &self,
        flow: String,
    ) -> Result<Vec<SessionRequest>, CoreError> {
        catch_async_result(self.0.pending_session_requests(flow)).await
    }

    // --- Regno Sharing & Server Account ---

    pub async fn regno_sharing(&self, flow: String) -> RegnoSharing {
        catch_async_or(self.0.regno_sharing(flow), |_| RegnoSharing::Declined).await
    }

    pub async fn ask_regno_sharing(
        &self,
        flow: String,
        ask: RegnoAsk,
    ) -> Result<RegnoSharing, CoreError> {
        catch_async_result(self.0.ask_regno_sharing(flow, ask)).await
    }

    pub async fn set_regno_sharing(
        &self,
        flow: String,
        answer: RegnoAnswer,
    ) -> Result<RegnoSharing, CoreError> {
        catch_async_result(self.0.set_regno_sharing(flow, answer)).await
    }

    pub async fn server_account(&self, flow: String) -> Result<ServerAccount, CoreError> {
        catch_async_result(self.0.server_account(flow)).await
    }

    pub async fn server_sign_ins(&self, flow: String) -> Result<Vec<ServerSignIn>, CoreError> {
        catch_async_result(self.0.server_sign_ins(flow)).await
    }

    pub async fn server_device(&self, flow: String) -> Result<ServerDevice, CoreError> {
        catch_async_result(self.0.server_device(flow)).await
    }

    pub async fn forwarding_phones(&self, flow: String) -> Result<Vec<MailPhone>, CoreError> {
        catch_async_result(self.0.forwarding_phones(flow)).await
    }

    pub async fn remove_phone(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.remove_phone(flow, id)).await
    }

    pub async fn send_server_semester(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.send_server_semester(flow)).await
    }

    pub async fn set_server_storage(&self, flow: String, enabled: bool) -> Result<(), CoreError> {
        catch_async_result(self.0.set_server_storage(flow, enabled)).await
    }

    pub async fn set_vault_options(
        &self,
        flow: String,
        options: VaultOptions,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.set_vault_options(flow, options)).await
    }

    pub async fn save_server_password(
        &self,
        flow: String,
        gmail: Option<GmailGrant>,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.save_server_password(flow, gmail)).await
    }

    pub async fn resend_server_password(
        &self,
        flow: String,
        gmail: Option<GmailGrant>,
    ) -> Result<bool, CoreError> {
        catch_async_result(self.0.resend_server_password(flow, gmail)).await
    }

    pub async fn forget_server_password(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.forget_server_password(flow)).await
    }

    pub async fn sign_out_of_server(
        &self,
        flow: String,
        everywhere: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.sign_out_of_server(flow, everywhere)).await
    }

    pub async fn delete_server_account(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.delete_server_account(flow)).await
    }

    pub async fn clear_server_sign_ins(&self, flow: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.clear_server_sign_ins(flow)).await
    }

    pub async fn clear_server_session(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.clear_server_session(flow)).await
    }

    pub async fn remove_forwarding_phone(&self, flow: String, id: String) -> Result<(), CoreError> {
        catch_async_result(self.0.remove_forwarding_phone(flow, id)).await
    }

    pub async fn delete_forwarding_everywhere(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.delete_forwarding_everywhere(flow)).await
    }

    pub async fn delete_server_device(&self, flow: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.delete_server_device(flow)).await
    }
}
