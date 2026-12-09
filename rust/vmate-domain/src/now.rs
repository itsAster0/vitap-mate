//! Home "Now" surface, live notifications, widget outings and Android Assistant ask types.

use vtop_analytics::exams::ScheduledPaper;
use vtop_analytics::outing::OutingRequest;
use vtop_analytics::records::ClassSlot;

use crate::pages::mess_menu::{Meal, MessTable};
use crate::policy::settings_rows::MealWindow;

#[expect(
    clippy::large_enum_variant,
    reason = "built once per answer, crosses FFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ClassUp {
    NoTimetable,
    NoneAhead,
    Up {
        day: i32,
        slot: ClassSlot,
        on_now: bool,
        classes: Vec<ClassSlot>,
    },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct NowPaper {
    pub exam: String,
    pub paper: ScheduledPaper,
    pub day: i32,
    pub end: Option<i32>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ExamNow {
    pub paper: NowPaper,
    pub from_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ClassAdvice {
    pub text: String,
    pub danger: bool,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct LiveClass {
    pub slot: ClassSlot,
    pub on_now: bool,
    pub then: Option<ClassSlot>,
    pub from_ms: i64,
    pub to_ms: i64,
    pub advice: Option<ClassAdvice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct MealNow {
    pub meal: Meal,
    pub day: i32,
    pub started: bool,
    pub windows: Vec<MealWindow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum NowTab {
    Exams,
    Meal { meal: Meal },
    Menu,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Now {
    pub today: i32,
    pub minute: i32,
    pub class_up: ClassUp,
    /// The Live update's class; None while class Live updates are off.
    pub live_class: Option<LiveClass>,
    /// The Live update's exam paper; None while exam Live updates are off.
    pub exam_now: Option<ExamNow>,
    pub papers_ahead: Option<Vec<NowPaper>>,
    pub meal: MealNow,
    pub tab: NowTab,
    pub quiet: Option<String>,
    pub wake_at_ms: Option<i64>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "a few per look, crosses FFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum OutingUpdate {
    Show { key: String, request: OutingRequest },
    Hide { key: String },
}

/// Request from Android Assistant app functions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum AssistantAsk {
    NextClass,
    Classes {
        days_from_today: i32,
    },
    Attendance,
    AttendancePlan,
    Exams {
        include_past: bool,
    },
    Marks,
    Grades,
    Outings,
    Calendar {
        from_days_from_today: i32,
        days: i32,
    },
    MessMenu {
        tables: Vec<MessTable>,
        name: String,
        days_from_today: i32,
    },
}
