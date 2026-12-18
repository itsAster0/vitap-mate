//! Typed entry points for script screens, themes and pack recovery.
use std::sync::Arc;

use crate::catch_async_result;
use vmate_domain::pack_state::{PackChannel, PackSlotKind, PackStatusView, ScriptPackDetails};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::ui_ir::{
    Kv, ScreenMeta, ThemeEnv, ThemeMeta, ThemeParamVal, ThemeRecipe, UiEvent,
};

use crate::{Core, UiListener, host};

#[boltffi::export]
impl Core {
    pub async fn download_script_file(
        &self,
        flow: String,
        url: String,
        filename: String,
    ) -> Result<String, CoreError> {
        catch_async_result(self.0.download_script_file(flow, url, filename)).await
    }

    pub async fn script_pack_details(&self, flow: String) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.script_pack_details(flow)).await
    }

    pub async fn set_script_pack_channel(
        &self,
        flow: String,
        channel: PackChannel,
    ) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.set_script_pack_channel(flow, channel)).await
    }

    pub async fn sync_script_pack_now(&self, flow: String) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.sync_script_pack_now(flow)).await
    }

    pub async fn clear_script_quarantine(
        &self,
        flow: String,
    ) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.clear_script_quarantine(flow)).await
    }

    pub async fn exit_script_safe_mode(
        &self,
        flow: String,
    ) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.exit_script_safe_mode(flow)).await
    }

    pub async fn switch_script_pack_slot(
        &self,
        flow: String,
        slot: PackSlotKind,
    ) -> Result<ScriptPackDetails, CoreError> {
        catch_async_result(self.0.switch_script_pack_slot(flow, slot)).await
    }

    pub fn list_script_screens(&self) -> Vec<ScreenMeta> {
        self.0.list_script_screens()
    }

    pub fn mount_screen(
        &self,
        flow: String,
        screen_id: String,
        params: Vec<Kv>,
        listener: Arc<dyn UiListener>,
    ) -> Result<u64, CoreError> {
        self.0
            .mount_screen(flow, screen_id, params, host::ui_listener(listener))
    }

    pub fn send_ui_event(&self, flow: String, mount_id: u64, event: UiEvent) {
        self.0.send_ui_event(flow, mount_id, event);
    }

    pub fn resync_screen(&self, mount_id: u64) {
        self.0.resync_screen(mount_id);
    }

    pub fn set_screen_visible(&self, mount_id: u64, visible: bool) {
        self.0.set_screen_visible(mount_id, visible);
    }

    pub fn unmount_screen(&self, mount_id: u64) {
        self.0.unmount_screen(mount_id);
    }

    pub fn list_script_themes(&self) -> Vec<ThemeMeta> {
        self.0.list_script_themes()
    }

    pub fn build_script_theme(
        &self,
        theme_id: String,
        params: Vec<ThemeParamVal>,
        theme_env: ThemeEnv,
    ) -> Result<ThemeRecipe, CoreError> {
        self.0.build_script_theme(theme_id, params, theme_env)
    }

    pub fn script_pack_status(&self) -> PackStatusView {
        self.0.script_pack_status()
    }

    pub fn set_script_safe_mode(&self, enabled: bool) -> Result<PackStatusView, CoreError> {
        self.0.set_script_safe_mode(enabled)
    }
}
