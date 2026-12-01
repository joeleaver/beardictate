//! Microphones for tests: the devices present on this test's thread, every
//! stream opened on them, and what each stream sends.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use bd_audio::{AudioChunk, AudioError, BackendError, BackendErrorKind, CaptureConfig, CaptureEvent, OpenError, SelectedInput, StreamPolicy};
use crossbeam_channel::{Receiver, Sender, unbounded};

/// A stream opened on a fake microphone.
pub struct FakeMic {
    pub name: String,
    pub fell_back: bool,
    pub events: Receiver<CaptureEvent>,
    pub alive: Arc<AtomicBool>,
    /// As the app sees it: a lost stream is still started.
    pub started: bool,
    policy: StreamPolicy,
    stream: Opened,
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
    running: Arc<AtomicBool>,
    tail: Arc<Mutex<Option<f32>>>,
    /// Whether it answers a stop, as a real one does at once.
    stops: Arc<AtomicBool>,
}

impl Opened {
    /// Started and not stopped, with the app still holding it.
    pub fn running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    /// The device has a chunk the app gets only when it stops the stream.
    pub fn tail(&self, level: f32) {
        *self.tail.lock().unwrap() = Some(level);
    }

    pub fn never_stops(&self) {
        self.stops.store(false, Ordering::Relaxed);
    }

    /// A chunk whose samples are all `level`.
    pub fn send(&self, level: f32) {
        let chunk = AudioChunk { samples: vec![level; 512], rms: level.abs(), offset: 0 };
        let _ = self.tx.send(CaptureEvent::Chunk(chunk));
    }

    fn stop(&self) {
        if !self.running.swap(false, Ordering::Relaxed) || !self.stops.load(Ordering::Relaxed) {
            return;
        }
        if let Some(level) = self.tail.lock().unwrap().take() {
            self.send(level);
        }
        let _ = self.tx.send(CaptureEvent::Stopped { dropped_frames: 0 });
    }

    /// The device goes away, as Windows reports it.
    pub fn lose(&self) {
        self.alive.store(false, Ordering::Relaxed);
        let error = BackendError::with_message(BackendErrorKind::DeviceNotAvailable, "gone (os error -2004287484)");
        let _ = self.tx.send(CaptureEvent::Error(AudioError::DeviceLost(error)));
        self.stop();
    }
}

#[derive(Default)]
struct Devices {
    present: Vec<String>,
    default: Option<String>,
    opens: Vec<Opened>,
    busy: bool,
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

/// Whether another program holds the devices: their streams don't run. As
/// in bd-audio, that fails where the stream is made: opening a microphone
/// that's kept open, starting one that isn't.
pub fn busy(busy: bool) {
    DEVICES.with_borrow_mut(|d| d.get_or_insert_default().busy = busy);
}

/// Whether streams opened from here on fail to start, though they opened
/// (the device went in between).
pub fn fail_starts(fail: bool) {
    DEVICES.with_borrow_mut(|d| d.get_or_insert_default().fail_starts = fail);
}

/// Whether this fake microphone is there; `None` when this test has no fakes.
pub fn is_present(name: &str) -> Option<bool> {
    DEVICES.with_borrow(|d| d.as_ref().map(|d| d.present.iter().any(|p| p == name)))
}

fn in_use() -> AudioError {
    let error = BackendError::with_message(BackendErrorKind::DeviceNotAvailable, "busy (os error -2004287478)");
    AudioError::Backend { context: "starting the stream", source: error }
}

fn not_found(error: AudioError) -> OpenError {
    OpenError { selected: None, error }
}

impl FakeMic {
    pub fn start(&mut self) -> anyhow::Result<()> {
        let (busy, fail) = DEVICES.with_borrow(|d| d.as_ref().map_or((false, false), |d| (d.busy, d.fail_starts)));
        if fail || (busy && self.policy == StreamPolicy::OpenOnStart) {
            return Err(in_use().into());
        }
        self.stream.running.store(true, Ordering::Relaxed);
        self.started = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.started = false;
        self.stream.stop();
    }
}

impl Drop for FakeMic {
    fn drop(&mut self) {
        self.stream.running.store(false, Ordering::Relaxed);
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
pub fn open(config: &CaptureConfig) -> Option<Result<FakeMic, OpenError>> {
    DEVICES.with_borrow_mut(|d| d.as_mut().map(|d| d.open(config)))
}

impl Devices {
    fn open(&mut self, config: &CaptureConfig) -> Result<FakeMic, OpenError> {
        let (device, fell_back) = match &config.device {
            Some(wanted) if self.present.contains(wanted) => (wanted.clone(), false),
            Some(wanted) if !config.fallback_to_default => return Err(not_found(AudioError::DeviceNotFound(wanted.clone()))),
            wanted => (self.default.clone().ok_or_else(|| not_found(AudioError::NoInputDevice))?, wanted.is_some()),
        };
        if self.busy && config.policy == StreamPolicy::KeepOpen {
            return Err(OpenError { selected: Some(SelectedInput { name: device, fell_back }), error: in_use() });
        }
        let (tx, events) = unbounded();
        let alive = Arc::new(AtomicBool::new(true));
        let stream = Opened {
            device: device.clone(),
            fell_back,
            at: crate::clock::now(),
            tx,
            alive: alive.clone(),
            running: Arc::default(),
            tail: Arc::default(),
            stops: Arc::new(AtomicBool::new(true)),
        };
        self.opens.push(stream.clone());
        Ok(FakeMic { name: device, fell_back, events, alive, started: false, policy: config.policy, stream })
    }
}
