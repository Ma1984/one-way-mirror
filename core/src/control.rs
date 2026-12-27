use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// The user stopped the run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cancelled;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Scan,
    Compare,
    Prepare,
    Copy,
    Delete,
    Verify,
}

/// Shared state of a run: controls from the UI and progress counters.
#[derive(Default)]
pub struct Control {
    cancel: AtomicBool,
    pause: AtomicBool,
    pub files_done: AtomicU64,
    pub files_total: AtomicU64,
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
    /// The computer will not fall asleep.
    pub awake: AtomicBool,
    text: Mutex<(Phase, String)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub current: String,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub paused: bool,
    pub awake: bool,
}

impl Control {
    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }
    pub fn set_paused(&self, on: bool) {
        self.pause.store(on, Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    /// Called between blocks of data: waits while paused, reports a stop.
    pub fn checkpoint(&self) -> Result<(), Cancelled> {
        while self.pause.load(Relaxed) && !self.is_cancelled() {
            std::thread::sleep(Duration::from_millis(80));
        }
        if self.is_cancelled() { Err(Cancelled) } else { Ok(()) }
    }

    pub fn begin(&self, phase: Phase, files: u64, bytes: u64) {
        *self.text.lock().unwrap() = (phase, String::new());
        self.files_done.store(0, Relaxed);
        self.bytes_done.store(0, Relaxed);
        self.files_total.store(files, Relaxed);
        self.bytes_total.store(bytes, Relaxed);
    }
    pub fn current(&self, path: &std::path::Path) {
        self.text.lock().unwrap().1 = path.to_string_lossy().into_owned();
    }
    pub fn file_done(&self) {
        self.files_done.fetch_add(1, Relaxed);
    }
    pub fn add_bytes(&self, n: u64) {
        self.bytes_done.fetch_add(n, Relaxed);
    }

    pub fn progress(&self) -> Progress {
        let (phase, current) = self.text.lock().unwrap().clone();
        Progress {
            phase,
            current,
            files_done: self.files_done.load(Relaxed),
            files_total: self.files_total.load(Relaxed),
            bytes_done: self.bytes_done.load(Relaxed),
            bytes_total: self.bytes_total.load(Relaxed),
            paused: self.pause.load(Relaxed),
            awake: self.awake.load(Relaxed),
        }
    }
}
