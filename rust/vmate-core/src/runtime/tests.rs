use std::sync::atomic::{AtomicBool, Ordering};

use futures_lite::future;

use super::*;

fn manual() -> (Runtime, ManualClock) {
    let clock = ManualClock::default();
    (Runtime::new(Arc::new(clock.clone())), clock)
}

#[test]
fn spawn_runs_detached_from_caller() {
    let (runtime, _) = manual();
    let (tx, rx) = async_channel::bounded(1);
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
    let (tx, rx) = async_channel::bounded(1);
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

#[test]
fn two_runtimes_run_concurrently_and_shut_down_cleanly_on_drop() {
    let (rt_a, clock_a) = manual();
    let (rt_b, clock_b) = manual();

    assert_eq!(rt_a.now_ms(), 0);
    assert_eq!(rt_b.now_ms(), 0);

    let (tx_a, rx_a) = async_channel::bounded(1);
    let (tx_b, rx_b) = async_channel::bounded(1);

    let sleep_a = rt_a.sleep(50);
    let task_a = rt_a.spawn("a", async move {
        sleep_a.await;
        tx_a.send("a-done").await.unwrap();
    });

    let sleep_b = rt_b.sleep(100);
    let task_b = rt_b.spawn("b", async move {
        sleep_b.await;
        tx_b.send("b-done").await.unwrap();
    });

    // Detached never-ending task on rt_a must not hang Runtime::drop.
    rt_a.spawn("a-pending", future::pending::<()>()).detach();

    clock_a.wait_for_sleepers(1);
    clock_b.wait_for_sleepers(1);

    // Advancing clock_a completes rt_a's task while leaving rt_b untouched.
    clock_a.advance(50);
    assert_eq!(rt_a.now_ms(), 50);
    assert_eq!(rt_b.now_ms(), 0);
    assert_eq!(future::block_on(rx_a.recv()), Ok("a-done"));
    future::block_on(task_a);
    assert!(rx_b.try_recv().is_err());

    // Dropping rt_a shuts down and joins its worker cleanly despite the pending detached task.
    drop(rt_a);

    // rt_b remains completely functional after rt_a has been dropped.
    let unblocked = future::block_on(rt_b.unblock(|| 21 + 21));
    assert_eq!(unblocked, 42);

    clock_b.advance(100);
    assert_eq!(rt_b.now_ms(), 100);
    assert_eq!(future::block_on(rx_b.recv()), Ok("b-done"));
    future::block_on(task_b);

    drop(rt_b);
}
