//! Feedback: the student's threads with the developer (`feedback:*`). Every call goes as the
//! student this install proved to be ([`Core::account_call`]). Answers are parsed once here into
//! [`vmate_domain::feedback`]. What the student writes is never logged.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::info;

use crate::remote::backend::Kind;
use crate::remote::server::unexpected;
use crate::{Core, traced};
use vmate_domain::feedback::{
    FeedbackCategory, FeedbackCreated, FeedbackDiagnostics, FeedbackInbox, FeedbackMessage,
    FeedbackSender, FeedbackStatus, FeedbackThread,
};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::server_code::ServerCode;

/// `feedback:list`'s answer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackInboxWire {
    registration_number: String,
    unread_count: u32,
    threads: Vec<FeedbackThreadWire>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackThreadWire {
    id: String,
    short_id: String,
    category: String,
    title: String,
    status: String,
    diagnostics: Option<FeedbackDiagnosticsWire>,
    #[serde(default)]
    logs_attached: bool,
    last_message_preview: String,
    last_sender: String,
    unread: bool,
    message_count: u32,
    created_at: i64,
    updated_at: i64,
    messages: Vec<FeedbackMessageWire>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackMessageWire {
    id: String,
    sender: String,
    body: String,
    created_at: i64,
}

/// Sent with `feedback:create` and read back in `feedback:list`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackDiagnosticsWire {
    app_version: String,
    build_code: i64,
    route: String,
    platform: String,
    os_version: String,
}

/// `feedback:create`'s answer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackCreatedWire {
    id: String,
    short_id: String,
}

impl From<FeedbackInboxWire> for FeedbackInbox {
    fn from(wire: FeedbackInboxWire) -> Self {
        Self {
            registration_number: wire.registration_number,
            unread_count: wire.unread_count,
            threads: wire.threads.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<FeedbackThreadWire> for FeedbackThread {
    fn from(wire: FeedbackThreadWire) -> Self {
        Self {
            id: wire.id,
            short_id: wire.short_id,
            category: FeedbackCategory::from_wire(&wire.category),
            title: wire.title,
            status: FeedbackStatus::from_wire(&wire.status),
            diagnostics: wire.diagnostics.map(Into::into),
            logs_attached: wire.logs_attached,
            last_message_preview: wire.last_message_preview,
            last_sender: FeedbackSender::from_wire(&wire.last_sender),
            unread: wire.unread,
            message_count: wire.message_count,
            created_at: wire.created_at,
            updated_at: wire.updated_at,
            messages: wire.messages.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<FeedbackMessageWire> for FeedbackMessage {
    fn from(wire: FeedbackMessageWire) -> Self {
        Self {
            id: wire.id,
            sender: FeedbackSender::from_wire(&wire.sender),
            body: wire.body,
            created_at: wire.created_at,
        }
    }
}

impl From<FeedbackDiagnosticsWire> for FeedbackDiagnostics {
    fn from(wire: FeedbackDiagnosticsWire) -> Self {
        Self {
            app_version: wire.app_version,
            build_code: wire.build_code,
            route: wire.route,
            platform: wire.platform,
            os_version: wire.os_version,
        }
    }
}

impl From<FeedbackDiagnostics> for FeedbackDiagnosticsWire {
    fn from(diagnostics: FeedbackDiagnostics) -> Self {
        Self {
            app_version: diagnostics.app_version,
            build_code: diagnostics.build_code,
            route: diagnostics.route,
            platform: diagnostics.platform,
            os_version: diagnostics.os_version,
        }
    }
}

impl From<FeedbackCreatedWire> for FeedbackCreated {
    fn from(wire: FeedbackCreatedWire) -> Self {
        Self {
            id: wire.id,
            short_id: wire.short_id,
        }
    }
}

fn inbox(answer: Value) -> Result<FeedbackInbox, CoreError> {
    let wire: FeedbackInboxWire = serde_json::from_value(answer).map_err(unexpected)?;
    Ok(wire.into())
}

/// `text` trimmed, or `missing` told to the student when nothing is left.
fn written<'a>(text: &'a str, missing: &str) -> Result<&'a str, CoreError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(CoreError::Other {
            reason: missing.into(),
        });
    }
    Ok(text)
}

/// Max UTF-8 bytes of recent `app.jsonl` logs attached on opt-in (below the server's 200 KB cap).
const FEEDBACK_LOG_MAX_BYTES: usize = 180_000;

/// Feedback calls; each takes the caller's flow id first.
impl Core {
    /// The student's threads with their messages. Asks to share the registration number, then
    /// proves, when there is no identity.
    pub async fn feedback_list(&self, flow: String) -> Result<FeedbackInbox, CoreError> {
        traced("feedback_list", &flow, async {
            let (path, action) = ("feedback:list", "Load your feedback");
            let answer = self
                .account_call(&flow, Kind::Query, path, action, true, json!({}))
                .await??;
            let inbox = inbox(answer)?;
            info!(
                threads = inbox.threads.len(),
                unread = inbox.unread_count,
                "feedback"
            );
            Ok(inbox)
        })
        .await
    }

    /// How many threads have an unread reply, for a badge: never asks or proves. 0 for the demo
    /// account, without an identity, and from a server that has no feedback yet.
    pub async fn feedback_unread_peek(&self, flow: String) -> Result<u32, CoreError> {
        traced("feedback_unread_peek", &flow, async {
            if self.is_demo() || !self.has_server_identity(flow.clone()).await {
                return Ok(0);
            }
            let answer = self
                .device_call(&flow, Kind::Query, "feedback:list", json!({}))
                .await;
            match answer {
                // The identity went between the check and the call.
                Err(error)
                    if error.is(&ServerCode::Unauthenticated)
                        || error.is(&ServerCode::DeviceRemoved)
                        || error.is(&ServerCode::NotFound) =>
                {
                    Ok(0)
                }
                answer => Ok(inbox(answer?)?.unread_count),
            }
        })
        .await
    }

    /// Starts a thread; `diagnostics` are sent by default, while `include_logs` attaches the
    /// recent redacted `app.jsonl` tail for the server to relay to Discord and sweep.
    pub async fn feedback_create(
        &self,
        flow: String,
        category: FeedbackCategory,
        title: String,
        body: String,
        diagnostics: Option<FeedbackDiagnostics>,
        include_logs: bool,
    ) -> Result<FeedbackCreated, CoreError> {
        traced("feedback_create", &flow, async {
            let title = written(&title, "Add a title first.")?;
            let body = written(&body, "Write a message first.")?;
            let mut args = json!({
                "category": category.wire_name(),
                "title": title,
                "body": body,
            });
            if let Some(diagnostics) = diagnostics {
                let wire = FeedbackDiagnosticsWire::from(diagnostics);
                crate::json_set(&mut args, "diagnostics", json!(wire));
            }
            let attached_logs = if include_logs {
                if let Some(logs) =
                    crate::obs::read_recent_logs(&self.cache, FEEDBACK_LOG_MAX_BYTES)
                {
                    crate::json_set(&mut args, "logs", json!(logs));
                    true
                } else {
                    false
                }
            } else {
                false
            };
            let (path, action) = ("feedback:create", "Send feedback");
            let answer = self
                .account_call(&flow, Kind::Mutation, path, action, true, args)
                .await??;
            let made: FeedbackCreatedWire = serde_json::from_value(answer).map_err(unexpected)?;
            info!(
                short_id = made.short_id.as_str(),
                category = category.wire_name(),
                logs = attached_logs,
                "feedback sent"
            );
            Ok(made.into())
        })
        .await
    }

    pub async fn feedback_reply(
        &self,
        flow: String,
        thread_id: String,
        body: String,
    ) -> Result<(), CoreError> {
        traced("feedback_reply", &flow, async {
            let body = written(&body, "Write a message first.")?;
            let args = json!({ "threadId": thread_id, "body": body });
            let (path, action) = ("feedback:reply", "Reply to feedback");
            self.account_call(&flow, Kind::Mutation, path, action, true, args)
                .await??;
            info!("feedback reply sent");
            Ok(())
        })
        .await
    }

    /// Marks a thread's replies read. Follows from opening it, so it never asks or proves.
    pub async fn feedback_mark_read(
        &self,
        flow: String,
        thread_id: String,
    ) -> Result<(), CoreError> {
        traced("feedback_mark_read", &flow, async {
            let args = json!({ "threadId": thread_id });
            let (path, action) = ("feedback:markRead", "Mark feedback read");
            self.account_call(&flow, Kind::Mutation, path, action, false, args)
                .await??;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests;
