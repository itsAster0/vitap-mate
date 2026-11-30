use std::sync::atomic::{AtomicBool, Ordering};

use smol::future;

use super::*;

fn manual() -> (Runtime, ManualClock) {
    let clock = ManualClock::default();
    (Runtime::new(Arc::new(clock.clone())), clock)
}

#[test]
fn spawn_runs_detached_from_caller() {
    let (runtime, _) = manual();
    let (tx, rx) = smol::channel::bounded(1);
    let mut caller = Box::pin(async {
        runtime
            .spawn("f1", async move { tx.send(7).await.unwrap() })
            .detach();
        future::pending::<()>().await;
    });
    assert!(future::block_on(future::poll_once(&mut caller)).is_none());
    drop(caller);
    assert_eq!(future::block_on(rx.recv()), Ok(7));
}

#[test]
fn dropped_task_stops_before_next_await() {
    let (runtime, clock) = manual();
    let finished = Arc::new(AtomicBool::new(false));
    let (tx, rx) = smol::channel::bounded(1);
    let task = runtime.spawn("f1", {
        let finished = finished.clone();
        let clock = clock.clone();
        async move {
            tx.send(()).await.unwrap();
            clock.sleep(10).await;
            finished.store(true, Ordering::SeqCst);
        }
    });
    future::block_on(rx.recv()).unwrap();
    // Drops the task and waits until it is gone.
    assert_eq!(future::block_on(task.cancel()), None);
    clock.advance(10);
    assert!(!finished.load(Ordering::SeqCst));
}

#[test]
fn timeout_fires_on_manual_clock() {
    let (runtime, clock) = manual();
    let mut timed = Box::pin(runtime.timeout(100, future::pending::<()>()));
    assert!(future::block_on(future::poll_once(&mut timed)).is_none());
    clock.advance(99);
    assert!(future::block_on(future::poll_once(&mut timed)).is_none());
    clock.advance(1);
    assert_eq!(future::block_on(timed), Err(TimedOut));

    let quick = runtime.timeout(100, async { 5 });
    assert_eq!(future::block_on(quick), Ok(5));
}
