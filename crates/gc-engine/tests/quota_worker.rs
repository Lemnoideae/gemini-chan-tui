//! Concurrency checks for the quota worker.
use gc_engine::sources::{QuotaFetcher, quota_worker::QuotaWorker};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
struct ControlledFetcher {
    started: Sender<()>,
    results: Receiver<Value>,
}
impl QuotaFetcher for ControlledFetcher {
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        self.started.send(())?;
        Ok(self.results.recv()?)
    }
}
fn wait_done(worker: &QuotaWorker) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while worker.is_refreshing() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!worker.is_refreshing());
}
#[test]
fn worker_should_coalesce_without_blocking_and_stop_callbacks_on_dispose() {
    let (started_tx, started_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let worker = QuotaWorker::new(
        Some(Box::new(ControlledFetcher {
            started: started_tx,
            results: result_rx,
        })),
        false,
        Duration::from_secs(60),
        || 100.0,
    )
    .unwrap();
    assert!(worker.refresh());
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!worker.refresh());
    assert!(worker.is_refreshing());
    assert_eq!(worker.current(100.0).quota, None);
    result_tx
        .send(json!({"available":true,"windows":{}}))
        .unwrap();
    wait_done(&worker);
    assert!(worker.current(100.0).quota.is_some());
    assert_eq!(worker.take_updates(), 1);
    assert!(worker.refresh());
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.dispose();
    assert!(!worker.refresh());
    result_tx
        .send(json!({"available":true,"windows":{"gemini5h":{}}}))
        .unwrap();
    wait_done(&worker);
    assert_eq!(worker.take_updates(), 0);
    assert!(worker.current(100.0).quota.unwrap()["windows"]["gemini5h"].is_object());
}
#[test]
fn absent_waker_should_keep_update_delivery() -> Result<(), Box<dyn std::error::Error>> {
    let (started_tx, started_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let worker = QuotaWorker::new_with_waker(
        Some(Box::new(ControlledFetcher {
            started: started_tx,
            results: result_rx,
        })),
        false,
        Duration::from_mins(1),
        || 100.0,
        None,
    )?;
    assert!(worker.refresh());
    started_rx.recv_timeout(Duration::from_secs(5))?;
    result_tx.send(json!({"available":true,"windows":{}}))?;
    wait_done(&worker);
    assert_eq!(worker.take_updates(), 1);
    Ok(())
}
#[test]
fn waker_should_fire_after_the_update_is_takeable() -> Result<(), Box<dyn std::error::Error>> {
    let (started_tx, started_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let (woken_tx, woken_rx) = mpsc::channel();
    let worker = QuotaWorker::new_with_waker(
        Some(Box::new(ControlledFetcher {
            started: started_tx,
            results: result_rx,
        })),
        false,
        Duration::from_mins(1),
        || 100.0,
        Some(Arc::new(move || {
            let _ = woken_tx.send(());
        })),
    )?;
    assert!(worker.refresh());
    started_rx.recv_timeout(Duration::from_secs(5))?;
    assert!(woken_rx.try_recv().is_err());
    result_tx.send(json!({"available":true,"windows":{}}))?;
    woken_rx.recv_timeout(Duration::from_secs(5))?;
    assert_eq!(worker.take_updates(), 1);
    assert!(worker.current(100.0).quota.is_some());
    // A fetch completing after disposal publishes nothing and must not wake.
    assert!(worker.refresh());
    started_rx.recv_timeout(Duration::from_secs(5))?;
    worker.dispose();
    result_tx.send(json!({"available":true,"windows":{}}))?;
    wait_done(&worker);
    // Dropping the worker ends its thread, which releases the waker and closes the channel.
    drop(worker);
    assert_eq!(
        woken_rx.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    Ok(())
}
#[test]
fn enabled_timer_should_refresh_and_stop_after_dispose() {
    let (started_tx, started_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let worker = QuotaWorker::new(
        Some(Box::new(ControlledFetcher {
            started: started_tx,
            results: result_rx,
        })),
        true,
        Duration::from_millis(30),
        || 0.0,
    )
    .unwrap();
    worker.start();
    worker.start();
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    result_tx.send(json!({"available":false})).unwrap();
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.dispose();
    result_tx.send(json!({"available":false})).unwrap();
    assert!(started_rx.recv_timeout(Duration::from_millis(150)).is_err());
}
