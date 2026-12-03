//! Local Convex WebSocket JSON wire codec, with zero `convex_sync_types` and zero `anyhow`.
//!
//! Drop-in equivalents for the sync protocol types and JSON frame conversions used by
//! `base_client` and `client.rs`: LE u64 base64 [`Timestamp`]s, validated [`UdfPath`]s,
//! [`SessionId`]s, [`ClientMessage`]s, and [`ServerMessage`]s.

#![allow(
    dead_code,
    reason = "local Convex wire codec staged ahead of Phase 2 switchover from convex_sync_types"
)]

use std::fmt;
use std::ops::Deref;
use std::path::{Component, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value as JsonValue, json};
use vtop_shared::base64::{Engine as _, engine::general_purpose::STANDARD};

const MAX_IDENTIFIER_LEN: usize = 64;

/// Error returned when parsing or encoding a Convex wire value or frame fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(String);

impl WireError {
    fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

impl From<serde_json::Error> for WireError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<String> for WireError {
    fn from(error: String) -> Self {
        Self(error)
    }
}

/// Database transaction timestamp (nanoseconds since epoch, bounded to `0..=i64::MAX`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Timestamp(u64);

impl Timestamp {
    pub const MIN: Self = Self(0);
    pub const MAX: Self = Self(i64::MAX as u64);

    /// Encodes as 8 little-endian bytes in standard base64, matching Convex's JS wire format.
    pub fn encode_wire(self) -> String {
        STANDARD.encode(self.0.to_le_bytes())
    }

    /// Decodes an 8-byte little-endian base64 timestamp string.
    pub fn decode_wire(s: &str) -> Result<Self, WireError> {
        let bytes = STANDARD
            .decode(s)
            .map_err(|error| WireError::new(format!("invalid base64 timestamp: {error}")))?;
        let arr: [u8; 8] = bytes
            .try_into()
            .map_err(|_| WireError::new("u64 timestamp must be 8 bytes"))?;
        Self::try_from(u64::from_le_bytes(arr))
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<Timestamp> for u64 {
    fn from(ts: Timestamp) -> Self {
        ts.0
    }
}

impl From<Timestamp> for i64 {
    fn from(ts: Timestamp) -> Self {
        // Bounded to i64::MAX on construction.
        ts.0 as i64
    }
}

impl TryFrom<u64> for Timestamp {
    type Error = WireError;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        if value > Self::MAX.0 {
            return Err(WireError::new(format!("ts {value} too large")));
        }
        Ok(Self(value))
    }
}

impl TryFrom<i64> for Timestamp {
    type Error = WireError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        let value = u64::try_from(value)
            .map_err(|_| WireError::new(format!("ts {value} must be non-negative")))?;
        Ok(Self(value))
    }
}

impl FromStr for Timestamp {
    type Err = WireError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let raw: u64 = s
            .parse()
            .map_err(|error| WireError::new(format!("invalid timestamp {s}: {error}")))?;
        Self::try_from(raw)
    }
}

impl From<Timestamp> for JsonValue {
    fn from(ts: Timestamp) -> Self {
        json!(i64::from(ts))
    }
}

/// Validates a Convex identifier (`[a-zA-Z_][a-zA-Z0-9_]*`, `<= 64` bytes, not all `_`).
fn check_valid_identifier(s: &str) -> Result<(), WireError> {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        Some(c) => {
            return Err(WireError::new(format!(
                "Invalid first character '{c}' in {s}: Identifiers must start with an alphabetic \
                 character or underscore"
            )));
        }
        None => return Err(WireError::new("Identifier cannot be empty")),
    }
    for c in chars {
        if !c.is_ascii_alphanumeric() && c != '_' {
            return Err(WireError::new(format!(
                "Identifier {s} has invalid character '{c}': Identifiers can only contain \
                 alphanumeric characters or underscores"
            )));
        }
    }
    if s.len() > MAX_IDENTIFIER_LEN {
        return Err(WireError::new(format!(
            "Identifier is too long ({} > maximum {MAX_IDENTIFIER_LEN})",
            s.len()
        )));
    }
    if s.chars().all(|c| c == '_') {
        return Err(WireError::new(format!(
            "Identifier {s} cannot have exclusively underscores"
        )));
    }
    Ok(())
}

/// Validates one component of a canonicalized Convex module path.
fn check_valid_path_component(s: &str) -> Result<(), WireError> {
    if s.len() > MAX_IDENTIFIER_LEN {
        return Err(WireError::new(format!(
            "Path component is too long ({} > maximum {MAX_IDENTIFIER_LEN})",
            s.len()
        )));
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Err(WireError::new(format!(
            "Path component {s} can only contain alphanumeric characters, underscores, or periods."
        )));
    }
    if !s.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(WireError::new(format!(
            "Path component {s} must have at least one alphanumeric character."
        )));
    }
    Ok(())
}

fn canonicalize_path_buf(mut path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension("js");
    }
    path
}

fn validate_module_path(p: &str) -> Result<PathBuf, WireError> {
    let path = PathBuf::from(p);
    if path.file_name().is_none() {
        return Err(WireError::new(format!(
            "Module path {p} doesn't have a filename."
        )));
    }
    if let Some(ext) = path.extension()
        && ext != "js"
    {
        return Err(WireError::new(format!(
            "Module path ({p}) has an extension that isn't 'js'."
        )));
    }
    let mut has_component = false;
    for component in path.components() {
        match component {
            Component::Normal(c) => {
                if c.to_str().is_none() {
                    return Err(WireError::new(format!(
                        "Path {p} contains an invalid Unicode character."
                    )));
                }
                has_component = true;
            }
            Component::RootDir => {
                return Err(WireError::new(format!(
                    "Module paths must be relative ({p} is absolute)."
                )));
            }
            other => {
                return Err(WireError::new(format!(
                    "Invalid path component {other:?} in {p}."
                )));
            }
        }
    }
    if !has_component {
        return Err(WireError::new("Module paths must be nonempty."));
    }
    let canonicalized = canonicalize_path_buf(path.clone());
    for component in canonicalized.components() {
        let Component::Normal(c) = component else {
            return Err(WireError::new(format!("Invalid path component in {p}")));
        };
        let c = c.to_str().ok_or_else(|| {
            WireError::new(format!("Path {p} contains an invalid Unicode character."))
        })?;
        check_valid_path_component(c)?;
    }
    Ok(path)
}

/// User-specified Convex function path (`module` or `module:function`).
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct UdfPath {
    module: PathBuf,
    function: Option<String>,
}

impl UdfPath {
    pub fn canonicalize(self) -> CanonicalizedUdfPath {
        CanonicalizedUdfPath {
            module: canonicalize_path_buf(self.module),
            function: self.function.unwrap_or_else(|| "default".to_owned()),
        }
    }
}

impl FromStr for UdfPath {
    type Err = WireError;

    fn from_str(p: &str) -> Result<Self, Self::Err> {
        let (module, function) = match p.rsplit_once(':') {
            Some((module, function)) => {
                check_valid_identifier(function)?;
                (validate_module_path(module)?, Some(function.to_owned()))
            }
            None => (validate_module_path(p)?, None),
        };
        Ok(Self { module, function })
    }
}

impl From<UdfPath> for String {
    fn from(p: UdfPath) -> Self {
        p.to_string()
    }
}

impl fmt::Display for UdfPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let module = self.module.to_string_lossy();
        match &self.function {
            Some(function) => write!(f, "{module}:{function}"),
            None => f.write_str(&module),
        }
    }
}

impl From<CanonicalizedUdfPath> for UdfPath {
    fn from(p: CanonicalizedUdfPath) -> Self {
        Self {
            module: p.module,
            function: Some(p.function),
        }
    }
}

/// Canonical Convex function path (`module.js:function`, defaulting to `:default`).
#[derive(Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct CanonicalizedUdfPath {
    module: PathBuf,
    function: String,
}

impl CanonicalizedUdfPath {
    pub fn strip(self) -> UdfPath {
        let mut module = self.module;
        if module.extension().is_some_and(|ext| ext == "js") {
            module.set_extension("");
        }
        let function = (self.function != "default").then_some(self.function);
        UdfPath { module, function }
    }
}

impl fmt::Debug for CanonicalizedUdfPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for CanonicalizedUdfPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.module.to_string_lossy(), self.function)
    }
}

impl FromStr for CanonicalizedUdfPath {
    type Err = WireError;

    fn from_str(p: &str) -> Result<Self, Self::Err> {
        Ok(p.parse::<UdfPath>()?.canonicalize())
    }
}

impl From<CanonicalizedUdfPath> for String {
    fn from(p: CanonicalizedUdfPath) -> Self {
        p.to_string()
    }
}

#[derive(
    Copy, Clone, Debug, Default, Eq, PartialEq, PartialOrd, Ord, Serialize, Deserialize, Hash,
)]
pub struct QueryId(u32);

impl QueryId {
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    pub const fn get_id(&self) -> u32 {
        self.0
    }
}

impl fmt::Display for QueryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

pub type QuerySetVersion = u32;
pub type IdentityVersion = u32;
pub type SessionRequestSeqNumber = u32;
pub type SerializedQueryJournal = Option<String>;

/// List of log lines emitted by a Convex function execution.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogLinesMessage(pub Vec<String>);

/// Serialized JSON argument array sent with a query, mutation, or action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializedArgs(pub JsonValue);

impl SerializedArgs {
    pub fn from_args(value: Vec<JsonValue>) -> Result<Self, serde_json::Error> {
        Ok(Self(JsonValue::Array(value)))
    }

    pub fn from_slice(value: &[u8]) -> Result<Self, serde_json::Error> {
        Ok(Self(serde_json::from_slice(value)?))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query {
    pub query_id: QueryId,
    pub udf_path: UdfPath,
    pub args: SerializedArgs,
    pub journal: Option<SerializedQueryJournal>,
    pub component_path: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QuerySetModification {
    Add(Query),
    Remove { query_id: QueryId },
}

#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub enum AuthenticationToken {
    User(String),
    #[default]
    None,
}

/// UUID v4 session identifier carried in `ClientMessage::Connect`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct SessionId([u8; 16]);

impl SessionId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Lowercase hyphenated UUID string (`8-4-4-4-12`).
    pub fn as_hyphenated(&self) -> String {
        fn hex(nibble: u8) -> char {
            match nibble {
                0..=9 => (b'0' + nibble) as char,
                10..=15 => (b'a' + (nibble - 10)) as char,
                _ => '0',
            }
        }
        let mut out = String::with_capacity(36);
        for (i, &byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                out.push('-');
            }
            out.push(hex(byte >> 4));
            out.push(hex(byte & 0x0f));
        }
        out
    }
}

impl Deref for SessionId {
    type Target = [u8; 16];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_hyphenated())
    }
}

impl FromStr for SessionId {
    type Err = WireError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex: String = match s.len() {
            36 => {
                let mut digits = String::with_capacity(32);
                for (i, ch) in s.chars().enumerate() {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        if ch != '-' {
                            return Err(WireError::new(format!("invalid session id UUID: {s}")));
                        }
                    } else if ch.is_ascii_hexdigit() {
                        digits.push(ch);
                    } else {
                        return Err(WireError::new(format!("invalid session id UUID: {s}")));
                    }
                }
                digits
            }
            32 if s.chars().all(|c| c.is_ascii_hexdigit()) => s.to_owned(),
            _ => return Err(WireError::new(format!("invalid session id UUID: {s}"))),
        };
        let mut bytes = [0u8; 16];
        let mut chars = hex.chars();
        for slot in &mut bytes {
            let hi = chars
                .next()
                .and_then(|c| c.to_digit(16))
                .ok_or_else(|| WireError::new(format!("invalid session id UUID: {s}")))?;
            let lo = chars
                .next()
                .and_then(|c| c.to_digit(16))
                .ok_or_else(|| WireError::new(format!("invalid session id UUID: {s}")))?;
            *slot = ((hi << 4) | lo) as u8;
        }
        Ok(Self(bytes))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClientMessage {
    Connect {
        session_id: SessionId,
        connection_count: u32,
        last_close_reason: String,
        max_observed_timestamp: Option<Timestamp>,
        client_ts: Option<u64>,
    },
    ModifyQuerySet {
        base_version: QuerySetVersion,
        new_version: QuerySetVersion,
        modifications: Vec<QuerySetModification>,
    },
    Mutation {
        request_id: SessionRequestSeqNumber,
        udf_path: UdfPath,
        args: SerializedArgs,
        component_path: Option<String>,
    },
    Action {
        request_id: SessionRequestSeqNumber,
        udf_path: UdfPath,
        args: SerializedArgs,
        component_path: Option<String>,
    },
    Authenticate {
        base_version: IdentityVersion,
        token: AuthenticationToken,
    },
}

impl AsRef<str> for ClientMessage {
    fn as_ref(&self) -> &str {
        match self {
            Self::Connect { .. } => "Connect",
            Self::ModifyQuerySet { .. } => "ModifyQuerySet",
            Self::Mutation { .. } => "Mutation",
            Self::Action { .. } => "Action",
            Self::Authenticate { .. } => "Authenticate",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct StateVersion {
    pub query_set: QuerySetVersion,
    pub identity: IdentityVersion,
    pub ts: Timestamp,
}

impl StateVersion {
    pub const fn initial() -> Self {
        Self {
            query_set: 0,
            identity: 0,
            ts: Timestamp::MIN,
        }
    }
}

#[expect(
    clippy::enum_variant_names,
    reason = "matches Convex sync protocol wire variant names"
)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StateModification<V> {
    QueryUpdated {
        query_id: QueryId,
        value: V,
        log_lines: LogLinesMessage,
        journal: SerializedQueryJournal,
    },
    QueryFailed {
        query_id: QueryId,
        error_message: String,
        log_lines: LogLinesMessage,
        journal: SerializedQueryJournal,
        error_data: Option<V>,
    },
    QueryRemoved {
        query_id: QueryId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ErrorPayload<V> {
    Message(String),
    ErrorData { message: String, data: V },
}

impl<V> ErrorPayload<V> {
    pub fn get_message(&self) -> &str {
        match self {
            Self::Message(message) => message,
            Self::ErrorData { message, .. } => message,
        }
    }

    pub fn get_data(&self) -> Option<&V> {
        match self {
            Self::Message(_) => None,
            Self::ErrorData { data, .. } => Some(data),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServerMessage<V> {
    Transition {
        start_version: StateVersion,
        end_version: StateVersion,
        modifications: Vec<StateModification<V>>,
        client_clock_skew: Option<i64>,
        server_ts: Option<Timestamp>,
    },
    TransitionChunk {
        chunk: String,
        part_number: u32,
        total_parts: u32,
        transition_id: String,
    },
    MutationResponse {
        request_id: SessionRequestSeqNumber,
        result: Result<V, ErrorPayload<V>>,
        ts: Option<Timestamp>,
        log_lines: LogLinesMessage,
    },
    ActionResponse {
        request_id: SessionRequestSeqNumber,
        result: Result<V, ErrorPayload<V>>,
        log_lines: LogLinesMessage,
    },
    AuthError {
        error_message: String,
        base_version: Option<IdentityVersion>,
        auth_update_attempted: Option<bool>,
    },
    FatalError {
        error_message: String,
    },
    Ping,
}

// ---------------------------------------------------------------------------
// Serde helpers and JSON wire conversions
// ---------------------------------------------------------------------------

/// Distinguishes a missing field (`None`) from an explicit JSON `null` (`Some(None)`).
fn double_option<'de, T, D>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(de).map(Some)
}

/// Ensures JSON `"errorData": null` deserializes as `Some(JsonValue::Null)`, not `None`.
fn deserialize_some<'de, T, D>(de: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(de).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type")]
enum QuerySetModificationWire {
    #[serde(rename_all = "camelCase")]
    Add {
        query_id: QueryId,
        udf_path: String,
        #[serde(default)]
        args: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "double_option")]
        journal: Option<SerializedQueryJournal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component_path: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Remove { query_id: QueryId },
}

impl TryFrom<QuerySetModification> for JsonValue {
    type Error = WireError;

    fn try_from(m: QuerySetModification) -> Result<Self, Self::Error> {
        let wire = match m {
            QuerySetModification::Add(q) => QuerySetModificationWire::Add {
                query_id: q.query_id,
                udf_path: String::from(q.udf_path),
                args: q.args.0,
                journal: q.journal,
                component_path: q.component_path,
            },
            QuerySetModification::Remove { query_id } => {
                QuerySetModificationWire::Remove { query_id }
            }
        };
        Ok(serde_json::to_value(wire)?)
    }
}

impl TryFrom<JsonValue> for QuerySetModification {
    type Error = WireError;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        let wire: QuerySetModificationWire = serde_json::from_value(value)?;
        match wire {
            QuerySetModificationWire::Add {
                query_id,
                udf_path,
                args,
                journal,
                component_path,
            } => Ok(Self::Add(Query {
                query_id,
                udf_path: udf_path.parse()?,
                args: SerializedArgs(args),
                journal,
                component_path,
            })),
            QuerySetModificationWire::Remove { query_id } => Ok(Self::Remove { query_id }),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "tokenType")]
enum AuthTokenWire {
    User { value: String },
    None,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type")]
enum ClientMessageWire {
    #[serde(rename_all = "camelCase")]
    Connect {
        session_id: String,
        connection_count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_close_reason: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_observed_timestamp: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_ts: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    ModifyQuerySet {
        base_version: u32,
        new_version: u32,
        modifications: Vec<JsonValue>,
    },
    #[serde(rename_all = "camelCase")]
    Mutation {
        request_id: u32,
        udf_path: String,
        args: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component_path: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Action {
        request_id: u32,
        udf_path: String,
        args: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component_path: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Authenticate {
        base_version: u32,
        #[serde(flatten)]
        token: AuthTokenWire,
    },
}

impl TryFrom<ClientMessage> for JsonValue {
    type Error = WireError;

    fn try_from(m: ClientMessage) -> Result<Self, Self::Error> {
        let wire = match m {
            ClientMessage::Connect {
                session_id,
                connection_count,
                last_close_reason,
                max_observed_timestamp,
                client_ts,
            } => ClientMessageWire::Connect {
                session_id: session_id.as_hyphenated(),
                connection_count,
                last_close_reason: Some(last_close_reason),
                max_observed_timestamp: max_observed_timestamp.map(Timestamp::encode_wire),
                client_ts: client_ts.map(|ts| ts as i64),
            },
            ClientMessage::ModifyQuerySet {
                base_version,
                new_version,
                modifications,
            } => ClientMessageWire::ModifyQuerySet {
                base_version,
                new_version,
                modifications: modifications
                    .into_iter()
                    .map(JsonValue::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            },
            ClientMessage::Mutation {
                request_id,
                udf_path,
                args,
                component_path,
            } => ClientMessageWire::Mutation {
                request_id,
                udf_path: String::from(udf_path),
                args: args.0,
                component_path,
            },
            ClientMessage::Action {
                request_id,
                udf_path,
                args,
                component_path,
            } => ClientMessageWire::Action {
                request_id,
                udf_path: String::from(udf_path),
                args: args.0,
                component_path,
            },
            ClientMessage::Authenticate {
                base_version,
                token,
            } => ClientMessageWire::Authenticate {
                base_version,
                token: match token {
                    AuthenticationToken::User(value) => AuthTokenWire::User { value },
                    AuthenticationToken::None => AuthTokenWire::None,
                },
            },
        };
        Ok(serde_json::to_value(wire)?)
    }
}

impl TryFrom<JsonValue> for ClientMessage {
    type Error = WireError;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        let wire: ClientMessageWire = serde_json::from_value(value)?;
        match wire {
            ClientMessageWire::Connect {
                session_id,
                connection_count,
                last_close_reason,
                max_observed_timestamp,
                client_ts,
            } => Ok(Self::Connect {
                session_id: session_id.parse()?,
                connection_count,
                last_close_reason: last_close_reason.unwrap_or_else(|| "unknown".to_owned()),
                max_observed_timestamp: max_observed_timestamp
                    .as_deref()
                    .map(Timestamp::decode_wire)
                    .transpose()?,
                client_ts: client_ts.map(|ts| ts as u64),
            }),
            ClientMessageWire::ModifyQuerySet {
                base_version,
                new_version,
                modifications,
            } => Ok(Self::ModifyQuerySet {
                base_version,
                new_version,
                modifications: modifications
                    .into_iter()
                    .map(QuerySetModification::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            }),
            ClientMessageWire::Mutation {
                request_id,
                udf_path,
                args,
                component_path,
            } => Ok(Self::Mutation {
                request_id,
                udf_path: udf_path.parse()?,
                args: SerializedArgs(args),
                component_path,
            }),
            ClientMessageWire::Action {
                request_id,
                udf_path,
                args,
                component_path,
            } => Ok(Self::Action {
                request_id,
                udf_path: udf_path.parse()?,
                args: SerializedArgs(args),
                component_path,
            }),
            ClientMessageWire::Authenticate {
                base_version,
                token,
            } => Ok(Self::Authenticate {
                base_version,
                token: match token {
                    AuthTokenWire::User { value } => AuthenticationToken::User(value),
                    AuthTokenWire::None => AuthenticationToken::None,
                },
            }),
        }
    }
}

impl From<StateVersion> for JsonValue {
    fn from(v: StateVersion) -> Self {
        json!({
            "querySet": v.query_set,
            "identity": v.identity,
            "ts": v.ts.encode_wire(),
        })
    }
}

impl TryFrom<JsonValue> for StateVersion {
    type Error = WireError;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct StateVersionWire {
            query_set: u32,
            identity: u32,
            ts: String,
        }
        let wire: StateVersionWire = serde_json::from_value(value)?;
        Ok(Self {
            query_set: wire.query_set,
            identity: wire.identity,
            ts: Timestamp::decode_wire(&wire.ts)?,
        })
    }
}

impl<V: Into<JsonValue>> From<StateModification<V>> for JsonValue {
    fn from(m: StateModification<V>) -> Self {
        match m {
            StateModification::QueryUpdated {
                query_id,
                value,
                log_lines,
                journal,
            } => json!({
                "type": "QueryUpdated",
                "queryId": query_id,
                "value": value.into(),
                "logLines": log_lines,
                "journal": journal,
            }),
            StateModification::QueryFailed {
                query_id,
                error_message,
                log_lines,
                journal,
                error_data,
            } => {
                let mut map = serde_json::Map::new();
                map.insert("type".into(), json!("QueryFailed"));
                map.insert("queryId".into(), json!(query_id));
                map.insert("errorMessage".into(), json!(error_message));
                map.insert("logLines".into(), json!(log_lines));
                map.insert("journal".into(), json!(journal));
                if let Some(data) = error_data {
                    map.insert("errorData".into(), data.into());
                }
                JsonValue::Object(map)
            }
            StateModification::QueryRemoved { query_id } => json!({
                "type": "QueryRemoved",
                "queryId": query_id,
            }),
        }
    }
}

impl<V> TryFrom<JsonValue> for StateModification<V>
where
    V: TryFrom<JsonValue>,
    V::Error: fmt::Display,
{
    type Error = WireError;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        #[expect(
            clippy::enum_variant_names,
            reason = "matches Convex sync protocol wire type tag names"
        )]
        #[derive(Deserialize)]
        #[serde(tag = "type")]
        enum StateModificationWire {
            #[serde(rename_all = "camelCase")]
            QueryUpdated {
                query_id: QueryId,
                value: JsonValue,
                log_lines: LogLinesMessage,
                journal: SerializedQueryJournal,
            },
            #[serde(rename_all = "camelCase")]
            QueryFailed {
                query_id: QueryId,
                error_message: String,
                log_lines: LogLinesMessage,
                journal: SerializedQueryJournal,
                #[serde(default, deserialize_with = "deserialize_some")]
                error_data: Option<JsonValue>,
            },
            #[serde(rename_all = "camelCase")]
            QueryRemoved { query_id: QueryId },
        }
        let wire: StateModificationWire = serde_json::from_value(value)?;
        match wire {
            StateModificationWire::QueryUpdated {
                query_id,
                value,
                log_lines,
                journal,
            } => Ok(Self::QueryUpdated {
                query_id,
                value: V::try_from(value).map_err(|e| WireError::new(e.to_string()))?,
                log_lines,
                journal,
            }),
            StateModificationWire::QueryFailed {
                query_id,
                error_message,
                log_lines,
                journal,
                error_data,
            } => Ok(Self::QueryFailed {
                query_id,
                error_message,
                log_lines,
                journal,
                error_data: error_data
                    .map(|data| V::try_from(data).map_err(|e| WireError::new(e.to_string())))
                    .transpose()?,
            }),
            StateModificationWire::QueryRemoved { query_id } => Ok(Self::QueryRemoved { query_id }),
        }
    }
}

impl<V: Into<JsonValue>> From<ServerMessage<V>> for JsonValue {
    fn from(m: ServerMessage<V>) -> Self {
        match m {
            ServerMessage::Transition {
                start_version,
                end_version,
                modifications,
                client_clock_skew,
                server_ts,
            } => json!({
                "type": "Transition",
                "startVersion": JsonValue::from(start_version),
                "endVersion": JsonValue::from(end_version),
                "modifications": modifications.into_iter().map(JsonValue::from).collect::<Vec<_>>(),
                "clientClockSkew": JsonValue::from(client_clock_skew),
                "serverTs": JsonValue::from(server_ts),
            }),
            ServerMessage::MutationResponse {
                request_id,
                result: Ok(value),
                ts,
                log_lines,
            } => json!({
                "type": "MutationResponse",
                "requestId": request_id,
                "success": true,
                "result": value.into(),
                "ts": ts.map(Timestamp::encode_wire),
                "logLines": log_lines,
            }),
            ServerMessage::MutationResponse {
                request_id,
                result: Err(error_payload),
                ts,
                log_lines,
            } => {
                let mut map = serde_json::Map::new();
                map.insert("type".into(), json!("MutationResponse"));
                map.insert("requestId".into(), json!(request_id));
                map.insert("success".into(), json!(false));
                map.insert("result".into(), json!(error_payload.get_message()));
                map.insert("ts".into(), json!(ts.map(Timestamp::encode_wire)));
                map.insert("logLines".into(), json!(log_lines));
                if let ErrorPayload::ErrorData { data, .. } = error_payload {
                    map.insert("errorData".into(), data.into());
                }
                JsonValue::Object(map)
            }
            ServerMessage::ActionResponse {
                request_id,
                result: Ok(value),
                log_lines,
            } => json!({
                "type": "ActionResponse",
                "requestId": request_id,
                "success": true,
                "result": value.into(),
                "logLines": log_lines,
            }),
            ServerMessage::ActionResponse {
                request_id,
                result: Err(error_payload),
                log_lines,
            } => {
                let mut map = serde_json::Map::new();
                map.insert("type".into(), json!("ActionResponse"));
                map.insert("requestId".into(), json!(request_id));
                map.insert("success".into(), json!(false));
                map.insert("result".into(), json!(error_payload.get_message()));
                map.insert("logLines".into(), json!(log_lines));
                if let ErrorPayload::ErrorData { data, .. } = error_payload {
                    map.insert("errorData".into(), data.into());
                }
                JsonValue::Object(map)
            }
            ServerMessage::AuthError {
                error_message,
                base_version,
                auth_update_attempted,
            } => {
                let mut map = serde_json::Map::new();
                map.insert("type".into(), json!("AuthError"));
                map.insert("error".into(), json!(error_message));
                map.insert("baseVersion".into(), json!(base_version));
                if let Some(attempted) = auth_update_attempted {
                    map.insert("authUpdateAttempted".into(), json!(attempted));
                }
                JsonValue::Object(map)
            }
            ServerMessage::TransitionChunk {
                chunk,
                part_number,
                total_parts,
                transition_id,
            } => json!({
                "type": "TransitionChunk",
                "chunk": chunk,
                "partNumber": part_number,
                "totalParts": total_parts,
                "transitionId": transition_id,
            }),
            ServerMessage::FatalError { error_message } => json!({
                "type": "FatalError",
                "error": error_message,
            }),
            ServerMessage::Ping => json!({
                "type": "Ping",
            }),
        }
    }
}

fn decode_response_result<V>(
    success: bool,
    result: JsonValue,
    error_data: Option<JsonValue>,
) -> Result<Result<V, ErrorPayload<V>>, WireError>
where
    V: TryFrom<JsonValue>,
    V::Error: fmt::Display,
{
    if success {
        Ok(Ok(
            V::try_from(result).map_err(|e| WireError::new(e.to_string()))?
        ))
    } else {
        let message: String = serde_json::from_value(result)?;
        let payload = match error_data {
            Some(data) => ErrorPayload::ErrorData {
                message,
                data: V::try_from(data).map_err(|e| WireError::new(e.to_string()))?,
            },
            None => ErrorPayload::Message(message),
        };
        Ok(Err(payload))
    }
}

impl<V> TryFrom<JsonValue> for ServerMessage<V>
where
    V: TryFrom<JsonValue>,
    V::Error: fmt::Display,
{
    type Error = WireError;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "type")]
        enum ServerMessageWire {
            #[serde(rename_all = "camelCase")]
            Transition {
                start_version: JsonValue,
                end_version: JsonValue,
                modifications: Vec<JsonValue>,
                client_clock_skew: Option<i64>,
                server_ts: Option<i64>,
            },
            #[serde(rename_all = "camelCase")]
            MutationResponse {
                request_id: SessionRequestSeqNumber,
                success: bool,
                result: JsonValue,
                ts: Option<String>,
                log_lines: LogLinesMessage,
                #[serde(default, deserialize_with = "deserialize_some")]
                error_data: Option<JsonValue>,
            },
            #[serde(rename_all = "camelCase")]
            ActionResponse {
                request_id: SessionRequestSeqNumber,
                success: bool,
                result: JsonValue,
                log_lines: LogLinesMessage,
                #[serde(default, deserialize_with = "deserialize_some")]
                error_data: Option<JsonValue>,
            },
            #[serde(rename_all = "camelCase")]
            FatalError { error: String },
            #[serde(rename_all = "camelCase")]
            AuthError {
                error: String,
                base_version: Option<IdentityVersion>,
                auth_update_attempted: Option<bool>,
            },
            #[serde(rename_all = "camelCase")]
            TransitionChunk {
                chunk: String,
                part_number: u32,
                total_parts: u32,
                transition_id: String,
            },
            #[serde(rename_all = "camelCase")]
            Ping {},
        }
        let wire: ServerMessageWire = serde_json::from_value(value)?;
        match wire {
            ServerMessageWire::Transition {
                start_version,
                end_version,
                modifications,
                client_clock_skew,
                server_ts,
            } => Ok(Self::Transition {
                start_version: start_version.try_into()?,
                end_version: end_version.try_into()?,
                modifications: modifications
                    .into_iter()
                    .map(StateModification::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
                client_clock_skew,
                server_ts: server_ts.map(Timestamp::try_from).transpose()?,
            }),
            ServerMessageWire::MutationResponse {
                request_id,
                success,
                result,
                ts,
                log_lines,
                error_data,
            } => Ok(Self::MutationResponse {
                request_id,
                result: decode_response_result(success, result, error_data)?,
                ts: ts.as_deref().map(Timestamp::decode_wire).transpose()?,
                log_lines,
            }),
            ServerMessageWire::ActionResponse {
                request_id,
                success,
                result,
                log_lines,
                error_data,
            } => Ok(Self::ActionResponse {
                request_id,
                result: decode_response_result(success, result, error_data)?,
                log_lines,
            }),
            ServerMessageWire::FatalError { error } => Ok(Self::FatalError {
                error_message: error,
            }),
            ServerMessageWire::AuthError {
                error,
                base_version,
                auth_update_attempted,
            } => Ok(Self::AuthError {
                error_message: error,
                base_version,
                auth_update_attempted,
            }),
            ServerMessageWire::TransitionChunk {
                chunk,
                part_number,
                total_parts,
                transition_id,
            } => Ok(Self::TransitionChunk {
                chunk,
                part_number,
                total_parts,
                transition_id,
            }),
            ServerMessageWire::Ping {} => Ok(Self::Ping),
        }
    }
}

#[cfg(test)]
mod tests {
    use convex_sync_types as upstream;
    use serde_json::{Value as JsonValue, json};

    use super::*;
    use crate::convex::value::ConvexValue;

    const UUID_STR: &str = "01234567-89ab-4def-8123-456789abcdef";

    fn ts(v: u64) -> Timestamp {
        Timestamp::try_from(v).unwrap()
    }

    fn up_ts(v: u64) -> upstream::Timestamp {
        upstream::Timestamp::try_from(v).unwrap()
    }

    #[test]
    fn timestamp_le_base64_and_bounds_match_upstream() {
        for raw in [0u64, 1, 255, 1_700_000_000_000_000_000, i64::MAX as u64] {
            let local = ts(raw);
            let encoded = local.encode_wire();
            let decoded = Timestamp::decode_wire(&encoded).unwrap();
            assert_eq!(decoded, local);

            // Cross-check exact wire string against upstream StateVersion JSON.
            let local_sv = JsonValue::from(StateVersion {
                query_set: 1,
                identity: 2,
                ts: local,
            });
            let up_sv = JsonValue::from(upstream::StateVersion {
                query_set: 1,
                identity: 2,
                ts: up_ts(raw),
            });
            assert_eq!(local_sv, up_sv, "raw={raw}");
            assert_eq!(local_sv["ts"], encoded);
        }
        assert!(Timestamp::try_from((i64::MAX as u64) + 1).is_err());
        assert!(Timestamp::try_from(-1i64).is_err());
        assert!(Timestamp::decode_wire("not-valid-b64!!!").is_err());
        assert!(Timestamp::decode_wire("AQID").is_err()); // 3 bytes, not 8
    }

    #[test]
    fn session_id_roundtrips_and_matches_upstream_uuid() {
        let local: SessionId = UUID_STR.parse().unwrap();
        let up: upstream::SessionId = UUID_STR.parse().unwrap();
        assert_eq!(local.as_hyphenated(), format!("{}", up.as_hyphenated()));
        assert_eq!(local.to_string(), UUID_STR);
        assert_eq!(*local, *up.as_bytes());

        // Simple 32-char hex UUID also parses.
        let compact: SessionId = "0123456789ab4def8123456789abcdef".parse().unwrap();
        assert_eq!(compact, local);

        for bad in [
            "",
            "01234567-89ab-4def-8123-456789abcde",
            "01234567_89ab-4def-8123-456789abcdef",
            "zzzzzzzz-89ab-4def-8123-456789abcdef",
        ] {
            assert!(bad.parse::<SessionId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn udf_path_parsing_and_canonicalization_match_upstream() {
        let valid = [
            "messages:list",
            "messages.js:list",
            "foo/bar/baz:get_one",
            "test",
            "test.js",
            "_system/frontend/list:default",
            "account:view",
            "vtop:fetch",
        ];
        for raw in valid {
            let local: UdfPath = raw.parse().unwrap();
            let up: upstream::UdfPath = raw.parse().unwrap();
            assert_eq!(String::from(local.clone()), String::from(up.clone()));
            assert_eq!(local.to_string(), up.to_string());
            let local_c = local.canonicalize();
            let up_c = up.canonicalize();
            assert_eq!(String::from(local_c.clone()), String::from(up_c.clone()));
            assert_eq!(
                String::from(local_c.strip()),
                String::from(up_c.strip()),
                "strip {raw}"
            );
        }

        let invalid = [
            "",
            ":fn",
            "/abs/path:fn",
            "foo/../bar:fn",
            "foo.ts:bar",
            "foo:1bad",
            "foo:___",
            "foo:bad-name",
            "foo/___/bar:fn",
        ];
        for raw in invalid {
            assert!(raw.parse::<UdfPath>().is_err(), "local accepted {raw}");
            assert!(
                raw.parse::<upstream::UdfPath>().is_err(),
                "upstream accepted {raw}"
            );
        }
    }

    #[test]
    fn client_messages_have_exact_json_parity_with_upstream_and_golden_fixtures() {
        let local_cases: Vec<(&str, ClientMessage, upstream::ClientMessage, JsonValue)> = vec![
            (
                "Connect full",
                ClientMessage::Connect {
                    session_id: UUID_STR.parse().unwrap(),
                    connection_count: 3,
                    last_close_reason: "InitialConnect".into(),
                    max_observed_timestamp: Some(ts(42)),
                    client_ts: Some(1_700_000_000_123),
                },
                upstream::ClientMessage::Connect {
                    session_id: UUID_STR.parse().unwrap(),
                    connection_count: 3,
                    last_close_reason: "InitialConnect".into(),
                    max_observed_timestamp: Some(up_ts(42)),
                    client_ts: Some(1_700_000_000_123),
                },
                json!({
                    "type": "Connect",
                    "sessionId": UUID_STR,
                    "connectionCount": 3,
                    "lastCloseReason": "InitialConnect",
                    "maxObservedTimestamp": "KgAAAAAAAAA=",
                    "clientTs": 1_700_000_000_123i64,
                }),
            ),
            (
                "Connect minimal",
                ClientMessage::Connect {
                    session_id: UUID_STR.parse().unwrap(),
                    connection_count: 0,
                    last_close_reason: "InitialConnect".into(),
                    max_observed_timestamp: None,
                    client_ts: None,
                },
                upstream::ClientMessage::Connect {
                    session_id: UUID_STR.parse().unwrap(),
                    connection_count: 0,
                    last_close_reason: "InitialConnect".into(),
                    max_observed_timestamp: None,
                    client_ts: None,
                },
                json!({
                    "type": "Connect",
                    "sessionId": UUID_STR,
                    "connectionCount": 0,
                    "lastCloseReason": "InitialConnect",
                }),
            ),
            (
                "ModifyQuerySet Add + Remove",
                ClientMessage::ModifyQuerySet {
                    base_version: 0,
                    new_version: 1,
                    modifications: vec![
                        QuerySetModification::Add(Query {
                            query_id: QueryId::new(7),
                            udf_path: "mail:inbox".parse().unwrap(),
                            args: SerializedArgs::from_args(vec![json!({"id": "abc"})]).unwrap(),
                            journal: None,
                            component_path: None,
                        }),
                        QuerySetModification::Add(Query {
                            query_id: QueryId::new(8),
                            udf_path: "messages:list".parse().unwrap(),
                            args: SerializedArgs::from_args(vec![json!({})]).unwrap(),
                            journal: Some(Some("j1".into())),
                            component_path: Some("comp".into()),
                        }),
                        QuerySetModification::Remove {
                            query_id: QueryId::new(2),
                        },
                    ],
                },
                upstream::ClientMessage::ModifyQuerySet {
                    base_version: 0,
                    new_version: 1,
                    modifications: vec![
                        upstream::QuerySetModification::Add(upstream::Query {
                            query_id: upstream::QueryId::new(7),
                            udf_path: "mail:inbox".parse().unwrap(),
                            args: upstream::types::SerializedArgs::from_args(vec![
                                json!({"id": "abc"}),
                            ])
                            .unwrap(),
                            journal: None,
                            component_path: None,
                        }),
                        upstream::QuerySetModification::Add(upstream::Query {
                            query_id: upstream::QueryId::new(8),
                            udf_path: "messages:list".parse().unwrap(),
                            args: upstream::types::SerializedArgs::from_args(vec![json!({})])
                                .unwrap(),
                            journal: Some(Some("j1".into())),
                            component_path: Some("comp".into()),
                        }),
                        upstream::QuerySetModification::Remove {
                            query_id: upstream::QueryId::new(2),
                        },
                    ],
                },
                json!({
                    "type": "ModifyQuerySet",
                    "baseVersion": 0,
                    "newVersion": 1,
                    "modifications": [
                        {
                            "type": "Add",
                            "queryId": 7,
                            "udfPath": "mail:inbox",
                            "args": [{"id": "abc"}],
                        },
                        {
                            "type": "Add",
                            "queryId": 8,
                            "udfPath": "messages:list",
                            "args": [{}],
                            "journal": "j1",
                            "componentPath": "comp",
                        },
                        {
                            "type": "Remove",
                            "queryId": 2,
                        },
                    ],
                }),
            ),
            (
                "Mutation",
                ClientMessage::Mutation {
                    request_id: 5,
                    udf_path: "auth:token".parse().unwrap(),
                    args: SerializedArgs::from_args(vec![json!({"deviceId": "d1"})]).unwrap(),
                    component_path: None,
                },
                upstream::ClientMessage::Mutation {
                    request_id: 5,
                    udf_path: "auth:token".parse().unwrap(),
                    args: upstream::types::SerializedArgs::from_args(vec![
                        json!({"deviceId": "d1"}),
                    ])
                    .unwrap(),
                    component_path: None,
                },
                json!({
                    "type": "Mutation",
                    "requestId": 5,
                    "udfPath": "auth:token",
                    "args": [{"deviceId": "d1"}],
                }),
            ),
            (
                "Action",
                ClientMessage::Action {
                    request_id: 9,
                    udf_path: "vtop:fetch".parse().unwrap(),
                    args: SerializedArgs::from_args(vec![json!({"spec": "marks"})]).unwrap(),
                    component_path: Some("c1".into()),
                },
                upstream::ClientMessage::Action {
                    request_id: 9,
                    udf_path: "vtop:fetch".parse().unwrap(),
                    args: upstream::types::SerializedArgs::from_args(vec![
                        json!({"spec": "marks"}),
                    ])
                    .unwrap(),
                    component_path: Some("c1".into()),
                },
                json!({
                    "type": "Action",
                    "requestId": 9,
                    "udfPath": "vtop:fetch",
                    "args": [{"spec": "marks"}],
                    "componentPath": "c1",
                }),
            ),
            (
                "Authenticate User",
                ClientMessage::Authenticate {
                    base_version: 1,
                    token: AuthenticationToken::User("jwt-abc".into()),
                },
                upstream::ClientMessage::Authenticate {
                    base_version: 1,
                    token: upstream::AuthenticationToken::User("jwt-abc".into()),
                },
                json!({
                    "type": "Authenticate",
                    "baseVersion": 1,
                    "tokenType": "User",
                    "value": "jwt-abc",
                }),
            ),
            (
                "Authenticate None",
                ClientMessage::Authenticate {
                    base_version: 2,
                    token: AuthenticationToken::None,
                },
                upstream::ClientMessage::Authenticate {
                    base_version: 2,
                    token: upstream::AuthenticationToken::None,
                },
                json!({
                    "type": "Authenticate",
                    "baseVersion": 2,
                    "tokenType": "None",
                }),
            ),
        ];

        for (label, local, up, golden) in local_cases {
            assert_eq!(local.as_ref(), up.as_ref(), "AsRef<str> for {label}");
            let local_json = JsonValue::try_from(local.clone()).unwrap();
            let up_json = JsonValue::try_from(up.clone()).unwrap();
            assert_eq!(local_json, up_json, "JSON parity for {label}");
            assert_eq!(local_json, golden, "golden JSON for {label}");
            // Roundtrip both our JSON and upstream's JSON back into local & upstream.
            let back_local = ClientMessage::try_from(up_json.clone()).unwrap();
            assert_eq!(back_local, local, "roundtrip local for {label}");
            let back_up = upstream::ClientMessage::try_from(local_json).unwrap();
            assert_eq!(back_up, up, "roundtrip upstream for {label}");
        }
    }

    #[test]
    fn server_messages_have_exact_json_parity_with_upstream_and_golden_fixtures() {
        let cases: Vec<(
            &str,
            ServerMessage<ConvexValue>,
            upstream::ServerMessage<ConvexValue>,
            JsonValue,
        )> = vec![
            (
                "Transition all modifications",
                ServerMessage::Transition {
                    start_version: StateVersion::initial(),
                    end_version: StateVersion {
                        query_set: 2,
                        identity: 1,
                        ts: ts(10),
                    },
                    modifications: vec![
                        StateModification::QueryUpdated {
                            query_id: QueryId::new(0),
                            value: ConvexValue(json!({"ok": true, "n": 4})),
                            log_lines: LogLinesMessage(vec!["line1".into()]),
                            journal: Some("j".into()),
                        },
                        StateModification::QueryFailed {
                            query_id: QueryId::new(1),
                            error_message: "boom".into(),
                            log_lines: LogLinesMessage(vec![]),
                            journal: None,
                            error_data: None,
                        },
                        StateModification::QueryFailed {
                            query_id: QueryId::new(2),
                            error_message: "Uncaught ConvexError".into(),
                            log_lines: LogLinesMessage(vec![]),
                            journal: None,
                            error_data: Some(ConvexValue(json!({"code": "unauthenticated"}))),
                        },
                        StateModification::QueryFailed {
                            query_id: QueryId::new(3),
                            error_message: "null data".into(),
                            log_lines: LogLinesMessage(vec![]),
                            journal: None,
                            error_data: Some(ConvexValue(JsonValue::Null)),
                        },
                        StateModification::QueryRemoved {
                            query_id: QueryId::new(4),
                        },
                    ],
                    client_clock_skew: Some(-12),
                    server_ts: Some(ts(999)),
                },
                upstream::ServerMessage::Transition {
                    start_version: upstream::StateVersion::initial(),
                    end_version: upstream::StateVersion {
                        query_set: 2,
                        identity: 1,
                        ts: up_ts(10),
                    },
                    modifications: vec![
                        upstream::StateModification::QueryUpdated {
                            query_id: upstream::QueryId::new(0),
                            value: ConvexValue(json!({"ok": true, "n": 4})),
                            log_lines: upstream::LogLinesMessage(vec!["line1".into()]),
                            journal: Some("j".into()),
                        },
                        upstream::StateModification::QueryFailed {
                            query_id: upstream::QueryId::new(1),
                            error_message: "boom".into(),
                            log_lines: upstream::LogLinesMessage(vec![]),
                            journal: None,
                            error_data: None,
                        },
                        upstream::StateModification::QueryFailed {
                            query_id: upstream::QueryId::new(2),
                            error_message: "Uncaught ConvexError".into(),
                            log_lines: upstream::LogLinesMessage(vec![]),
                            journal: None,
                            error_data: Some(ConvexValue(json!({"code": "unauthenticated"}))),
                        },
                        upstream::StateModification::QueryFailed {
                            query_id: upstream::QueryId::new(3),
                            error_message: "null data".into(),
                            log_lines: upstream::LogLinesMessage(vec![]),
                            journal: None,
                            error_data: Some(ConvexValue(JsonValue::Null)),
                        },
                        upstream::StateModification::QueryRemoved {
                            query_id: upstream::QueryId::new(4),
                        },
                    ],
                    client_clock_skew: Some(-12),
                    server_ts: Some(up_ts(999)),
                },
                json!({
                    "type": "Transition",
                    "startVersion": { "querySet": 0, "identity": 0, "ts": "AAAAAAAAAAA=" },
                    "endVersion": { "querySet": 2, "identity": 1, "ts": "CgAAAAAAAAA=" },
                    "modifications": [
                        {
                            "type": "QueryUpdated",
                            "queryId": 0,
                            "value": {"ok": true, "n": 4},
                            "logLines": ["line1"],
                            "journal": "j",
                        },
                        {
                            "type": "QueryFailed",
                            "queryId": 1,
                            "errorMessage": "boom",
                            "logLines": [],
                            "journal": null,
                        },
                        {
                            "type": "QueryFailed",
                            "queryId": 2,
                            "errorMessage": "Uncaught ConvexError",
                            "logLines": [],
                            "journal": null,
                            "errorData": {"code": "unauthenticated"},
                        },
                        {
                            "type": "QueryFailed",
                            "queryId": 3,
                            "errorMessage": "null data",
                            "logLines": [],
                            "journal": null,
                            "errorData": null,
                        },
                        {
                            "type": "QueryRemoved",
                            "queryId": 4,
                        },
                    ],
                    "clientClockSkew": -12,
                    "serverTs": 999,
                }),
            ),
            (
                "MutationResponse Ok",
                ServerMessage::MutationResponse {
                    request_id: 1,
                    result: Ok(ConvexValue(json!("id1"))),
                    ts: Some(ts(20)),
                    log_lines: LogLinesMessage(vec![]),
                },
                upstream::ServerMessage::MutationResponse {
                    request_id: 1,
                    result: Ok(ConvexValue(json!("id1"))),
                    ts: Some(up_ts(20)),
                    log_lines: upstream::LogLinesMessage(vec![]),
                },
                json!({
                    "type": "MutationResponse",
                    "requestId": 1,
                    "success": true,
                    "result": "id1",
                    "ts": "FAAAAAAAAAA=",
                    "logLines": [],
                }),
            ),
            (
                "MutationResponse Message error",
                ServerMessage::MutationResponse {
                    request_id: 2,
                    result: Err(ErrorPayload::Message("bad args".into())),
                    ts: None,
                    log_lines: LogLinesMessage(vec!["warn".into()]),
                },
                upstream::ServerMessage::MutationResponse {
                    request_id: 2,
                    result: Err(upstream::ErrorPayload::Message("bad args".into())),
                    ts: None,
                    log_lines: upstream::LogLinesMessage(vec!["warn".into()]),
                },
                json!({
                    "type": "MutationResponse",
                    "requestId": 2,
                    "success": false,
                    "result": "bad args",
                    "ts": null,
                    "logLines": ["warn"],
                }),
            ),
            (
                "MutationResponse ErrorData with null",
                ServerMessage::MutationResponse {
                    request_id: 3,
                    result: Err(ErrorPayload::ErrorData {
                        message: "Uncaught ConvexError".into(),
                        data: ConvexValue(JsonValue::Null),
                    }),
                    ts: None,
                    log_lines: LogLinesMessage(vec![]),
                },
                upstream::ServerMessage::MutationResponse {
                    request_id: 3,
                    result: Err(upstream::ErrorPayload::ErrorData {
                        message: "Uncaught ConvexError".into(),
                        data: ConvexValue(JsonValue::Null),
                    }),
                    ts: None,
                    log_lines: upstream::LogLinesMessage(vec![]),
                },
                json!({
                    "type": "MutationResponse",
                    "requestId": 3,
                    "success": false,
                    "result": "Uncaught ConvexError",
                    "ts": null,
                    "logLines": [],
                    "errorData": null,
                }),
            ),
            (
                "ActionResponse Ok",
                ServerMessage::ActionResponse {
                    request_id: 4,
                    result: Ok(ConvexValue(json!({"$bytes": "AQID"}))),
                    log_lines: LogLinesMessage(vec![]),
                },
                upstream::ServerMessage::ActionResponse {
                    request_id: 4,
                    result: Ok(ConvexValue(json!({"$bytes": "AQID"}))),
                    log_lines: upstream::LogLinesMessage(vec![]),
                },
                json!({
                    "type": "ActionResponse",
                    "requestId": 4,
                    "success": true,
                    "result": {"$bytes": "AQID"},
                    "logLines": [],
                }),
            ),
            (
                "ActionResponse ErrorData",
                ServerMessage::ActionResponse {
                    request_id: 5,
                    result: Err(ErrorPayload::ErrorData {
                        message: "Uncaught ConvexError".into(),
                        data: ConvexValue(json!({"code": "session_expired"})),
                    }),
                    log_lines: LogLinesMessage(vec![]),
                },
                upstream::ServerMessage::ActionResponse {
                    request_id: 5,
                    result: Err(upstream::ErrorPayload::ErrorData {
                        message: "Uncaught ConvexError".into(),
                        data: ConvexValue(json!({"code": "session_expired"})),
                    }),
                    log_lines: upstream::LogLinesMessage(vec![]),
                },
                json!({
                    "type": "ActionResponse",
                    "requestId": 5,
                    "success": false,
                    "result": "Uncaught ConvexError",
                    "logLines": [],
                    "errorData": {"code": "session_expired"},
                }),
            ),
            (
                "ActionResponse Message error",
                ServerMessage::ActionResponse {
                    request_id: 6,
                    result: Err(ErrorPayload::Message("timeout".into())),
                    log_lines: LogLinesMessage(vec![]),
                },
                upstream::ServerMessage::ActionResponse {
                    request_id: 6,
                    result: Err(upstream::ErrorPayload::Message("timeout".into())),
                    log_lines: upstream::LogLinesMessage(vec![]),
                },
                json!({
                    "type": "ActionResponse",
                    "requestId": 6,
                    "success": false,
                    "result": "timeout",
                    "logLines": [],
                }),
            ),
            (
                "AuthError with authUpdateAttempted",
                ServerMessage::AuthError {
                    error_message: "token rejected".into(),
                    base_version: Some(0),
                    auth_update_attempted: Some(false),
                },
                upstream::ServerMessage::AuthError {
                    error_message: "token rejected".into(),
                    base_version: Some(0),
                    auth_update_attempted: Some(false),
                },
                json!({
                    "type": "AuthError",
                    "error": "token rejected",
                    "baseVersion": 0,
                    "authUpdateAttempted": false,
                }),
            ),
            (
                "AuthError without authUpdateAttempted",
                ServerMessage::AuthError {
                    error_message: "expired".into(),
                    base_version: None,
                    auth_update_attempted: None,
                },
                upstream::ServerMessage::AuthError {
                    error_message: "expired".into(),
                    base_version: None,
                    auth_update_attempted: None,
                },
                json!({
                    "type": "AuthError",
                    "error": "expired",
                    "baseVersion": null,
                }),
            ),
            (
                "TransitionChunk",
                ServerMessage::TransitionChunk {
                    chunk: "abc".into(),
                    part_number: 1,
                    total_parts: 3,
                    transition_id: "tx-1".into(),
                },
                upstream::ServerMessage::TransitionChunk {
                    chunk: "abc".into(),
                    part_number: 1,
                    total_parts: 3,
                    transition_id: "tx-1".into(),
                },
                json!({
                    "type": "TransitionChunk",
                    "chunk": "abc",
                    "partNumber": 1,
                    "totalParts": 3,
                    "transitionId": "tx-1",
                }),
            ),
            (
                "FatalError",
                ServerMessage::FatalError {
                    error_message: "deployment paused".into(),
                },
                upstream::ServerMessage::FatalError {
                    error_message: "deployment paused".into(),
                },
                json!({
                    "type": "FatalError",
                    "error": "deployment paused",
                }),
            ),
            (
                "Ping",
                ServerMessage::Ping,
                upstream::ServerMessage::Ping,
                json!({ "type": "Ping" }),
            ),
        ];

        for (label, local, up, golden) in cases {
            let local_json = JsonValue::from(local.clone());
            let up_json = JsonValue::from(up.clone());
            assert_eq!(local_json, up_json, "JSON parity for {label}");
            assert_eq!(local_json, golden, "golden JSON for {label}");
            // Deserialize upstream's JSON with local, and local's JSON with upstream.
            let back_local = ServerMessage::<ConvexValue>::try_from(up_json).unwrap();
            assert_eq!(back_local, local, "roundtrip local for {label}");
            let back_up = upstream::ServerMessage::<ConvexValue>::try_from(local_json).unwrap();
            assert_eq!(back_up, up, "roundtrip upstream for {label}");
        }
    }

    #[test]
    fn wire_deserializes_omitted_optional_fields_like_convex_server() {
        // Connect without optional fields defaults lastCloseReason to "unknown".
        let connect = ClientMessage::try_from(json!({
            "type": "Connect",
            "sessionId": UUID_STR,
            "connectionCount": 0,
        }))
        .unwrap();
        assert_eq!(
            connect,
            ClientMessage::Connect {
                session_id: UUID_STR.parse().unwrap(),
                connection_count: 0,
                last_close_reason: "unknown".into(),
                max_observed_timestamp: None,
                client_ts: None,
            }
        );

        // Transition without optional clientClockSkew / serverTs.
        let transition = ServerMessage::<ConvexValue>::try_from(json!({
            "type": "Transition",
            "startVersion": { "querySet": 0, "identity": 0, "ts": "AAAAAAAAAAA=" },
            "endVersion": { "querySet": 1, "identity": 0, "ts": "AQAAAAAAAAA=" },
            "modifications": [],
        }))
        .unwrap();
        assert_eq!(
            transition,
            ServerMessage::Transition {
                start_version: StateVersion::initial(),
                end_version: StateVersion {
                    query_set: 1,
                    identity: 0,
                    ts: ts(1),
                },
                modifications: vec![],
                client_clock_skew: None,
                server_ts: None,
            }
        );
    }
}
