//! The student's feedback threads with the developer. Wire names are read leniently: a value a
//! newer server adds maps to the nearest known variant, so the inbox still opens.

/// What a thread is about, as the student picked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum FeedbackCategory {
    Bug,
    Feature,
    Vtop,
    Other,
}

impl FeedbackCategory {
    pub const ALL: [Self; 4] = [Self::Bug, Self::Feature, Self::Vtop, Self::Other];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "feature",
            Self::Vtop => "vtop",
            Self::Other => "other",
        }
    }

    /// An unknown name is [`Self::Other`].
    pub fn from_wire(name: &str) -> Self {
        match name {
            "bug" => Self::Bug,
            "feature" => Self::Feature,
            "vtop" => Self::Vtop,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum FeedbackStatus {
    Open,
    Replied,
    Planned,
    Resolved,
}

impl FeedbackStatus {
    /// An unknown name is [`Self::Open`], which promises the student nothing.
    pub fn from_wire(name: &str) -> Self {
        match name {
            "replied" => Self::Replied,
            "planned" => Self::Planned,
            "resolved" => Self::Resolved,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum FeedbackSender {
    Student,
    Dev,
}

impl FeedbackSender {
    /// Anything but the student's own message is [`Self::Dev`]: words they didn't write are
    /// never shown as theirs.
    pub fn from_wire(name: &str) -> Self {
        match name {
            "student" => Self::Student,
            _ => Self::Dev,
        }
    }
}

/// What the student agreed to attach about the app and phone.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeedbackDiagnostics {
    pub app_version: String,
    pub build_code: i64,
    pub route: String,
    pub platform: String,
    pub os_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeedbackMessage {
    pub id: String,
    pub sender: FeedbackSender,
    pub body: String,
    /// Unix seconds, as every time here.
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeedbackThread {
    pub id: String,
    /// The reference the student can quote (`FB7K2M`).
    pub short_id: String,
    pub category: FeedbackCategory,
    pub title: String,
    pub status: FeedbackStatus,
    pub diagnostics: Option<FeedbackDiagnostics>,
    pub logs_attached: bool,
    pub last_message_preview: String,
    pub last_sender: FeedbackSender,
    pub unread: bool,
    pub message_count: u32,
    pub created_at: i64,
    pub updated_at: i64,
    pub messages: Vec<FeedbackMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeedbackInbox {
    pub registration_number: String,
    pub unread_count: u32,
    pub threads: Vec<FeedbackThread>,
}

/// A thread just made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeedbackCreated {
    pub id: String,
    pub short_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_roundtrip_their_wire_names() {
        for category in FeedbackCategory::ALL {
            assert_eq!(FeedbackCategory::from_wire(category.wire_name()), category);
        }
    }

    #[test]
    fn statuses_and_senders_read_their_wire_names() {
        let statuses = [
            ("open", FeedbackStatus::Open),
            ("replied", FeedbackStatus::Replied),
            ("planned", FeedbackStatus::Planned),
            ("resolved", FeedbackStatus::Resolved),
        ];
        for (name, want) in statuses {
            assert_eq!(FeedbackStatus::from_wire(name), want, "{name}");
        }
        let senders = [
            ("student", FeedbackSender::Student),
            ("dev", FeedbackSender::Dev),
        ];
        for (name, want) in senders {
            assert_eq!(FeedbackSender::from_wire(name), want, "{name}");
        }
    }

    #[test]
    fn unknown_wire_names_fall_back() {
        assert_eq!(
            FeedbackCategory::from_wire("praise"),
            FeedbackCategory::Other
        );
        assert_eq!(FeedbackStatus::from_wire("shelved"), FeedbackStatus::Open);
        assert_eq!(FeedbackSender::from_wire("system"), FeedbackSender::Dev);
    }
}
