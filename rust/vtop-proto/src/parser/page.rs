//! Small extractors for the login and landing pages: CSRF token,
//! registration number, CAPTCHA image and login error banner.

use super::html::{Attrs, Tag, Tags, find_first, for_each_element_while};
use super::word_text;

const CAPTCHA_CLASSES: [&str; 4] = ["form-control", "img-fluid", "bg-light", "border-0"];
const ALERT_CLASSES: [&str; 2] = ["text-danger", "text-center"];

/// Reads `var`/`let`/`const <name> = "<value>"` (either quote style) out of inline script,
/// requiring exact identifier boundaries so `id` never matches `identity`.
pub fn extract_javascript_var(page: &str, name: &str) -> Option<String> {
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let bytes = page.as_bytes();
    for keyword in ["var", "let", "const"] {
        let mut offset = 0;
        while let Some(rel) = page.get(offset..).and_then(|s| s.find(keyword)) {
            let kw_start = offset + rel;
            let kw_end = kw_start + keyword.len();
            offset = kw_end;
            if kw_start > 0 && bytes.get(kw_start - 1).copied().is_some_and(is_ident) {
                continue;
            }
            let Some(after_kw) = page.get(kw_end..) else {
                break;
            };
            if !after_kw.starts_with(char::is_whitespace) {
                continue;
            }
            let Some(after_name) = after_kw.trim_start().strip_prefix(name) else {
                continue;
            };
            if after_name.as_bytes().first().copied().is_some_and(is_ident) {
                continue;
            }
            let Some(after_eq) = after_name.trim_start().strip_prefix('=') else {
                continue;
            };
            let after_eq = after_eq.trim_start();
            let Some(quote) = after_eq.chars().next() else {
                continue;
            };
            if quote != '"' && quote != '\'' {
                continue;
            }
            if let Some((value, _)) = after_eq.get(quote.len_utf8()..)?.split_once(quote) {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn non_empty_value(attrs: Attrs<'_>) -> Option<String> {
    let value = attrs.get("value")?;
    (!value.trim().is_empty()).then(|| value.into_owned())
}

pub fn extract_csrf_token(page: &str) -> Option<String> {
    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
            && attrs.eq_attr("name", "_csrf")
            && let Some(value) = non_empty_value(attrs)
        {
            return Some(value);
        }
    }
    extract_javascript_var(page, "csrfValue")
}

pub fn extract_registration_number(page: &str) -> Option<String> {
    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
            && attrs.eq_attr("type", "hidden")
            && attrs.eq_attr("name", "authorizedIDX")
            && let Some(value) = non_empty_value(attrs)
        {
            return Some(value);
        }
    }
    extract_javascript_var(page, "id")
}

/// The CSRF token and registration number from one parse of a signed-in page.
pub fn extract_session_fields(page: &str) -> (Option<String>, Option<String>) {
    let mut csrf: Option<String> = None;
    let mut registration: Option<String> = None;

    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
        {
            if csrf.is_none() && attrs.eq_attr("name", "_csrf") {
                csrf = non_empty_value(attrs);
            }
            if registration.is_none()
                && attrs.eq_attr("type", "hidden")
                && attrs.eq_attr("name", "authorizedIDX")
            {
                registration = non_empty_value(attrs);
            }
            if csrf.is_some() && registration.is_some() {
                break;
            }
        }
    }

    let csrf = csrf.or_else(|| extract_javascript_var(page, "csrfValue"));
    let registration = registration.or_else(|| extract_javascript_var(page, "id"));
    (csrf, registration)
}

/// The `data:image/...;base64,...` CAPTCHA source on the prelogin page.
/// Prefers the Bootstrap CAPTCHA classes and falls back to any inline `data:image/` base64 `<img>`.
pub fn extract_captcha_data(page: &str) -> Option<String> {
    let mut fallback = None;
    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("img")
            && let Some(src) = attrs.get("src")
            && src.starts_with("data:image/")
            && src.contains("base64,")
        {
            if attrs.has_all_classes(&CAPTCHA_CLASSES) {
                return Some(src.into_owned());
            }
            if fallback.is_none() {
                fallback = Some(src.into_owned());
            }
        }
    }
    fallback
}

/// Text of the red alert banner on the login page, whitespace-collapsed.
pub fn login_alert_message(page: &str) -> Option<String> {
    if let Some(element) = find_first(page, |tag, attrs| {
        tag.eq_ignore_ascii_case("span")
            && attrs.has_all_classes(&ALERT_CLASSES)
            && attrs.eq_attr("role", "alert")
    }) {
        return Some(word_text(element.inner));
    }

    let mut fallback: Option<String> = None;
    for_each_element_while(
        page,
        |tag, attrs| {
            (tag.eq_ignore_ascii_case("span") || tag.eq_ignore_ascii_case("div"))
                && attrs.eq_attr("role", "alert")
                && (attrs.has_class("text-danger") || attrs.has_class("alert-danger"))
        },
        |element| {
            let text = word_text(element.inner);
            if !text.is_empty() {
                fallback = Some(text);
                return false;
            }
            if fallback.is_none() {
                fallback = Some(text);
            }
            true
        },
    );
    fallback
}

pub fn login_page_error(page: &str) -> String {
    match login_alert_message(page) {
        Some(message) if message.is_empty() => "We could not sign you in. Please try again.".into(),
        Some(message) => message,
        None => "We could not sign you in because VTOP returned an unexpected response.".into(),
    }
}

pub fn is_invalid_credentials_response(page: &str) -> bool {
    let Some(message) = login_alert_message(page) else {
        return false;
    };
    let message = message.to_lowercase();
    message.contains("invalid username/password") || message.contains("invalid loginid/password")
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn is_otp_text(text: &str) -> bool {
    contains_ascii_case_insensitive(text, "otp sent to your registered")
        || contains_ascii_case_insensitive(text, "security otp")
}

/// True only when VTOP's security OTP prompt is actually rendered in the DOM (an active OTP
/// container/input or visible text outside HTML comments, `<script>`, and `<style>`). VTOP's
/// login template includes commented-out/JS "SECURITY OTP" markers on every `/vtop/login/error`
/// page even when credentials are wrong, so raw substring checks false-positive.
pub fn is_security_otp_required_response(page: &str) -> bool {
    let mut cursor = 0;
    let mut raw_tag: Option<&str> = None;

    for tok in Tags::new(page) {
        let (start, after) = match tok {
            Tag::Start { start, after, .. } | Tag::End { start, after, .. } => (start, after),
        };
        if raw_tag.is_none()
            && let Some(between) = page.get(cursor..start)
            && is_otp_text(&word_text(between))
        {
            return true;
        }
        match tok {
            Tag::Start { name, attrs, .. } if raw_tag.is_none() => {
                if attrs.eq_attr("id", "securityOtpCode")
                    || attrs.eq_attr("id", "otpContent")
                    || (name.eq_ignore_ascii_case("input") && attrs.eq_attr("name", "otpCode"))
                {
                    return true;
                }
                if name.eq_ignore_ascii_case("script") || name.eq_ignore_ascii_case("style") {
                    raw_tag = Some(name);
                }
            }
            Tag::End { name, .. }
                if raw_tag.is_some_and(|open| open.eq_ignore_ascii_case(name)) =>
            {
                raw_tag = None;
            }
            _ => {}
        }
        cursor = after;
    }

    raw_tag.is_none()
        && page
            .get(cursor..)
            .is_some_and(|tail| is_otp_text(&word_text(tail)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csrf_comes_from_input_or_script() {
        assert_eq!(
            extract_csrf_token(r#"<input name="_csrf" value="abc">"#).as_deref(),
            Some("abc")
        );
        assert_eq!(
            extract_csrf_token(r#"<script>var csrfValue = 'xyz';</script>"#).as_deref(),
            Some("xyz")
        );
        assert_eq!(extract_csrf_token("<p>nothing</p>"), None);
    }

    #[test]
    fn registration_number_comes_from_hidden_input_or_script() {
        assert_eq!(
            extract_registration_number(
                r#"<input type="hidden" name="authorizedIDX" value="22BCE0001">"#
            )
            .as_deref(),
            Some("22BCE0001")
        );
        assert_eq!(
            extract_registration_number(r#"<script>var id = "22BCE0002";</script>"#).as_deref(),
            Some("22BCE0002")
        );
        assert_eq!(
            extract_javascript_var(
                r#"<script>let identity = "wrong"; const id = '22BCE0003';</script>"#,
                "id"
            )
            .as_deref(),
            Some("22BCE0003")
        );
    }

    #[test]
    fn session_fields_come_from_one_parse() {
        let page = r#"<input name="_csrf" value="abc"><input type="hidden" name="authorizedIDX" value="22BCE0001">"#;
        assert_eq!(
            extract_session_fields(page),
            (Some("abc".into()), Some("22BCE0001".into()))
        );
    }

    #[test]
    fn captcha_must_be_inline_base64() {
        let page = r#"<img class="form-control img-fluid bg-light border-0" src="data:image/jpeg;base64,AAAA">"#;
        assert_eq!(
            extract_captcha_data(page).as_deref(),
            Some("data:image/jpeg;base64,AAAA")
        );
        let remote = r#"<img class="form-control img-fluid bg-light border-0" src="/captcha.jpg">"#;
        assert_eq!(extract_captcha_data(remote), None);
        let fallback = r#"<form><img class="captcha" src="data:image/png;base64,BBBB"></form>"#;
        assert_eq!(
            extract_captcha_data(fallback).as_deref(),
            Some("data:image/png;base64,BBBB")
        );
    }

    #[test]
    fn login_errors_are_classified() {
        let invalid = r#"<span class="text-danger text-center" role="alert">
            Invalid  LoginId/Password </span>"#;
        assert!(is_invalid_credentials_response(invalid));
        assert_eq!(login_page_error(invalid), "Invalid LoginId/Password");
        assert!(!is_invalid_credentials_response("<p></p>"));
        assert!(is_security_otp_required_response(
            "<p>OTP sent to your registered email.</p>"
        ));
        assert!(is_security_otp_required_response(
            "<p>OTP sent to your registered email</p>"
        ));
        assert_eq!(
            login_page_error("<p></p>"),
            "We could not sign you in because VTOP returned an unexpected response."
        );
    }

    #[test]
    fn skips_empty_and_valueless_inputs_before_js_fallback() {
        let csrf_later = r#"<input name="_csrf"><input name="_csrf" value=""><input name="_csrf" value="   "><input name="_csrf" value="tok-2">"#;
        assert_eq!(extract_csrf_token(csrf_later).as_deref(), Some("tok-2"));

        let csrf_js = r#"<input name="_csrf" value=""><script>var csrfValue = "js-tok";</script>"#;
        assert_eq!(extract_csrf_token(csrf_js).as_deref(), Some("js-tok"));

        let reg_later = r#"<input type="hidden" name="authorizedIDX"><input type="hidden" name="authorizedIDX" value=""><input type="hidden" name="authorizedIDX" value="24BCE9999">"#;
        assert_eq!(
            extract_registration_number(reg_later).as_deref(),
            Some("24BCE9999")
        );

        let reg_js = r#"<input type="hidden" name="authorizedIDX" value=""><script>const id = '24BCE8888';</script>"#;
        assert_eq!(
            extract_registration_number(reg_js).as_deref(),
            Some("24BCE8888")
        );

        let session_mixed = r#"
            <input name="_csrf">
            <input type="hidden" name="authorizedIDX" value="">
            <input name="_csrf" value="real-csrf">
            <input type="hidden" name="authorizedIDX" value="24BCE7777">
        "#;
        assert_eq!(
            extract_session_fields(session_mixed),
            (Some("real-csrf".into()), Some("24BCE7777".into()))
        );

        let session_js_fallback = r#"
            <input name="_csrf" value="">
            <input type="hidden" name="authorizedIDX">
            <script>var csrfValue = "c1"; var id = "24BCE6666";</script>
        "#;
        assert_eq!(
            extract_session_fields(session_js_fallback),
            (Some("c1".into()), Some("24BCE6666".into()))
        );
    }

    #[test]
    fn login_alert_prefers_exact_span_and_falls_back_to_danger_alert() {
        let both = r#"
            <div class="alert alert-danger" role="alert">Generic banner</div>
            <span class="text-danger text-center" role="alert">Invalid Captcha</span>
        "#;
        assert_eq!(
            login_alert_message(both).as_deref(),
            Some("Invalid Captcha")
        );

        let div_fallback =
            r#"<div class="alert alert-danger" role="alert"> Invalid  Username/Password </div>"#;
        assert_eq!(
            login_alert_message(div_fallback).as_deref(),
            Some("Invalid Username/Password")
        );
        assert!(is_invalid_credentials_response(div_fallback));

        let span_fallback = r#"<span class="text-danger" role="alert">Account locked</span>"#;
        assert_eq!(
            login_alert_message(span_fallback).as_deref(),
            Some("Account locked")
        );

        let non_danger = r#"<div class="alert alert-info" role="alert">Maintenance notice</div>"#;
        assert_eq!(login_alert_message(non_danger), None);
    }

    #[test]
    fn security_otp_detection_matches_case_insensitively() {
        assert!(is_security_otp_required_response(
            "<div>OTP Sent To Your Registered Mobile</div>"
        ));
        assert!(is_security_otp_required_response(
            "<h4>Enter SECURITY OTP to continue</h4>"
        ));
        assert!(is_security_otp_required_response(
            r#"<div id="otpContent"><input id="securityOtpCode" name="otpCode"></div>"#
        ));
        assert!(!is_security_otp_required_response("<div>Sign in</div>"));
        assert!(!is_security_otp_required_response(""));
    }

    #[test]
    fn security_otp_ignores_html_comments_scripts_and_styles_on_login_error() {
        let vtop_error_page = r#"
            <style>#securityOtpCode { letter-spacing: 2px; }</style>
            <div class="card-body">
                <!-- ===== SECURITY OTP BLOCK — shown when inactivity or new IP detected ===== -->
                <span class="text-danger text-center" role="alert">Invalid Username/Password</span>
            </div>
            <script>
                var securityOtpPending = null;
                /* ===== SECURITY OTP FUNCTIONS ===== */
                function submitSecurityOtp() { console.log("security otp"); }
            </script>
        "#;
        assert!(!is_security_otp_required_response(vtop_error_page));
        assert!(is_invalid_credentials_response(vtop_error_page));
    }
}
