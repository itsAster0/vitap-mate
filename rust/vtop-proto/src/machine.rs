//! Page machines: each page or action is a value that says which request to
//! send next and, fed the response, either asks for another or is done. A
//! driver (reqwest on the server, Android HttpURLConnection/HttpEngine in the app) moves the bytes:
//!
//! ```text
//! let mut step = machine.start();
//! loop {
//!     step = match step {
//!         Step::Send(request) => machine.feed(transport.send(request)?),
//!         Step::Done(result) => break result,
//!     };
//! }
//! ```
//!
//! A machine reports a dead session as [`VtopError::SessionExpired`]; the
//! driver then signs in again and starts a new machine.

use crate::error::{VtopError, VtopResult};
use crate::http::{Request, Response, vtop_outage_error};

/// What a machine wants next.
#[derive(Debug)]
pub enum Step<T> {
    Send(Request),
    Done(VtopResult<T>),
}

/// One page or action, driven to completion by [`Step`]s.
pub trait Machine {
    type Output;
    /// The first step. Called once.
    fn start(&mut self) -> Step<Self::Output>;
    /// The answer to the last [`Step::Send`].
    fn feed(&mut self, response: Response) -> Step<Self::Output>;
    /// The result when the last [`Step::Send`] got no answer; `None`: the driver's own error.
    /// For a write, which VTOP may have acted on all the same.
    fn unanswered(&self) -> Option<Self::Output> {
        None
    }
}

/// A borrowed machine runs the same, so the caller can read its state
/// afterwards.
impl<M: Machine> Machine for &mut M {
    type Output = M::Output;

    fn start(&mut self) -> Step<M::Output> {
        (**self).start()
    }

    fn feed(&mut self, response: Response) -> Step<M::Output> {
        (**self).feed(response)
    }

    fn unanswered(&self) -> Option<M::Output> {
        (**self).unanswered()
    }
}

/// A boxed machine, as [`crate::spec`] builds them.
impl<M: Machine + ?Sized> Machine for Box<M> {
    type Output = M::Output;

    fn start(&mut self) -> Step<M::Output> {
        (**self).start()
    }

    fn feed(&mut self, response: Response) -> Step<M::Output> {
        (**self).feed(response)
    }

    fn unanswered(&self) -> Option<M::Output> {
        (**self).unanswered()
    }
}

/// What a signed-in request needs from the session. `Debug` hides the CSRF
/// token and the registration number.
#[derive(Clone, PartialEq, Eq)]
pub struct Signed {
    /// `https://vtop.vitap.ac.in`, without a trailing slash.
    pub base_url: String,
    pub csrf: String,
    pub registration_number: String,
}

impl Signed {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }
}

impl std::fmt::Debug for Signed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Signed({})", self.base_url)
    }
}

/// One signed-in request whose answer, read by `read` (by default
/// [`signed_page`]), is the result.
pub struct OnePost<T = String> {
    request: Option<Request>,
    read: fn(&Response) -> VtopResult<T>,
}

impl OnePost {
    pub fn new(request: Request) -> Self {
        Self::reading(request, signed_page)
    }
}

impl<T> OnePost<T> {
    pub fn reading(request: Request, read: fn(&Response) -> VtopResult<T>) -> Self {
        Self {
            request: Some(request),
            read,
        }
    }
}

impl<T> Machine for OnePost<T> {
    type Output = T;

    fn start(&mut self) -> Step<T> {
        match self.request.take() {
            Some(request) => Step::Send(request),
            None => Step::Done(Err(VtopError::ConfigurationError(
                "machine started twice".into(),
            ))),
        }
    }

    fn feed(&mut self, response: Response) -> Step<T> {
        Step::Done((self.read)(&response))
    }
}

/// The page of a response to a signed-in request. VTOP being down or slow
/// (502, 503, 504) is [`VtopError::VtopUnavailable`] and leaves the session
/// alone. A bounce to the login page, or a 4xx (how VTOP answers some dead
/// sessions), is [`VtopError::SessionExpired`]. Any other failure status is
/// [`VtopError::VtopServerError`].
pub fn signed_page(response: &Response) -> VtopResult<String> {
    if let Some(error) = vtop_outage_error(response.status) {
        return Err(error);
    }
    if is_login_url(&response.url) || response.redirect().is_some_and(is_login_url) {
        return Err(VtopError::SessionExpired);
    }
    match response.status {
        200..=299 => {
            let html = response.text();
            if let Some(message) = unavailable_menu_message(&html) {
                return Err(VtopError::VtopServerError(message));
            }
            Ok(html)
        }
        400..=499 => Err(VtopError::SessionExpired),
        status => Err(VtopError::VtopServerError(format!(
            "VTOP returned HTTP {status}"
        ))),
    }
}

/// VTOP returns HTTP 200 with a `#msgBox` modal when a menu endpoint moved or
/// was turned off ("This menu is not available at present!!!"). Failing here
/// keeps parsers from overwriting cached data with an empty page.
fn unavailable_menu_message(html: &str) -> Option<String> {
    if !html.contains("msgBoxInfoText") {
        return None;
    }
    let el =
        crate::parser::html::find_first(html, |_, attrs| attrs.eq_attr("id", "msgBoxInfoText"))?;
    let text = crate::parser::word_text(el.inner);
    (!text.is_empty()).then_some(text)
}

/// Whether `url` (absolute or a path) is VTOP's login page.
pub fn is_login_url(url: &str) -> bool {
    let path = url.split_once("://").map_or(url, |(_, rest)| {
        rest.find('/')
            .and_then(|at| rest.get(at..))
            .unwrap_or_default()
    });
    path.to_ascii_lowercase().starts_with("/vtop/login")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(status: u16, url: &str, location: Option<&str>) -> Response {
        Response {
            status,
            headers: location.map_or_default(|to| vec![("Location".into(), to.into())]),
            url: url.into(),
            body: b"<html>page</html>".to_vec(),
        }
    }

    #[test]
    fn signed_page_sorts_answers() {
        let page = "https://vtop.example/vtop/processViewTimeTable";
        assert_eq!(
            signed_page(&answer(200, page, None)).unwrap(),
            "<html>page</html>"
        );
        for expired in [
            answer(200, "https://vtop.example/vtop/login", None),
            answer(302, page, Some("/vtop/login")),
            answer(302, page, Some("https://vtop.example/vtop/login?error")),
            answer(404, page, None),
        ] {
            assert_eq!(
                signed_page(&expired),
                Err(VtopError::SessionExpired),
                "{expired:?}"
            );
        }
        assert!(matches!(
            signed_page(&answer(503, page, None)),
            Err(VtopError::VtopUnavailable(_))
        ));
        assert!(matches!(
            signed_page(&answer(504, page, None)),
            Err(VtopError::VtopUnavailable(_))
        ));
        assert!(matches!(
            signed_page(&answer(500, page, None)),
            Err(VtopError::VtopServerError(_))
        ));
    }

    #[test]
    fn login_urls() {
        assert!(is_login_url("https://vtop.example/vtop/login"));
        assert!(is_login_url("/vtop/login/error"));
        assert!(!is_login_url("https://vtop.example/vtop/content"));
        assert!(!is_login_url("https://login.example/vtop/content"));
    }

    #[test]
    fn signed_page_rejects_unavailable_menu_modal() {
        let response = Response {
            status: 200,
            headers: Vec::new(),
            url: "https://vtop.example/vtop/hostel/StudentGeneralOuting".into(),
            body: br#"<div class="modal" id="msgBox"><div class="modal-body">
                <span id="msgBoxInfoText"> This menu is not available at present!!!</span>
                </div></div>"#
                .to_vec(),
        };
        assert_eq!(
            signed_page(&response),
            Err(VtopError::VtopServerError(
                "This menu is not available at present!!!".into()
            ))
        );
    }

    #[test]
    fn one_post_sends_once_then_reads_the_page() {
        let mut machine = OnePost::new(Request::get("https://vtop.example/vtop/x"));
        assert!(matches!(machine.start(), Step::Send(_)));
        let done = machine.feed(answer(200, "https://vtop.example/vtop/x", None));
        assert!(matches!(done, Step::Done(Ok(ref page)) if page == "<html>page</html>"));
        assert!(matches!(machine.start(), Step::Done(Err(_))));
    }
}
