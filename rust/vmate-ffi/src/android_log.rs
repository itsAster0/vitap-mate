//! Android-specific logcat & Perfetto ATrace sink (keeps core observability OS-neutral).

use std::sync::Arc;

use vmate_core::obs::LogSink;

#[cfg(target_os = "android")]
mod android {
    use std::ffi::{CString, c_char};

    use android_log_sys::{__android_log_write, LogPriority};

    use vmate_core::obs::LogSink;

    #[link(name = "android")]
    unsafe extern "C" {
        fn ATrace_beginSection(name: *const c_char);
        fn ATrace_endSection();
    }

    pub(super) struct AndroidSink;

    impl LogSink for AndroidSink {
        fn log(&self, level: &str, line: &str) {
            let priority = match level {
                "trace" => LogPriority::VERBOSE,
                "debug" => LogPriority::DEBUG,
                "warn" => LogPriority::WARN,
                "error" => LogPriority::ERROR,
                _ => LogPriority::INFO,
            };
            let text = CString::new(line.replace('\0', " ")).unwrap_or_default();
            // SAFETY: both pointers are valid NUL-terminated C strings for the call.
            unsafe { __android_log_write(priority as _, c"vitapmate".as_ptr(), text.as_ptr()) };
        }

        fn trace_begin(&self, name: &str) {
            let name = CString::new(name.replace('\0', " ")).unwrap_or_default();
            // SAFETY: `name` is a valid NUL-terminated C string that outlives the call.
            unsafe { ATrace_beginSection(name.as_ptr()) };
        }

        fn trace_end(&self) {
            // SAFETY: closes the ATrace section opened by `trace_begin` on this thread.
            unsafe { ATrace_endSection() };
        }
    }
}

#[cfg(not(target_os = "android"))]
struct NoopSink;

#[cfg(not(target_os = "android"))]
impl LogSink for NoopSink {
    fn log(&self, _level: &str, _line: &str) {}
    fn trace_begin(&self, _name: &str) {}
    fn trace_end(&self) {}
}

/// Returns the platform's log and trace sink (logcat + ATrace on Android, no-op elsewhere).
pub(crate) fn platform_sink() -> Arc<dyn LogSink> {
    #[cfg(target_os = "android")]
    {
        Arc::new(android::AndroidSink)
    }
    #[cfg(not(target_os = "android"))]
    {
        Arc::new(NoopSink)
    }
}
