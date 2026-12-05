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
    clock_b.advance(100);
    assert_eq!(rt_b.now_ms(), 100);
    assert_eq!(future::block_on(rx_b.recv()), Ok("b-done"));
    future::block_on(task_b);

    drop(rt_b);
}

#[test]
fn simulated_runtime_spawns_zero_threads_and_runs_deterministically() {
    let clock = Arc::new(ManualClock::default());
    let rt = Arc::new(Runtime::simulated(clock.clone()));
    assert_eq!(rt.worker_count(), 0);

    let caller_thread = std::thread::current().id();
    let order = Arc::new(Mutex::new(Vec::new()));

    // Spawn multiple tasks; nothing executes until stepped on the calling thread.
    for id in 0..3_u32 {
        let order = order.clone();
        rt.spawn("fifo", async move {
            assert_eq!(std::thread::current().id(), caller_thread);
            order.lock().unwrap().push(id);
        })
        .detach();
    }
    assert!(order.lock().unwrap().is_empty());

    assert!(rt.step_once());
    assert_eq!(*order.lock().unwrap(), vec![0]);

    let remaining = rt.step_all();
    assert_eq!(remaining, 2);
    assert_eq!(*order.lock().unwrap(), vec![0, 1, 2]);
    assert_eq!(rt.step_all(), 0);
}

#[test]
fn simulated_runtime_advances_timers_and_timeouts_cleanly() {
    let clock = Arc::new(ManualClock::default());
    let rt = Arc::new(Runtime::simulated(clock.clone()));
    assert_eq!(rt.worker_count(), 0);

    let log = Arc::new(Mutex::new(Vec::new()));
    let rt_task = rt.clone();
    let log_task = log.clone();
    rt.spawn("timers", async move {
        log_task.lock().unwrap().push((rt_task.now_ms(), "start"));
        rt_task.sleep(50).await;
        log_task
            .lock()
            .unwrap()
            .push((rt_task.now_ms(), "after-50"));
        let res = rt_task.timeout(100, future::pending::<()>()).await;
        assert_eq!(res, Err(TimedOut));
        log_task
            .lock()
            .unwrap()
            .push((rt_task.now_ms(), "timed-out"));
    })
    .detach();

    // Advance 49 ms: task starts at t=0 and registers its 50 ms sleep, still pending at t=49.
    rt.advance_and_step(49);
    assert_eq!(rt.now_ms(), 49);
    assert_eq!(*log.lock().unwrap(), vec![(0, "start")]);
    assert_eq!(clock.sleepers(), 1);

    // Advance 1 ms: t=50 wakes the sleep and registers the 100 ms timeout (due at t=150).
    rt.advance_and_step(1);
    assert_eq!(rt.now_ms(), 50);
    assert_eq!(*log.lock().unwrap(), vec![(0, "start"), (50, "after-50")]);
    assert_eq!(clock.sleepers(), 1);

    // Advance 99 ms: t=149 still waiting.
    rt.advance_and_step(99);
    assert_eq!(rt.now_ms(), 149);
    assert_eq!(log.lock().unwrap().len(), 2);

    // Advance 1 ms: t=150 fires timeout and finishes the task.
    rt.advance_and_step(1);
    assert_eq!(rt.now_ms(), 150);
    assert_eq!(
        *log.lock().unwrap(),
        vec![(0, "start"), (50, "after-50"), (150, "timed-out")]
    );
    assert_eq!(clock.sleepers(), 0);

    // Pending detached task must not block drop on a simulated runtime either.
    rt.spawn("never", future::pending::<()>()).detach();
    rt.step_all();
    drop(rt);
}

#[test]
fn system_clock_sleep_fires_and_cancellation_cleans_up() {
    let clock = SystemClock(0);
    // Cancelled sleep removes its entry on drop without hanging later sleeps.
    {
        let mut cancelled = clock.sleep(60_000);
        assert!(future::block_on(future::poll_once(&mut cancelled)).is_none());
    }
    // Extreme durations clamp instead of panicking on Instant overflow.
    {
        let mut huge = clock.sleep(u64::MAX);
        assert!(future::block_on(future::poll_once(&mut huge)).is_none());
    }
    let start = Instant::now();
    future::block_on(clock.sleep(15));
    assert!(start.elapsed() >= Duration::from_millis(10));
}
