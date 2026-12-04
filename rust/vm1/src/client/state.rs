//! Client state persistence: the saved sessions (`session.N`, each exclusively
//! locked for one run), the device key (`device.key`), DNS cache (`gateway.addr`)
//! and per-network link profiles (`link-<network>`).
//!
//! All storage goes through [`StateStore`] so `vm1` itself touches no filesystem
//! and the app owns atomic writes in one place.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use super::{WireError, io as wire_io};
use crate::frame::RESET_TOKEN;
use crate::{hex, unhex};

const SLOTS: usize = 4;

/// Exclusive lock on one saved session slot (`session.N`), released on drop.
pub trait SessionSlot: Send {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>>;
    /// Durable before it returns: counter reservation depends on it.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
}

/// Persistence for the client's device key, DNS cache, link profiles and locked session slots.
pub trait StateStore: Send + Sync {
    type Slot: SessionSlot;

    fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    fn save(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
    /// Claims the first free session slot (`0..slots`); `None` when all are busy.
    fn claim_slot(&self, slots: usize) -> Option<Self::Slot>;
}

/// In-memory [`StateStore`] for tests and ephemeral clients.
#[derive(Clone, Default)]
pub struct MemoryStore {
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    locks: Arc<Mutex<BTreeSet<usize>>>,
}

pub struct MemorySlot {
    index: usize,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    locks: Arc<Mutex<BTreeSet<usize>>>,
}

impl Drop for MemorySlot {
    fn drop(&mut self) {
        self.locks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.index);
    }
}

impl SessionSlot for MemorySlot {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&format!("session.{}", self.index))
            .cloned())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(format!("session.{}", self.index), bytes.to_vec());
        Ok(())
    }
}

impl StateStore for MemoryStore {
    type Slot = MemorySlot;

    fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(self
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned())
    }

    fn save(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn claim_slot(&self, slots: usize) -> Option<Self::Slot> {
        let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
        let index = (0..slots).find(|i| !locks.contains(i))?;
        locks.insert(index);
        Some(MemorySlot {
            index,
            files: Arc::clone(&self.files),
            locks: Arc::clone(&self.locks),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Saved {
    pub(super) sid: u32,
    pub(super) send: [u8; 32],
    pub(super) recv: [u8; 32],
    pub(super) next_ctr: u32,
    pub(super) port: usize,
    pub(super) created_ms: u64,
    /// The gateway's proof for a reset of this session.
    pub(super) reset: [u8; RESET_TOKEN],
    /// The gateway key the session was made with: a session for another
    /// gateway, or from before its key changed, is not used.
    pub(super) gateway: [u8; 32],
}

impl Saved {
    fn parse(text: &str) -> Option<Self> {
        let f: Vec<&str> = text.split_whitespace().collect();
        let [sid, send, recv, next, port, created, reset, gateway] = f[..] else {
            return None; // also a session saved by an older version: hand-shake again
        };
        Some(Self {
            sid: sid.parse().ok()?,
            send: unhex(send)?.try_into().ok()?,
            recv: unhex(recv)?.try_into().ok()?,
            next_ctr: next.parse().ok()?,
            port: port.parse().ok()?,
            created_ms: created.parse().ok()?,
            reset: unhex(reset)?.try_into().ok()?,
            gateway: unhex(gateway)?.try_into().ok()?,
        })
    }

    fn format(&self) -> String {
        format!(
            "{} {} {} {} {} {} {} {}\n",
            self.sid,
            hex(&self.send),
            hex(&self.recv),
            self.next_ctr,
            self.port,
            self.created_ms,
            hex(&self.reset),
            hex(&self.gateway)
        )
    }
}

/// A session slot this run holds the lock on.
pub(super) struct Slot<L: SessionSlot> {
    inner: L,
}

impl<L: SessionSlot> Slot<L> {
    /// The first free slot; None when all are busy (the run then does a
    /// handshake and keeps nothing).
    pub(super) fn claim<S: StateStore<Slot = L>>(store: &S) -> Option<Self> {
        store.claim_slot(SLOTS).map(|inner| Self { inner })
    }

    pub(super) fn read(&mut self) -> Option<Saved> {
        let bytes = self.inner.read().ok()??;
        let text = String::from_utf8(bytes).ok()?;
        Saved::parse(&text)
    }

    /// Durable before it returns: the counter reservation depends on it.
    pub(super) fn write(&mut self, saved: &Saved) -> bool {
        self.inner.write(saved.format().as_bytes()).is_ok()
    }
}

pub(super) fn load_text(store: &impl StateStore, name: &str) -> Option<String> {
    let bytes = store.load(name).ok()??;
    String::from_utf8(bytes).ok()
}

pub(super) fn device_key(store: &impl StateStore) -> Result<[u8; 32], WireError> {
    if let Some(key) = load_text(store, "device.key")
        .and_then(|t| unhex(&t))
        .and_then(|k| k.try_into().ok())
    {
        return Ok(key);
    }
    let (private, _) = crate::try_generate_keypair()
        .ok_or_else(|| WireError::Io("no random source for the device key".into()))?;
    store
        .save("device.key", hex(&private).as_bytes())
        .map_err(wire_io)?;
    Ok(private)
}
