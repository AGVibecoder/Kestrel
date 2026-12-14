use std::{io, sync::mpsc, thread, time::Duration};

#[test]
fn periodic_report_never_waits_for_stderr() {
    larp_core::logging::init();
    assert!(tracing::enabled!(tracing::Level::INFO));
    let (progress, events) = mpsc::channel();
    let stderr = io::stderr();
    let stalled = stderr.lock();
    let producer = thread::spawn(move || {
        larp_core::logging::meter_event(|| {
            for n in 0..128 {
                tracing::info!("frame report {n}");
            }
        });
        progress.send("report returned").unwrap();
        tracing::info!("synchronous lifecycle message");
        progress.send("lifecycle returned").unwrap();
    });
    let report = events.recv_timeout(Duration::from_secs(3));
    let control = events.recv_timeout(Duration::from_millis(150));
    drop(stalled);
    producer.join().unwrap();
    assert_eq!(report.unwrap(), "report returned");
    assert_eq!(control, Err(mpsc::RecvTimeoutError::Timeout));
    assert_eq!(events.recv().unwrap(), "lifecycle returned");
}
