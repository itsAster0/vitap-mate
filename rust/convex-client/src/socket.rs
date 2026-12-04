//! The WebSocket the Convex client runs on: the app opens it (`SocketConvexNetwork` in Kotlin) and Rust is told what
//! happens to it.

use std::sync::Arc;

/// Opens WebSockets (the app's, so they share its network setup).
///
/// The client never calls these while holding its lock, but implementations should still not
/// call the listener synchronously from inside `open`, `send` or `disconnect`: deliver its calls
/// from the socket's own thread (as `SocketConvexNetwork` does).
pub trait ConvexNetwork: Send + Sync {
    /// Starts connecting to `url` and returns at once. Must not call `listener` before
    /// returning.
    fn open(&self, url: String, listener: Arc<dyn ConvexSocketListener>) -> Arc<dyn ConvexSocket>;
}

/// One open (or opening) WebSocket.
pub trait ConvexSocket: Send + Sync {
    /// Queues a text frame; false when the socket is closing or closed. Must not call the
    /// listener synchronously.
    fn send(&self, text: String) -> bool;
    /// Starts closing. Must not call the listener synchronously. (Named `disconnect` rather than
    /// `close` to avoid clashing with host-language `AutoCloseable.close`.)
    fn disconnect(&self);
}

/// What happens to a socket, from the app's socket threads.
pub trait ConvexSocketListener: Send + Sync {
    fn on_open(&self);
    fn on_text(&self, text: String);
    /// The socket closed or failed to open; it gets no more calls.
    fn on_closed(&self, reason: String);
}
