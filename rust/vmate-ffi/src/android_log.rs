//! Android-specific logcat & Perfetto ATrace sink (keeps core observability OS-neutral).

use std::sync::{Arc, Once, OnceLock};

use vmate_core::obs::LogSink;

/// Invokes `f` with a NUL-terminated C string for `text` (replacing interior NULs with spaces),
/// using a 512-byte stack buffer for normal-length messages and falling back to a heap `Vec` only
/// for longer strings.
#[cfg(any(target_os = "android", test))]
fn with_cstr<R>(text: &str, f: impl FnOnce(*const std::ffi::c_char) -> R) -> R {
    use std::ffi::c_char;

    const STACK_CAP: usize = 512;
    let bytes = text.as_bytes();
    if bytes.len() < STACK_CAP {
        let mut buf = [0u8; STACK_CAP];
        for (dst, &byte) in buf.iter_mut().zip(bytes) {
            *dst = if byte == 0 { b' ' } else { byte };
        }
        debug_assert!(
            !buf.iter().take(bytes.len()).any(|&byte| byte == 0),
            "stack C string must not contain interior NULs"
        );
        return f(buf.as_ptr().cast::<c_char>());
    }
    let mut owned = Vec::with_capacity(bytes.len().saturating_add(1));
    for &byte in bytes {
        owned.push(if byte == 0 { b' ' } else { byte });
    }
    owned.push(0);
    debug_assert_eq!(
        owned.last(),
        Some(&0),
        "heap C string must be NUL-terminated"
    );
    f(owned.as_ptr().cast::<c_char>())
}

#[cfg(target_os = "android")]
mod android {
    use std::ffi::c_char;

    use android_log_sys::{__android_log_write, LogPriority};

    use super::with_cstr;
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
            with_cstr(line, |ptr| {
                // SAFETY: both pointers are valid NUL-terminated C strings for the call.
                unsafe { __android_log_write(priority as _, c"vitapmate".as_ptr(), ptr) };
            });
        }

        fn trace_begin(&self, name: &str) {
            with_cstr(name, |ptr| {
                // SAFETY: `ptr` is a valid NUL-terminated C string that outlives the call.
                unsafe { ATrace_beginSection(ptr) };
            });
        }

        fn trace_end(&self) {
            // SAFETY: closes the ATrace section opened by `trace_begin` on this thread.
            unsafe { ATrace_endSection() };
        }
    }
}

/// Returns the cached platform log and trace sink (logcat + ATrace on Android, JS console on
/// `wasm32`, no-op elsewhere).
fn platform_sink() -> Arc<dyn LogSink> {
    static SINK: OnceLock<Arc<dyn LogSink>> = OnceLock::new();
    SINK.get_or_init(|| {
        #[cfg(target_os = "android")]
        {
            Arc::new(android::AndroidSink)
        }
        #[cfg(target_arch = "wasm32")]
        {
            Arc::new(crate::web_log::WebSink)
        }
        #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
        {
            Arc::new(vmate_core::obs::NoopSink)
        }
    })
    .clone()
}

/// Registers the platform sink with `vmate_core::obs` once per process without allocating on
/// subsequent calls.
pub(crate) fn ensure_sink() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| {
        vmate_core::obs::set_sink(platform_sink());
    });
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::with_cstr;

    #[test]
    fn with_cstr_handles_stack_interior_nul_and_heap_fallback() {
        let short = with_cstr("hello\0world", |ptr| {
            // SAFETY: `with_cstr` guarantees a valid NUL-terminated string for this closure.
            unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned()
        });
        assert_eq!(short, "hello world");

        let long_input = format!("{}\0{}", "a".repeat(600), "b".repeat(100));
        let long = with_cstr(&long_input, |ptr| {
            // SAFETY: `with_cstr` guarantees a valid NUL-terminated string for this closure.
            unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned()
        });
        assert_eq!(long.len(), 701);
        assert!(long.starts_with(&"a".repeat(600)));
        assert!(long.ends_with(&"b".repeat(100)));
    }
}
