//! Microphones for tests: the devices present on this test's thread, every
//! stream opened on them, and what each stream sends.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use bd_audio::{AudioChunk, AudioError, BackendError, BackendErrorKind, CaptureConfig, CaptureEvent};
use crossbeam_channel::{Receiver, Sender, unbounded};

/// A stream opened on a fake microphone.
pub struct FakeMic {
    pub name: String,
    pub fell_back: bool,
    pub events: Receiver<CaptureEvent>,
    pub alive: Arc<AtomicBool>,
}

/// A stream as the test sees it. It can go on sending after the app has
/// replaced it.
#[derive(Clone)]
pub struct Opened {
    pub device: String,
    pub fell_back: bool,
    pub at: Instant,
    tx: Sender<CaptureEvent>,
    alive: Arc<AtomicBool>,
}

impl Opened {
    /// A chunk whose samples are all `level`.
    pub fn send(&self, level: f32) {
        let chunk = AudioChunk { samples: vec![level; 512], rms: level.abs(), offset: 0 };
        let _ = self.tx.send(CaptureEvent::Chunk(chunk));
    }

    /// The stream has stopped, as asked.
    pub fn stopped(&self) {
        let _ = self.tx.send(CaptureEvent::Stopped { dropped_frames: 0 });
    }

    /// The device goes away, as Windows reports it.
    pub fn lose(&self) {
        self.alive.store(false, Ordering::Relaxed);
        let error = BackendError::with_message(BackendErrorKind::DeviceNotAvailable, "gone (os error -2004287484)");
        let _ = self.tx.send(CaptureEvent::Error(AudioError::DeviceLost(error)));
        let _ = self.tx.send(CaptureEvent::Stopped { dropped_frames: 0 });
    }
}

#[derive(Default)]
struct Devices {
    present: Vec<String>,
    default: Option<String>,
    opens: Vec<Opened>,
    fail_starts: bool,
}

thread_local! {
    static DEVICES: RefCell<Option<Devices>> = const { RefCell::new(None) };
}

/// Replaces this thread's microphones: those present, and the default.
pub fn devices(present: &[&str], default: Option<&str>) {
    DEVICES.with_borrow_mut(|d| {
        let d = d.get_or_insert_default();
        d.present = present.iter().map(ToString::to_string).collect();
        d.default = default.map(str::to_string);
    });
}

/// Whether streams opened from here on fail to start.
pub fn fail_starts(fail: bool) {
    DEVICES.with_borrow_mut(|d| d.get_or_insert_default().fail_starts = fail);
}

/// Whether this fake microphone is there; `None` when this test has no fakes.
pub fn is_present(name: &str) -> Option<bool> {
    DEVICES.with_borrow(|d| d.as_ref().map(|d| d.present.iter().any(|p| p == name)))
}

impl FakeMic {
    pub fn start(&self) -> anyhow::Result<()> {
        if DEVICES.with_borrow(|d| d.as_ref().is_some_and(|d| d.fail_starts)) {
            let error = BackendError::with_message(BackendErrorKind::DeviceNotAvailable, "busy (os error -2004287478)");
            return Err(AudioError::Backend { context: "starting the stream", source: error }.into());
        }
        Ok(())
    }
}

/// Every stream opened so far on this thread.
pub fn opens() -> Vec<Opened> {
    DEVICES.with_borrow(|d| d.as_ref().map(|d| d.opens.clone()).unwrap_or_default())
}

/// The last stream opened.
pub fn last() -> Opened {
    opens().pop().expect("a stream was opened")
}

/// Opens a fake microphone as bd-audio's `select_input` picks a real one;
/// `None` when this test has no fakes.
pub fn open(config: &CaptureConfig) -> Option<Result<FakeMic, AudioError>> {
    DEVICES.with_borrow_mut(|d| d.as_mut().map(|d| d.open(config)))
}

impl Devices {
    fn open(&mut self, config: &CaptureConfig) -> Result<FakeMic, AudioError> {
        let (device, fell_back) = match &config.device {
            Some(wanted) if self.present.contains(wanted) => (wanted.clone(), false),
            Some(wanted) if !config.fallback_to_default => return Err(AudioError::DeviceNotFound(wanted.clone())),
            wanted => (self.default.clone().ok_or(AudioError::NoInputDevice)?, wanted.is_some()),
        };
        let (tx, events) = unbounded();
        let alive = Arc::new(AtomicBool::new(true));
        self.opens.push(Opened { device: device.clone(), fell_back, at: crate::clock::now(), tx, alive: alive.clone() });
        Ok(FakeMic { name: device, fell_back, events, alive })
    }
}
