//! Pure policy and scheduling state machines (route plan, source plan, handover board, prompt
//! board, server codes, queue, retry cooldowns, page status, inspector runs, problem
//! classification, settings rows, sync health and OTP auto-fill).

pub mod consent;
pub mod handover_board;
pub mod inspector_runs;
pub mod od_marks;
pub mod otp_autofill;
pub mod page_state;
pub mod problem;
pub mod queue;
pub mod route_plan;
pub mod server_code;
pub mod settings_rows;
pub mod source_plan;
pub mod sync_health;
pub mod tries;
