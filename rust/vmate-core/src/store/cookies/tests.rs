use super::*;

/// A shared store in memory that counts its clears.
#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) jar: ResettableJar,
    pub(crate) clears: Mutex<u32>,
}

impl CookiePort for Memory {
    fn cookie(&self, url: String) -> Option<String> {
        self.jar.header_for(&url)
    }
    fn set_cookies(&self, url: String, set_cookies: Vec<String>) {
        self.jar
            .set_cookies(set_cookies.iter().map(String::as_str), &url);
    }
    fn clear(&self) {
        *lock(&self.clears) += 1;
        self.jar.clear();
    }
    fn flush(&self) {}
}

/// A fresh shared store, and the core state that holds it.
pub(crate) fn with_shared() -> (Arc<Memory>, Shared) {
    let memory = Arc::new(Memory::default());
    (memory.clone(), Shared::new(memory))
}

const VTOP: &str = "https://vtop.example.in/vtop/content";

fn test_clock() -> Arc<dyn VtopClock> {
    Arc::new(vtop_client::SystemClock)
}

#[test]
fn only_the_active_session_uses_the_shared_store() {
    let (memory, shared) = with_shared();
    memory
        .jar
        .add_cookie_str("JSESSIONID=web; Path=/vtop", VTOP);

    // A sign-in collects its cookies apart; the store keeps the signed-in session's.
    let signing_in = SessionCookies::new(test_clock());
    signing_in.set_cookies(VTOP, &["JSESSIONID=new; Path=/vtop"]);
    assert_eq!(
        memory.cookie(VTOP.into()).as_deref(),
        Some("JSESSIONID=web")
    );

    // Restored at launch: the store's cookies stay and are this session's.
    let restored = SessionCookies::new(test_clock());
    restored.activate(&shared, false);
    assert!(restored.is_shared());
    assert_eq!(restored.header_for(VTOP).as_deref(), Some("JSESSIONID=web"));
    restored.set_cookies(VTOP, &["SERVERID=s1; Path=/"]);
    assert_eq!(
        memory.cookie(VTOP.into()).as_deref(),
        Some("JSESSIONID=web; SERVERID=s1")
    );

    // The sign-in is installed: its cookies replace the store's, the one before sees none
    // and can no longer clear or overwrite them.
    signing_in.activate(&shared, true);
    assert_eq!(
        memory.cookie(VTOP.into()).as_deref(),
        Some("JSESSIONID=new")
    );
    assert!(!restored.is_shared());
    assert_eq!(restored.header_for(VTOP), None);
    restored.set_cookies(VTOP, &["JSESSIONID=old; Path=/vtop"]);
    restored.clear();
    assert_eq!(
        memory.cookie(VTOP.into()).as_deref(),
        Some("JSESSIONID=new")
    );

    shared.sign_out();
    assert_eq!(memory.cookie(VTOP.into()), None);
    assert!(!signing_in.is_shared());
}

#[test]
fn without_a_shared_store_a_session_keeps_its_own_jar() {
    let cookies = SessionCookies::new(test_clock());
    cookies.activate(&Shared::default(), true);
    cookies.set_cookies(VTOP, &["JSESSIONID=a; Path=/vtop"]);
    assert!(!cookies.is_shared());
    assert_eq!(cookies.header_for(VTOP).as_deref(), Some("JSESSIONID=a"));
}

#[test]
fn activate_drops_place_lock_before_calling_cookie_port() {
    let session_slot: Arc<Mutex<Option<Arc<SessionCookies>>>> = Arc::default();
    struct ReentrantPort(Arc<Mutex<Option<Arc<SessionCookies>>>>);
    impl CookiePort for ReentrantPort {
        fn cookie(&self, _url: String) -> Option<String> {
            None
        }
        fn set_cookies(&self, _url: String, _cookies: Vec<String>) {
            // Re-entering SessionCookies during activate must not deadlock.
            if let Some(session) = self.0.lock().unwrap().as_ref() {
                assert!(session.is_shared());
            }
        }
        fn clear(&self) {}
        fn flush(&self) {}
    }
    let port = Arc::new(ReentrantPort(session_slot.clone()));
    let shared = Shared::new(port);
    let session = SessionCookies::new(test_clock());
    session.set_cookies(VTOP, &["JSESSIONID=reenter; Path=/vtop"]);
    *session_slot.lock().unwrap() = Some(session.clone());
    session.activate(&shared, true);
    assert!(session.is_shared());
}
