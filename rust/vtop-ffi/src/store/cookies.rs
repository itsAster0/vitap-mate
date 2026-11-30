//! VTOP's cookies in the app's one cookie store: Android's `CookieManager`, which the web view
//! uses too, so both are one VTOP session (no copying). Kotlin implements [`SharedCookies`]
//! over it; vtop-core reads the `Cookie` header from it before each hop and stores each hop's
//! `Set-Cookie` in it, so a redirect's cookies land before the next hop.
//!
//! The store is the core's (the app's one), sessions are not: a sign-in runs on a jar of its own until it is
//! installed (a rejected password leaves the signed-in session alone), and a replaced session
//! sees no cookies at all, so it can neither use nor clear the new one's. Without a shared
//! store set (host tests), every session keeps its own jar. Values are never logged.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tracing::info;
use vtop_core::session::{CookieStore, ResettableJar};

/// The app's cookie store (`CookieManager`). Called off the main thread.
#[uniffi::export(with_foreign)]
pub trait SharedCookies: Send + Sync {
    /// The `Cookie` header for `url`; None without cookies.
    fn cookie(&self, url: String) -> Option<String>;
    /// Stores each `Set-Cookie` value as if `url` had sent it.
    fn set_cookies(&self, url: String, set_cookies: Vec<String>);
    /// Removes VTOP's cookies and saves.
    fn clear(&self);
    /// Saves the cookies to disk now.
    fn flush(&self);
}

/// The core's cookie store (none in host tests: every session keeps its own jar) and the
/// session whose cookies are its.
#[derive(Default)]
pub(crate) struct Shared {
    store: Option<Arc<dyn SharedCookies>>,
    active: Mutex<Weak<SessionCookies>>,
}

impl Shared {
    pub(crate) fn new(store: Arc<dyn SharedCookies>) -> Self {
        info!("cookies: shared");
        Self {
            store: Some(store),
            active: Mutex::default(),
        }
    }

    /// Signed out: no session has the shared store, and its VTOP cookies go.
    pub(crate) fn sign_out(&self) {
        let before = std::mem::take(&mut *lock(&self.active));
        if let Some(before) = before.upgrade() {
            *lock(&before.0) = Place::Gone;
        }
        if let Some(store) = &self.store {
            store.clear();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where one session's cookies are.
enum Place {
    /// Not the app's session (yet): a jar of its own.
    Own(ResettableJar),
    /// The signed-in session: the shared store.
    Shared(Arc<dyn SharedCookies>),
    /// Replaced by another session: none, and nothing is stored.
    Gone,
}

/// One session's cookies; see the module docs.
pub(crate) struct SessionCookies(Mutex<Place>);

impl std::fmt::Debug for SessionCookies {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let place = match &*lock(&self.0) {
            Place::Own(_) => "own",
            Place::Shared(_) => "shared",
            Place::Gone => "gone",
        };
        write!(formatter, "SessionCookies({place})")
    }
}

impl SessionCookies {
    /// A session's cookies before it is installed: a jar of its own.
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Place::Own(ResettableJar::default()))))
    }

    /// Makes this the session in the shared store; the one before sees no cookies from now on.
    /// With `carry`, the store's VTOP cookies are replaced by what this session has collected
    /// (a sign-in, or a `session.json` from before the shared store, migrated once); else the
    /// store's stay (they are this session's, restored at launch). No shared store: nothing.
    pub(crate) fn activate(self: &Arc<Self>, shared: &Shared, carry: bool) {
        let Some(store) = shared.store.clone() else {
            return;
        };
        let before = std::mem::replace(&mut *lock(&shared.active), Arc::downgrade(self));
        if let Some(before) = before.upgrade()
            && !Arc::ptr_eq(&before, self)
        {
            *lock(&before.0) = Place::Gone;
        }
        let mut place = lock(&self.0);
        if let Place::Own(jar) = &*place
            && carry
        {
            let lines = jar.set_cookie_lines();
            store.clear();
            for (url, line) in &lines {
                store.set_cookies(url.clone(), vec![line.clone()]);
            }
            store.flush();
            info!(cookies = lines.len(), "cookies moved to the shared store");
        }
        *place = Place::Shared(store);
    }

    /// Whether these are the shared store's cookies.
    pub(crate) fn is_shared(&self) -> bool {
        matches!(&*lock(&self.0), Place::Shared(_))
    }

    /// Saves the shared store to disk (after a sign-in).
    pub(crate) fn flush(&self) {
        if let Some(store) = self.store() {
            store.flush();
        }
    }

    fn store(&self) -> Option<Arc<dyn SharedCookies>> {
        match &*lock(&self.0) {
            Place::Shared(store) => Some(store.clone()),
            _ => None,
        }
    }
}

impl CookieStore for SessionCookies {
    fn header_for(&self, url: &str) -> Option<String> {
        // The foreign calls run without the lock held.
        if let Some(store) = self.store() {
            return store
                .cookie(url.to_string())
                .filter(|header| !header.is_empty());
        }
        match &*lock(&self.0) {
            Place::Own(jar) => jar.header_for(url),
            _ => None,
        }
    }

    fn set_cookies(&self, url: &str, set_cookies: &[&str]) {
        if let Some(store) = self.store() {
            let lines = set_cookies.iter().map(|line| line.to_string()).collect();
            return store.set_cookies(url.to_string(), lines);
        }
        if let Place::Own(jar) = &*lock(&self.0) {
            CookieStore::set_cookies(jar, url, set_cookies);
        }
    }

    fn clear(&self) {
        if let Some(store) = self.store() {
            return store.clear();
        }
        if let Place::Own(jar) = &*lock(&self.0) {
            jar.clear();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
