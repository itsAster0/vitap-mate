//! VTOP's sign-in OTP in a Gmail API message (`users.messages.get` with
//! `format=full`), without I/O. The app (Kotlin, over FFI) and vtop-client
//! fetch the message and hand it here, so both read it the same way: a mail
//! from [`SENDER`] received after the OTP was issued, and the first
//! standalone 6-digit number in its snippet or body parts (HTML parts as
//! their text, without tags, styles or scripts).

use serde::Deserialize;

use crate::captcha::base64_url;
use crate::inputs::OtpCode;

/// The address VTOP's OTP mails come from.
pub const SENDER: &str = crate::VTOP_OTP_SENDER;

/// The address Gmail's forwarding confirmation mails come from.
pub const GMAIL_FORWARDING_SENDER: &str = "forwarding-noreply@google.com";

/// A Gmail forwarding confirmation email parsed from [`GMAIL_FORWARDING_SENDER`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmailConfirm {
    pub code: Option<String>,
    pub link: Option<String>,
    pub requester: Option<String>,
}

/// The fields of a Gmail API message the OTP is read from. No `Debug`: it
/// holds the mail.
#[derive(Deserialize, Default)]
pub struct Message {
    pub snippet: Option<String>,
    /// Milliseconds since the unix epoch, as a decimal string.
    #[serde(rename = "internalDate")]
    pub internal_date: Option<String>,
    pub payload: Option<Part>,
}

/// One MIME part; the payload is the root one.
#[derive(Deserialize, Default)]
pub struct Part {
    #[serde(rename = "mimeType")]
    pub mime_type: Option<String>,
    pub headers: Option<Vec<Header>>,
    pub body: Option<Body>,
    pub parts: Option<Vec<Part>>,
}

#[derive(Deserialize, Default)]
pub struct Header {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct Body {
    /// URL-safe base64.
    pub data: Option<String>,
}

/// The OTP in `message` when VTOP sent it at or after `since` (unix
/// seconds); `None` for an older mail, another sender or no code.
///
/// Decoded payload parts are checked before `snippet`: Gmail truncates snippets
/// around ~200 characters, which can cut a 10-character code mid-token.
pub fn otp(message: &Message, since: u64) -> Option<String> {
    if !received_since(message, since) || !from_sender(message, SENDER) {
        return None;
    }
    let body = payload_text(message);
    if let Some(code) = extract_otp_code(&body) {
        return Some(code);
    }
    let snippet = message.snippet.as_deref()?;
    extract_otp_code(&crate::parser::html::decode_entities(snippet))
}

/// The forwarding confirmation in `message` when Google sent it at or after
/// `since` (unix seconds); `None` for an older mail, another sender, or a
/// message with neither a code nor a valid Google confirmation link.
pub fn gmail_confirm(message: &Message, since: u64) -> Option<GmailConfirm> {
    if !received_since(message, since) || !from_sender(message, GMAIL_FORWARDING_SENDER) {
        return None;
    }
    let subject = header_value(message, "subject").unwrap_or_default();
    let text = format!("{subject}\n{}", message_text(message));
    let code = digits_after(&text, "confirmation code:").or_else(|| digits_after(&text, "(#"));
    let link = confirm_link(&text);
    if code.is_none() && link.is_none() {
        return None;
    }
    Some(GmailConfirm {
        code,
        link,
        requester: requester(subject),
    })
}

fn received_since(message: &Message, since: u64) -> bool {
    let received_ms = message
        .internal_date
        .as_deref()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    received_ms >= since.saturating_mul(1000)
}

fn header_value<'a>(message: &'a Message, name: &str) -> Option<&'a str> {
    message
        .payload
        .as_ref()
        .and_then(|payload| payload.headers.as_deref())
        .unwrap_or_default()
        .iter()
        .find(|header| {
            header
                .name
                .as_deref()
                .is_some_and(|h| h.eq_ignore_ascii_case(name))
        })
        .and_then(|header| header.value.as_deref())
}

/// A `From` header (any case) whose address is exactly `expected` (any case).
fn from_sender(message: &Message, expected: &str) -> bool {
    message
        .payload
        .as_ref()
        .and_then(|payload| payload.headers.as_deref())
        .unwrap_or_default()
        .iter()
        .any(|header| {
            header
                .name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("from"))
                && header
                    .value
                    .as_deref()
                    .is_some_and(|value| address(value).eq_ignore_ascii_case(expected))
        })
}

/// The address in a `From` value: inside the last `<...>` when there is
/// one, else the whole value, trimmed.
pub fn address(from: &str) -> &str {
    from.rsplit_once('<')
        .and_then(|(_, rest)| rest.split_once('>'))
        .map_or(from, |(address, _)| address)
        .trim()
}

fn is_quoted_printable(part: &Part) -> bool {
    part.headers
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|header| {
            header
                .name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("content-transfer-encoding"))
                && header
                    .value
                    .as_deref()
                    .is_some_and(|value| value.trim().eq_ignore_ascii_case("quoted-printable"))
        })
}

/// Every decoded body part (quoted-printable decoded only when declared by
/// `Content-Transfer-Encoding: quoted-printable`); HTML parts as their text.
fn payload_text(message: &Message) -> String {
    fn append(part: &Part, out: &mut String) {
        let data = part.body.as_ref().and_then(|body| body.data.as_deref());
        if let Some(data) = data.filter(|data| !data.is_empty())
            && let Some(bytes) = base64_url(data.trim_end_matches('=').as_bytes())
        {
            let raw = String::from_utf8_lossy(&bytes);
            let text = if is_quoted_printable(part) {
                decode_quoted_printable(&raw)
            } else {
                raw.into_owned()
            };
            let html = part
                .mime_type
                .as_deref()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"));
            out.push_str(&if html { html_text(&text) } else { text });
            out.push('\n');
        }
        for child in part.parts.as_deref().unwrap_or_default() {
            append(child, out);
        }
    }
    let mut text = String::new();
    if let Some(payload) = &message.payload {
        append(payload, &mut text);
    }
    text
}

/// Snippet plus every decoded body part; HTML parts as their text.
fn message_text(message: &Message) -> String {
    let mut text = String::new();
    if let Some(snippet) = &message.snippet {
        text.push_str(&crate::parser::html::decode_entities(snippet));
        text.push('\n');
    }
    text.push_str(&payload_text(message));
    text
}

/// The text of an HTML document: `<style>` and `<script>` contents,
/// comments and tags dropped, each tag leaving a space so text in separate
/// cells does not run together.
fn html_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((text, tag)) = rest.split_once('<') {
        out.push_str(text);
        out.push(' ');
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let after = if let Some(comment) = tag.strip_prefix("!--") {
            comment.split_once("-->").map(|(_, after)| after)
        } else if name == "style" || name == "script" {
            after_closing(tag, &name)
        } else {
            tag.split_once('>').map(|(_, after)| after)
        };
        let Some(after) = after else {
            return crate::parser::html::decode_entities(&out).into_owned();
        };
        rest = after;
    }
    out.push_str(rest);
    crate::parser::html::decode_entities(&out).into_owned()
}

/// What follows the first `</name ...>` (any case) in `html`.
fn after_closing<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = html;
    loop {
        let (_, after) = rest.split_once("</")?;
        if after
            .get(..name.len())
            .is_some_and(|tag| tag.eq_ignore_ascii_case(name))
        {
            return after.split_once('>').map(|(_, after)| after);
        }
        rest = after;
    }
}

/// Joins soft line breaks and turns each `=XX` (two hex digits) into its
/// byte; any other `=` stays as it is.
fn decode_quoted_printable(input: &str) -> String {
    let joined = input.replace("=\r\n", "").replace("=\n", "");
    let mut rest = joined.as_bytes();
    let mut out = Vec::with_capacity(rest.len());
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'='
            && let Some((&[high, low], after)) = tail.split_first_chunk::<2>()
            && let (Some(high), Some(low)) = (hex(high), hex(low))
        {
            out.push(high << 4 | low);
            rest = after;
            continue;
        }
        out.push(byte);
        rest = tail;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// The first run of exactly six ASCII digits.
pub fn first_six_digit_code(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .find(|run| run.len() == 6)
        .map(str::to_string)
}

/// Extracts a VTOP OTP from plain email text: first checks the token right after
/// `"Your One-Time Password"` (VTOP's newer alphanumeric+symbol template), then
/// falls back to the legacy standalone 6-digit code.
pub fn extract_otp_code(text: &str) -> Option<String> {
    labeled_otp_code(text).or_else(|| first_six_digit_code(text))
}

fn labeled_otp_code(text: &str) -> Option<String> {
    const LABELS: [&str; 5] = [
        "your one-time password",
        "one-time password",
        "one time password",
        "your otp",
        "verification code",
    ];
    let lower = text.to_ascii_lowercase();
    for label in LABELS {
        let mut offset = 0;
        while let Some(rel) = lower.get(offset..).and_then(|s| s.find(label)) {
            let start = offset + rel + label.len();
            offset = start;
            let Some(mut rest) = text.get(start..) else {
                continue;
            };
            rest = trim_otp_separator(rest);
            let mut iter = rest.split_whitespace();
            let Some(mut token) = iter.next() else {
                continue;
            };
            if token.eq_ignore_ascii_case("is") || token.eq_ignore_ascii_case("is:") {
                let Some(next) = iter.next() else {
                    continue;
                };
                token = next.trim_start_matches(':');
            }
            // Legacy sentences like "your OTP is 401295. Valid 5 min." end a numeric code with `.`.
            if let Some(digits) = token.strip_suffix('.')
                && !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
            {
                token = digits;
            }
            if OtpCode::is_valid(token) && !is_plain_prose(token) {
                return Some(token.to_owned());
            }
        }
    }
    None
}

/// Rejects plain English words after a label (e.g. `"Your One-Time Password expired."` or
/// `"One-Time Password Request"`).
fn is_plain_prose(token: &str) -> bool {
    let word = token.trim_end_matches(['.', ',', '!', ';', ':']);
    if word.is_empty() {
        return true;
    }
    let bytes = word.as_bytes();
    let all_lower = bytes.iter().all(u8::is_ascii_lowercase);
    let title_case = bytes.len() >= 2
        && bytes.first().is_some_and(u8::is_ascii_uppercase)
        && bytes
            .get(1..)
            .is_some_and(|rest| rest.iter().all(u8::is_ascii_lowercase));
    all_lower || title_case
}

fn trim_otp_separator(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '-' | '–' | '—'))
}

/// Digits immediately following `label` (case-insensitive), after optional whitespace.
fn digits_after(text: &str, label: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(label)?;
    let after = text.get(start + label.len()..)?.trim_start();
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

/// Extracts an `https://(<subdomain>.)*google.com/mail/vf-<token>` confirmation URL.
pub fn confirm_link(text: &str) -> Option<String> {
    const SCHEME: &str = "https://";
    const PATH_PREFIX: &str = "mail/vf-";
    let lower = text.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(rel) = lower.get(offset..)?.find(SCHEME) {
        let start = offset + rel;
        offset = start + SCHEME.len();
        let after_scheme = lower.get(offset..)?;
        let Some((host, after_host)) = after_scheme.split_once('/') else {
            continue;
        };
        if !is_google_host(host) {
            continue;
        }
        let Some(after_vf) = after_host.strip_prefix(PATH_PREFIX) else {
            continue;
        };
        let token_len = after_vf
            .bytes()
            .take_while(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'%' | b'.' | b'_' | b'~' | b'-')
            })
            .count();
        if token_len == 0 {
            continue;
        }
        if let Some(next) = after_vf.get(token_len..).and_then(|s| s.chars().next())
            && !next.is_whitespace()
            && !matches!(next, '"' | '\'' | '<' | '>')
        {
            continue;
        }
        let total_len = SCHEME.len() + host.len() + 1 + PATH_PREFIX.len() + token_len;
        return text.get(start..start + total_len).map(str::to_owned);
    }
    None
}

fn is_google_host(host: &str) -> bool {
    if host == "google.com" {
        return true;
    }
    let Some(prefix) = host.strip_suffix(".google.com") else {
        return false;
    };
    !prefix.is_empty()
        && prefix.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn requester(subject: &str) -> Option<String> {
    const LABEL: &str = "receive mail from ";
    let lower = subject.to_ascii_lowercase();
    let start = lower.find(LABEL)?;
    let word = subject
        .get(start + LABEL.len()..)?
        .split_whitespace()
        .next()?;
    word.contains('@').then(|| word.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// URL-safe base64 without padding, for building bodies.
    fn encode(text: &str) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in text.as_bytes().chunks(3) {
            let mut buf = [0_u8; 3];
            buf[..chunk.len()].copy_from_slice(chunk);
            let n = u32::from(buf[0]) << 16 | u32::from(buf[1]) << 8 | u32::from(buf[2]);
            for i in 0..=chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            }
        }
        out
    }

    fn mail(from: &str, snippet: &str, parts: serde_json::Value) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": "m1",
            "internalDate": "1763700000000",
            "snippet": snippet,
            "payload": {
                "mimeType": "multipart/alternative",
                "headers": [
                    {"name": "Subject", "value": "VTOP Login OTP"},
                    {"name": "From", "value": from}
                ],
                "body": {"size": 0},
                "parts": parts
            }
        }))
        .unwrap()
    }

    const VTOP: &str = "VTOP <noreply.sdc@vitap.ac.in>";
    const SINCE: u64 = 1_763_699_990;

    #[test]
    fn plain_text_mail() {
        let message = mail(
            VTOP,
            "",
            serde_json::json!([{
                "mimeType": "text/plain",
                "body": {"data": encode("Dear student, your OTP is 401295. Valid 5 min.\r\n")}
            }]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("401295"));
    }

    #[test]
    fn html_only_mail() {
        let html = "<html><body><p style=\"color:#123456\">Your OTP</p>\
                    <b>738201</b><p>ref 12345678</p></body></html>";
        let message = mail(
            "noreply.sdc@vitap.ac.in",
            "",
            serde_json::json!([{
                "mimeType": "text/html",
                "body": {"data": encode(html)}
            }]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("738201"));
    }

    #[test]
    fn quoted_printable_mail() {
        let body = "<td style=3D\"font-size:20px\">OTP: 11=\r\n2233</td>";
        let message = mail(
            VTOP,
            "",
            serde_json::json!([{
                "mimeType": "text/html",
                "headers": [{"name": "Content-Transfer-Encoding", "value": "quoted-printable"}],
                "body": {"data": encode(body)}
            }]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("112233"));
        assert_eq!(decode_quoted_printable("a=3Db=\nc=3d"), "a=bc=");
        // Only two hex digits make an escape; `=+1` is not one.
        assert_eq!(decode_quoted_printable("x=+1=4"), "x=+1=4");
    }

    #[test]
    fn non_qp_parts_and_snippets_preserve_equals_hex_and_decode_numeric_entities() {
        let html = "<p>Your One-Time Password</p><span>a=4Fk9&#43;J&#42;N</span>";
        let message = mail(
            VTOP,
            "",
            serde_json::json!([{
                "mimeType": "text/html",
                "body": {"data": encode(html)}
            }]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("a=4Fk9+J*N"));

        let snippet_msg = mail(
            VTOP,
            "Verification Code: a=4Fk9&#x2b;J*N",
            serde_json::json!([]),
        );
        assert_eq!(otp(&snippet_msg, SINCE).as_deref(), Some("a=4Fk9+J*N"));

        let alt_label = mail(
            VTOP,
            "",
            serde_json::json!([{
                "mimeType": "text/plain",
                "body": {"data": encode("One Time Password: jut94h+J*N")}
            }]),
        );
        assert_eq!(otp(&alt_label, SINCE).as_deref(), Some("jut94h+J*N"));
    }

    #[test]
    fn snippet_and_nested_parts_are_read() {
        let message = mail(
            "VTOP <NOREPLY.SDC@VITAP.AC.IN>",
            "Security OTP",
            serde_json::json!([{
                "mimeType": "multipart/related",
                "parts": [{"body": {"data": format!("{}==", encode("code 654321"))}}]
            }]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("654321"));
    }

    #[test]
    fn wrong_sender() {
        let message = mail(
            "someone@example.com",
            "Your OTP is 401295",
            serde_json::json!([]),
        );
        assert_eq!(otp(&message, SINCE), None);
        let no_headers: Message = serde_json::from_value(serde_json::json!({
            "internalDate": "1763700000000",
            "snippet": "Your OTP is 401295"
        }))
        .unwrap();
        assert_eq!(otp(&no_headers, SINCE), None);
    }

    #[test]
    fn lookalike_senders_are_rejected() {
        for from in [
            "fake-noreply.sdc@vitap.ac.in",
            "VTOP <fake-noreply.sdc@vitap.ac.in>",
            "noreply.sdc@vitap.ac.in.example.com",
            "\"noreply.sdc@vitap.ac.in\" <someone@example.com>",
        ] {
            let message = mail(from, "Your OTP is 401295", serde_json::json!([]));
            assert_eq!(otp(&message, SINCE), None, "{from}");
        }
    }

    #[test]
    fn display_name_and_angle_brackets_are_accepted() {
        for from in [
            "VIT-AP SDC <noreply.sdc@vitap.ac.in>",
            "\"VTOP, VIT-AP\" < Noreply.SDC@vitap.ac.in >",
            "  noreply.sdc@vitap.ac.in  ",
        ] {
            let message = mail(from, "Your OTP is 401295", serde_json::json!([]));
            assert_eq!(otp(&message, SINCE).as_deref(), Some("401295"), "{from}");
        }
    }

    #[test]
    fn html_styles_and_scripts_are_not_read() {
        let html = "<html><head><style>.otp { color: #654321; } td{background:#112233}</style>\
                    <script type=\"text/javascript\">var n = 999999;</script></head>\
                    <body bgcolor=\"#223344\"><!-- id 555555 --><table><tr><td>123</td><td>456</td></tr></table>\
                    <p style=\"color:#123456\">Your OTP is <b>482913</b></p></body></html>";
        let message = mail(
            VTOP,
            "",
            serde_json::json!([{"mimeType": "text/html", "body": {"data": encode(html)}}]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("482913"));
        assert_eq!(html_text("a<STYLE>x 111111</style >b<br/>c"), "a b c");
        // An unclosed tag ends the text.
        assert_eq!(html_text("ok <p class=\"x"), "ok  ");
    }

    #[test]
    fn mail_with_no_code() {
        let message = mail(
            VTOP,
            "Your password was changed",
            serde_json::json!([{"body": {"data": encode("ref 12345 and 1234567")}}]),
        );
        assert_eq!(otp(&message, SINCE), None);
    }

    #[test]
    fn older_mail_is_skipped() {
        let message = mail(VTOP, "Your OTP is 401295", serde_json::json!([]));
        assert_eq!(otp(&message, SINCE + 11).as_deref(), None);
        assert_eq!(otp(&message, SINCE + 10).as_deref(), Some("401295"));
    }

    #[test]
    fn bad_base64_part_is_skipped() {
        let message = mail(
            VTOP,
            "",
            serde_json::json!([
                {"body": {"data": "not base64!"}},
                {"body": {"data": encode("OTP 990011")}}
            ]),
        );
        assert_eq!(otp(&message, SINCE).as_deref(), Some("990011"));
    }

    #[test]
    fn six_digit_runs() {
        assert_eq!(
            first_six_digit_code("ref 12345678 then 654321").as_deref(),
            Some("654321")
        );
        assert_eq!(first_six_digit_code("no code 12345"), None);
    }

    #[test]
    fn otp_mail_golden_vectors() {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Vectors {
            sender: String,
            gmail_forwarding_sender: String,
            six_digit_codes: Vec<SixDigitCase>,
            otp: Vec<OtpCase>,
            gmail_confirm: Vec<ConfirmCase>,
        }
        #[derive(Deserialize)]
        struct SixDigitCase {
            name: String,
            text: String,
            expected: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OtpCase {
            name: String,
            from: String,
            subject: String,
            content_type: String,
            quoted_printable: bool,
            body: String,
            expected: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ConfirmCase {
            name: String,
            from: String,
            subject: String,
            content_type: String,
            quoted_printable: bool,
            body: String,
            expected: Option<ExpectedConfirm>,
        }
        #[derive(Deserialize)]
        struct ExpectedConfirm {
            code: Option<String>,
            link: Option<String>,
            requester: Option<String>,
        }

        let vectors: Vectors =
            serde_json::from_str(include_str!("../../vmate-shared/vectors/otp_mail.json")).unwrap();

        assert_eq!(SENDER, vectors.sender);
        assert_eq!(GMAIL_FORWARDING_SENDER, vectors.gmail_forwarding_sender);

        assert_eq!(vectors.six_digit_codes.len(), 8);
        for case in &vectors.six_digit_codes {
            assert_eq!(
                first_six_digit_code(&case.text),
                case.expected,
                "{}",
                case.name
            );
        }

        let build_message = |from: &str,
                             subject: &str,
                             content_type: &str,
                             quoted_printable: bool,
                             body: &str|
         -> Message {
            let part_headers = if quoted_printable {
                serde_json::json!([{"name": "Content-Transfer-Encoding", "value": "quoted-printable"}])
            } else {
                serde_json::json!([])
            };
            serde_json::from_value(serde_json::json!({
                "id": "v1",
                "internalDate": "1763700000000",
                "snippet": "",
                "payload": {
                    "mimeType": "multipart/alternative",
                    "headers": [
                        {"name": "Subject", "value": subject},
                        {"name": "From", "value": from}
                    ],
                    "body": {"size": 0},
                    "parts": [{
                        "mimeType": content_type,
                        "headers": part_headers,
                        "body": {"data": encode(body)}
                    }]
                }
            }))
            .unwrap()
        };

        assert_eq!(vectors.otp.len(), 22);
        for case in &vectors.otp {
            let msg = build_message(
                &case.from,
                &case.subject,
                &case.content_type,
                case.quoted_printable,
                &case.body,
            );
            assert_eq!(otp(&msg, SINCE), case.expected, "{}", case.name);
        }

        // A truncated Gmail snippet must never win over the full HTML body.
        let truncated_snippet_msg: Message = serde_json::from_value(serde_json::json!({
            "id": "v-trunc",
            "internalDate": "1763700000000",
            "snippet": "VTOP Login Verification Dear VITian, Your One-Time Password jut94h",
            "payload": {
                "mimeType": "text/html",
                "headers": [
                    {"name": "Subject", "value": "VTOP Login Verification"},
                    {"name": "From", "value": VTOP}
                ],
                "body": {"data": encode("<p>Your One-Time Password</p><span>jut94h+J*N</span><p>Expires in 3 minutes</p>")}
            }
        }))
        .unwrap();
        assert_eq!(
            otp(&truncated_snippet_msg, SINCE).as_deref(),
            Some("jut94h+J*N")
        );

        assert_eq!(vectors.gmail_confirm.len(), 10);
        for case in &vectors.gmail_confirm {
            let msg = build_message(
                &case.from,
                &case.subject,
                &case.content_type,
                case.quoted_printable,
                &case.body,
            );
            let expected = case.expected.as_ref().map(|e| GmailConfirm {
                code: e.code.clone(),
                link: e.link.clone(),
                requester: e.requester.clone(),
            });
            assert_eq!(gmail_confirm(&msg, SINCE), expected, "{}", case.name);
        }
    }
}
