//! One tracing setup for every binary.
//!
//! Filter with `LARP_LOG` (falls back to `RUST_LOG`), e.g.
//! `LARP_LOG=larp_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `LARP_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `LARP_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `larp`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,larp=debug"
} else {
    "info"
};

pub fn init() {
    let filter = std::env::var("LARP_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                // Colour codes only for a console: the launcher pipes this
                // output into logs/play.log, where they were a quarter of
                // its bytes and showed as `^[[2m` in pasted reports.
                .with_ansi(io::IsTerminal::is_terminal(&io::stderr()))
                .with_writer(|| LogWriter(METER.get().then(meter_queue).flatten())),
        )
        .try_init();
}

use std::io::{self, Write};
use std::sync::{OnceLock, mpsc};

thread_local! {
    static METER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Only for periodic, disposable counters. Keep prompt, error and lifecycle
/// events synchronous. Format on the producer to retain event timestamps.
pub fn meter_event(f: impl FnOnce()) {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            METER.set(self.0);
        }
    }
    let _restore = Restore(METER.replace(true));
    f();
}

type Queue = mpsc::SyncSender<Vec<u8>>;

fn meter_queue() -> Option<&'static Queue> {
    static QUEUE: OnceLock<Option<Queue>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
            std::thread::Builder::new()
                .name("kestrel-meter".into())
                .spawn(move || {
                    while let Ok(line) = rx.recv() {
                        let _ = io::stderr().write_all(&line);
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

struct LogWriter<'a>(Option<&'a Queue>);
impl Write for LogWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if let Some(tx) = self.0 {
            // Drop this sample under backpressure. Never fall back to a
            // blocking stderr write when the queue is full.
            let _ = tx.try_send(data.to_vec());
            Ok(data.len())
        } else {
            io::stderr().write(data)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.0.is_some() {
            Ok(())
        } else {
            io::stderr().flush()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stalled_sink_does_not_block_meter() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut writer = LogWriter(Some(&tx));
        writer.write_all(b"first").unwrap();
        writer.write_all(b"skip").unwrap();
        writer.flush().unwrap();
        assert_eq!(rx.try_recv().unwrap(), b"first");
        assert!(rx.try_recv().is_err());
        writer.write_all(b"next").unwrap();
        assert_eq!(rx.try_recv().unwrap(), b"next");
    }

    #[test]
    fn other_logs_remain_synchronous() {
        meter_event(|| {
            assert!(METER.get());
            meter_event(|| assert!(METER.get()));
            assert!(METER.get());
        });
        assert!(!METER.get());
    }
}
