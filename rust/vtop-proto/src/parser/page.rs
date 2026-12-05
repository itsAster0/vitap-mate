//! Small extractors for the login and landing pages: CSRF token,
//! registration number, CAPTCHA image and login error banner.

use super::html::{Tag, Tags, find_first};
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

pub fn extract_csrf_token(page: &str) -> Option<String> {
    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
            && attrs.eq_attr("name", "_csrf")
        {
            if let Some(value) = attrs.get("value") {
                return Some(value.into_owned());
            }
            break;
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
        {
            if let Some(value) = attrs.get("value") {
                return Some(value.into_owned());
            }
            break;
        }
    }
    extract_javascript_var(page, "id")
}

/// The CSRF token and registration number from one parse of a signed-in page.
pub fn extract_session_fields(page: &str) -> (Option<String>, Option<String>) {
    let mut csrf: Option<String> = None;
    let mut registration: Option<String> = None;
    let mut saw_csrf = false;
    let mut saw_reg = false;

    for tok in Tags::new(page) {
        if let Tag::Start { name, attrs, .. } = tok
            && name.eq_ignore_ascii_case("input")
        {
            if !saw_csrf && attrs.eq_attr("name", "_csrf") {
                saw_csrf = true;
                csrf = attrs.get("value").map(|v| v.into_owned());
            }
            if !saw_reg && attrs.eq_attr("type", "hidden") && attrs.eq_attr("name", "authorizedIDX")
            {
                saw_reg = true;
                registration = attrs.get("value").map(|v| v.into_owned());
            }
            if saw_csrf && saw_reg {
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
    find_first(page, |tag, attrs| {
        tag.eq_ignore_ascii_case("span")
            && attrs.has_all_classes(&ALERT_CLASSES)
            && attrs.eq_attr("role", "alert")
    })
    .map(|element| word_text(element.inner))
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

pub fn is_security_otp_required_response(page: &str) -> bool {
    page.to_lowercase()
        .contains("otp sent to your registered email")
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
}
