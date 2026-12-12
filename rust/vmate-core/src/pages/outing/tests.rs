use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vtop_client::{SessionState, VtopClient, VtopConfig};

use super::*;
use crate::{Account, Session};

// Write paths, against a stand-in for VTOP: what is sent, how often, and
// that nothing is sent when a check fails.

const HEADERS: &str = "<th>S.No</th><th>Registration Number</th><th>Place Of Visit</th>
<th>Purpose Of Visit</th><th>From Date</th><th>From Time</th><th>To Date</th><th>To Time</th>
<th>Action</th><th>Status</th><th>Download OutPass</th>";

fn general_row(id: &str) -> String {
    format!(
        r#"<tr><td>1</td><td>22BCE0001</td><td>Home</td><td>Holidays</td><td>2026-10-17 00:00:00.0</td>
<td>11:30 AM</td><td>2026-10-21 00:00:00.0</td><td>08:00 PM</td>
<td><button onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'));"
data-bookingId="{id}">x</button></td><td>Waiting</td><td></td></tr>"#
    )
}

fn general_page(rows: &str) -> String {
    format!(
        r#"<form><input type="hidden" id="success" value="" /><input type="hidden" id="jsonBom" value="" />
<input value="22BCE0001" id="regNo" /><input value="MH-2" id="hostelBlock" /><input value="911" id="roomNo" />
<input id="placeOfVisit" maxlength="20" /><input id="purposeOfVisit" maxlength="25" />
<select id="outTimeHr"><option value="06">06</option><option value="22">22</option></select>
<select id="inTimeHr"><option value="06">06</option><option value="20">20</option></select></form>
<table id="BookingRequests"><thead><tr>{HEADERS}</tr></thead><tbody>{rows}</tbody></table>"#
    )
}

fn weekend_page(rows: &str) -> String {
    format!(
        r#"<input type="hidden" id="jsonBom" value="" /><input value="22BCE0001" id="regNo" />
<select id="outPlace"><option value="Vijayawada">Vijayawada</option></select>
<input id="purposeOfVisit" maxlength="20" />
<select id="outTime"><option value="9:30 AM- 3:30PM">9:30 AM- 3:30PM</option></select>
<table id="BookingRequests"><thead><tr><th>S.No</th><th>Registration Number</th><th>Hostel Block</th>
<th>Room Number</th><th>Place Of Visit</th><th>Purpose Of Visit</th><th>Time</th><th>Date</th>
<th>Action</th><th>Status</th><th>Download OutPass</th></tr></thead><tbody>{rows}</tbody></table>"#
    )
}

const WEEKEND_ROW: &str = r#"<tr><td>1</td><td>22BCE0001</td><td>MH-4</td><td>211</td><td>Vijayawada</td>
<td>Movie</td><td>9:30 AM- 3:30PM</td><td>2026-11-08</td>
<td><button onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'));"
data-bookingId="W1">x</button></td><td>Waiting for Approval</td><td></td></tr>"#;

/// Answers VTOP's outing paths with canned pages and counts the requests.
#[derive(Clone, Default)]
struct MockVtop {
    hits: Arc<Mutex<HashMap<String, usize>>>,
    /// Each request's path and body, in order.
    sent: Arc<Mutex<Vec<(String, String)>>>,
}

impl MockVtop {
    fn bodies(&self, path: &str) -> Vec<String> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, body)| body.clone())
            .collect()
    }

    fn hits(&self, prefix: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(_, n)| n)
            .sum()
    }

    async fn start(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mock = self.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mock = mock.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    while let Ok(read) = socket.read(&mut buffer).await {
                        if read == 0 {
                            return;
                        }
                        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                        let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                        *mock.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
                        let body = request.split_once("\r\n\r\n").map_or("", |(_, b)| b);
                        mock.sent
                            .lock()
                            .unwrap()
                            .push((path.clone(), body.to_string()));
                        let (status, body) = respond(&path);
                        let kind = if body.starts_with("%PDF") {
                            "application/pdf"
                        } else {
                            "text/html"
                        };
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        if socket.write_all(response.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        format!("http://{address}")
    }
}

fn respond(path: &str) -> (&'static str, String) {
    let ok = "200 OK";
    match path {
        "/vtop/hostel/StudentGeneralOuting" => (ok, general_page(&general_row("L1"))),
        // The list VTOP sends back with the new request in it.
        "/vtop/hostel/saveGeneralOutingForm" => (
            ok,
            general_page(&format!("{}{}", general_row("L7"), general_row("L1"))),
        ),
        "/vtop/hostel/StudentVacationRequest" => (ok, general_page(&general_row("V1"))),
        "/vtop/hostel/saveVacationForm" => (
            ok,
            general_page(&format!("{}{}", general_row("V7"), general_row("V1"))),
        ),
        "/vtop/hostel/deleteVacationInfo" => (ok, general_page("")),
        "/vtop/hostel/StudentWeekendOuting" => (ok, weekend_page(WEEKEND_ROW)),
        "/vtop/hostel/deleteBookingInfo" => (ok, weekend_page("")),
        "/vtop/hostel/deleteGeneralOutingInfo" => ("503 Service Unavailable", String::new()),
        p if p.starts_with("/vtop/hostel/downloadOutingForm/W9") => (ok, "%PDF-1.4 pass".into()),
        p if p.starts_with("/vtop/hostel/downloadLeavePass/L9") => (ok, "%PDF-1.4 pass".into()),
        _ => (ok, "<html>login</html>".into()),
    }
}

async fn core_on(mock: &MockVtop, name: &str) -> (Core, PathBuf) {
    let base = mock.start().await;
    let dir = std::env::temp_dir().join(format!("vmate-core-outing-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let client = VtopClient::builder()
        .config(VtopConfig {
            base_url: base,
            ..VtopConfig::default()
        })
        .with_session(&SessionState {
            cookies: "JSESSIONID=abc".into(),
            csrf_token: Some("csrf-1".into()),
            registration_number: Some("22BCE0001".into()),
            otp_issued_at: None,
            logged_in_at: None,
        })
        .unwrap();
    let session = Session::for_test(
        client,
        Account {
            username: "22BCE0001".into(),
            password: "pw".into(),
            registration_number: None,
        },
    );
    let core = Core::for_test(&dir);
    core.install(session);
    (core, dir)
}

#[tokio::test]
async fn a_general_application_is_checked_then_sent_once() {
    let mock = MockVtop::default();
    let (core, dir) = core_on(&mock, "general").await;
    let fetched = core.fetch_general_outing("f".into()).await.unwrap();
    assert_eq!(fetched.requests.len(), 1);
    assert_eq!(
        core.cached_general_outing("f".into()).unwrap().requests,
        fetched.requests
    );

    let (today, _) = core.ist_now();
    let form = |place: &str| GeneralOutingForm {
        place: place.into(),
        purpose: "Visit".into(),
        leaving: OutingMoment {
            day: today + 2,
            minute: 360,
        },
        returning: OutingMoment {
            day: today + 2,
            minute: 20 * 60,
        },
    };
    // The saved form's rules refuse it: nothing reaches VTOP.
    let refused = core.apply_general_outing("f".into(), form("  ")).await;
    assert_eq!(
        refused,
        Err(CoreError::Other {
            reason: "Add where you're going".into()
        })
    );
    assert_eq!(mock.hits("/vtop/hostel/saveGeneralOutingForm"), 0);

    let sent = core
        .apply_general_outing("f".into(), form("Guntur"))
        .await
        .unwrap();
    assert!(sent.done, "{}", sent.message);
    assert_eq!(mock.hits("/vtop/hostel/saveGeneralOutingForm"), 1);

    // A cancel VTOP fails is not sent again, and isn't called done or undone.
    let failed = core
        .cancel_outing("f".into(), OutingKind::General, "L1".into())
        .await
        .unwrap();
    assert!(!failed.done);
    assert!(failed.message.contains("Check your requests list"));
    assert_eq!(mock.hits("/vtop/hostel/deleteGeneralOutingInfo"), 1);
    // The general list is opened without `verifyMenu`, which VTOP now refuses.
    let lists = mock.bodies("/vtop/hostel/StudentGeneralOuting");
    assert!(!lists.is_empty());
    for body in lists {
        assert!(!body.contains("verifyMenu"), "{body}");
        assert!(
            body.starts_with("authorizedID=22BCE0001&_csrf=csrf-1&x="),
            "{body}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_vacation_is_fetched_applied_cancelled_and_passed() {
    let mock = MockVtop::default();
    let (core, dir) = core_on(&mock, "vacation").await;
    let fetched = core.fetch_vacation_outing("f".into()).await.unwrap();
    assert_eq!(fetched.rules.kind, OutingKind::Vacation);
    assert_eq!(fetched.rules.max_days_away, 30);
    assert_eq!(fetched.requests[0].kind, OutingKind::Vacation);
    assert_eq!(
        core.cached_vacation_outing("f".into()).unwrap().requests,
        fetched.requests
    );
    // The general outing's copy is not touched.
    assert_eq!(core.cached_general_outing("f".into()), None);

    let (today, _) = core.ist_now();
    let trip = |back: i32| GeneralOutingForm {
        place: "Home".into(),
        purpose: "Vacation".into(),
        leaving: OutingMoment {
            day: today + 1,
            minute: 360,
        },
        returning: OutingMoment {
            day: today + 1 + back,
            minute: 20 * 60,
        },
    };
    // Over 30 days counting both ends is refused before sending.
    let refused = core.apply_vacation_outing("f".into(), trip(30)).await;
    assert!(
        matches!(refused, Err(CoreError::Other { .. })),
        "{refused:?}"
    );
    assert_eq!(mock.hits("/vtop/hostel/saveVacationForm"), 0);
    let sent = core
        .apply_vacation_outing("f".into(), trip(29))
        .await
        .unwrap();
    assert!(sent.done, "{}", sent.message);
    assert_eq!(mock.hits("/vtop/hostel/saveVacationForm"), 1);
    assert_eq!(mock.hits("/vtop/hostel/saveGeneralOutingForm"), 0);

    let cancelled = core
        .cancel_outing("f".into(), OutingKind::Vacation, "V1".into())
        .await
        .unwrap();
    assert!(cancelled.done, "{}", cancelled.message);
    let deletes = mock.bodies("/vtop/hostel/deleteVacationInfo");
    assert_eq!(deletes.len(), 1);
    assert!(deletes[0].starts_with("_csrf=csrf-1&LeaveId=V1&authorizedID=22BCE0001&x="));

    for body in mock.bodies("/vtop/hostel/StudentVacationRequest") {
        assert!(!body.contains("verifyMenu"), "{body}");
        assert!(
            body.starts_with("authorizedID=22BCE0001&_csrf=csrf-1&x="),
            "{body}"
        );
    }

    let link = core
        .outing_pass_link("f".into(), OutingKind::Vacation, "L9".into())
        .await
        .unwrap();
    assert!(link.url.contains("/vtop/hostel/downloadLeavePass/L9?"));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn weekend_cancel_and_pass() {
    let mock = MockVtop::default();
    let (core, dir) = core_on(&mock, "weekend").await;

    // Only a request VTOP lists as cancellable is cancelled.
    let unknown = core
        .cancel_outing("f".into(), OutingKind::Weekend, "W2".into())
        .await;
    assert!(unknown.is_err());
    assert_eq!(mock.hits("/vtop/hostel/deleteBookingInfo"), 0);
    let gone = core
        .cancel_outing("f".into(), OutingKind::Weekend, "W1".into())
        .await
        .unwrap();
    assert!(gone.done, "{}", gone.message);
    assert_eq!(mock.hits("/vtop/hostel/deleteBookingInfo"), 1);
    let bad_id = core
        .cancel_outing("f".into(), OutingKind::Weekend, "../x".into())
        .await;
    assert!(bad_id.is_err());

    // A weekend application for a day the saved form doesn't offer is refused before sending.
    core.fetch_weekend_outing("f".into()).await.unwrap();
    let (today, _) = core.ist_now();
    let refused = core
        .apply_weekend_outing(
            "f".into(),
            WeekendOutingForm {
                place: "Vijayawada".into(),
                purpose: "Movie".into(),
                day: today,
                slot: "9:30 AM- 3:30PM".into(),
                contact: "9876543210".into(),
            },
        )
        .await;
    assert!(matches!(refused, Err(CoreError::Other { .. })));
    assert_eq!(mock.hits("/vtop/hostel/saveOutingForm"), 0);

    // The pass is a link for DownloadManager, under the app's name for it.
    let link = core
        .outing_pass_link("f".into(), OutingKind::Weekend, "W9".into())
        .await
        .unwrap();
    assert!(
        link.url.contains("/vtop/hostel/downloadOutingForm/W9?") && link.url.contains("_csrf=")
    );
    assert!(!link.cookie.is_empty());
    assert_eq!(
        (link.name.as_str(), link.mime.as_deref()),
        ("Outing pass W9.pdf", Some("application/pdf"))
    );

    // Signing out drops the cached lists.
    core.sign_out_here("f");
    assert!(!dir.join(PAGES).exists());
    let _ = fs::remove_dir_all(&dir);
}
