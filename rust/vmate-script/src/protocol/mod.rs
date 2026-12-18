//! Synchronous, one-run Luau protocol machines. The caller owns all I/O.
//! Install the constructors in `Vm::with_setup`, then give each machine its own VM.
//! Source may be a pack entry point such as `return import("vtop/login")`.
mod machine;
mod secret;

use std::collections::BTreeMap;
use std::fmt;

use mlua::{Error, Function, Lua, Result, Table, Value};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::host::from_script;
pub use machine::{AuthMachine, PublicMachine, VitianMachine, VtopPageMachine};
pub use secret::SecretHandle;
use secret::{sequence, string};

pub type Args = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VtopPageMeta {
    pub name: String,
    pub title: String,
    pub args: Vec<String>,
    pub any_semester: bool,
    pub version: u32,
}

impl VtopPageMeta {
    fn read(lua: &Lua, spec: &Table) -> Result<Self> {
        let args = match spec.raw_get("args")? {
            Value::Nil => Vec::new(),
            value => {
                sequence(value.clone())?;
                from_script(lua, value)?
            }
        };
        let version = from_script(lua, spec.raw_get("version")?)?;
        Ok(Self {
            name: string(spec.raw_get("name")?)?,
            title: string(spec.raw_get("title")?)?,
            args,
            any_semester: from_script::<Option<bool>>(lua, spec.raw_get("any_semester")?)?
                .unwrap_or(false),
            version,
        })
    }
}

#[derive(Clone, Serialize)]
pub struct HttpResponse {
    pub status: u16,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    pub body: String,
}

#[derive(PartialEq, Eq)]
pub enum ScriptHttpRequest {
    Get {
        path: String,
    },
    Post {
        path: String,
        form: Vec<(String, String)>,
        multipart: bool,
    },
}

impl fmt::Debug for ScriptHttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Get { .. } => "Get",
            Self::Post { .. } => "Post",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RawPayload {
    Single(String),
    Multi(Vec<String>),
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptChangeKind {
    Attendance,
    Marks,
    Timetable,
    Exams,
    Grades,
    Outing,
    Files,
    Calendar,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptChangeTone {
    Neutral,
    Positive,
    Warning,
    Danger,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ScriptChangeDelta {
    pub before: Option<String>,
    pub after: String,
    pub label: Option<String>,
    pub tone: ScriptChangeTone,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ScriptChangeDraft {
    pub kind: ScriptChangeKind,
    pub title: String,
    pub body: String,
    pub course_key: Option<String>,
    #[serde(default)]
    pub urgent: bool,
    pub delta: Option<ScriptChangeDelta>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PageStep {
    Request(ScriptHttpRequest),
    Done(RawPayload),
}

#[derive(PartialEq, Eq)]
pub enum ScriptAuthOutcome {
    SignedIn { csrf: String, regno: String },
    BadPassword { message: String },
    CaptchaRefused,
    Cancelled,
    Failed { message: String },
}

impl fmt::Debug for ScriptAuthOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SignedIn { .. } => "SignedIn",
            Self::BadPassword { .. } => "BadPassword",
            Self::CaptchaRefused => "CaptchaRefused",
            Self::Cancelled => "Cancelled",
            Self::Failed { .. } => "Failed",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuthStep {
    Request(ScriptHttpRequest),
    AskOtp { message: String, issued_at: u64 },
    Done(ScriptAuthOutcome),
}

#[derive(Debug, PartialEq, Eq)]
pub enum VitianStep {
    Call {
        endpoint: String,
        body: Option<Json>,
    },
    Done(Json),
}

#[derive(Debug, PartialEq, Eq)]
pub enum PublicStep {
    Get { url: String },
    Done(RawPayload),
}

fn validate(lua: &Lua, kind: &str, spec: &Table) -> Result<()> {
    match kind {
        "auth_flow" => {
            if !lua.globals().get::<Value>("auth_flow")?.is_function() {
                return Err(Error::runtime("auth capability required"));
            }
            string(spec.raw_get("name")?)?;
            return spec.raw_get::<Function>("run").map(drop);
        }
        "vitian_source" => {
            string(spec.raw_get("page")?)?;
        }
        _ => {
            VtopPageMeta::read(lua, spec)?;
            spec.raw_get::<Function>("parse")?;
            if kind == "public_source" {
                from_script::<u32>(lua, spec.raw_get("max_age_hours")?)?;
            } else {
                for key in ["diff", "is_empty"] {
                    spec.raw_get::<Option<Function>>(key)?;
                }
            }
        }
    }
    spec.raw_get::<Function>("fetch").map(drop)
}

pub fn install_protocol_globals(lua: &Lua, allow_auth: bool) -> Result<()> {
    for kind in ["vtop_page", "vitian_source", "public_source", "auth_flow"] {
        if kind != "auth_flow" || allow_auth {
            lua.globals().set(
                kind,
                lua.create_function(move |lua, spec: Table| {
                    validate(lua, kind, &spec)?;
                    Ok(spec)
                })?,
            )?;
        }
    }
    lua.globals()
        .set("page", lua.globals().get::<Function>("vtop_page")?)?;
    Ok(())
}
