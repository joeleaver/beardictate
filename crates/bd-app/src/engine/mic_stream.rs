//! The open microphone stream: opening and closing it, and what it has
//! delivered (telemetry, docs/telemetry.md).

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bd_audio::{AudioError, CaptureConfig, CaptureEvent, StreamPolicy};
use serde_json::{Value, json};

use super::{Ui, Worker, mic_check};
use crate::clock;
use crate::mic::{Mic, NotOpened};
use crate::telemetry::ms;

/// What a stream has delivered since it was opened.
#[derive(Debug, Clone)]
pub(super) struct Stream {
    pub device: String,
    /// The chosen microphone was missing: this is the default input.
    pub fell_back: bool,
    pub opened: Instant,
    pub chunks: u64,
    /// From opening to the first chunk.
    pub first_chunk: Option<Duration>,
    /// The last error it reported.
    pub code: Option<String>,
    /// Another microphone was chosen while dictating on this one: closed
    /// when the dictation stops, so the next opens the chosen one.
    close_when_stopped: bool,
}

/// How long a stopped stream's last audio is waited for. It's there within
/// milliseconds.
const STOP_WITHIN: Duration = Duration::from_secs(1);

impl Stream {
    fn new(mic: &Mic) -> Self {
        Self::on(mic.name(), mic.fell_back(), clock::now())
    }

    fn on(device: String, fell_back: bool, opened: Instant) -> Self {
        Self { device, fell_back, opened, chunks: 0, first_chunk: None, code: None, close_when_stopped: false }
    }

    pub fn chunk(&mut self) {
        self.chunks += 1;
        if self.first_chunk.is_none() {
            self.first_chunk = Some(clock::since(self.opened));
        }
    }

    /// The fields telemetry says about a stream.
    pub fn telemetry(&self) -> Value {
        json!({
            "device": self.device,
            "fell_back": self.fell_back,
            "chunks": self.chunks,
            "first_chunk_ms": self.first_chunk.map(ms),
            "stream_ms": ms(clock::since(self.opened)),
            "code": self.code,
        })
    }
}

/// Why a stream didn't open or start, and the stream, if a device was found
/// to open it on (one that didn't open has delivered nothing).
pub(super) type NotStarted = (anyhow::Error, Option<Stream>);

/// The error's code, when it's the microphone's.
pub(super) fn error_code(e: &anyhow::Error) -> Option<String> {
    e.downcast_ref::<AudioError>().map(AudioError::code)
}

impl<U: Ui> Worker<U> {
    /// Opens the chosen microphone if none is open; `fall_back`: or the
    /// default input when it's missing.
    pub(super) fn open_mic(&mut self, fall_back: bool) -> Result<(), NotStarted> {
        if self.capture.as_ref().is_none_or(|c| !c.is_alive()) {
            self.close_mic();
            crate::telemetry::known_microphone(&self.settings.microphone);
            let keep_open = self.settings.keep_mic_open || self.settings.voice_wake;
            let config = CaptureConfig {
                device: Some(self.settings.microphone.clone()).filter(|m| !m.is_empty()),
                fallback_to_default: fall_back,
                policy: if keep_open { StreamPolicy::KeepOpen } else { StreamPolicy::OpenOnStart },
                ..CaptureConfig::default()
            };
            let began = clock::now();
            let capture = Mic::open(config).map_err(|NotOpened { error, selected }| {
                let stream = selected.map(|s| {
                    crate::telemetry::known_microphone(&s.name);
                    Stream::on(s.name, s.fell_back, began)
                });
                (error.context("opening the microphone"), stream)
            })?;
            let silent = self.silence.showing();
            // A microphone can stay dead, or silent, for days, and is
            // reopened all the while: `note_try` logs the tries that matter,
            // and `check_silent` that it's silent.
            let logged = !self.reconnecting() && !(silent && self.standby);
            if !logged {
                tracing::debug!(device = %capture.name(), "microphone open");
            } else {
                let format = capture.format().unwrap_or_default();
                tracing::info!(device = %capture.name(), format, fell_back = capture.fell_back(), "microphone open");
            }
            crate::telemetry::known_microphone(&capture.name());
            let again = silent || self.reconnecting();
            self.mic_check = Some(mic_check::MicCheck::new(&capture, again, logged));
            self.silence.opened();
            self.stream = Some(Stream::new(&capture));
            self.capture = Some(capture);
        }
        Ok(())
    }

    /// Opens and starts the microphone for always listening; audio hasn't
    /// come from it yet.
    pub(super) fn start_stream(&mut self, fall_back: bool) -> Result<(), NotStarted> {
        self.open_mic(fall_back)?;
        if let Err(e) = self.capture.as_mut().expect("opened above").start().context("starting the microphone") {
            let stream = self.close_mic();
            return Err((e, stream));
        }
        self.last_chunk = clock::now();
        Ok(())
    }

    /// Stops the microphone at the end of a dictation and passes on the rest
    /// of what it heard, so that nothing of this dictation is left to come:
    /// the microphone can be closed, or started for the next. An error: it
    /// was lost meanwhile.
    pub(super) fn stop_stream(&mut self) -> Result<(), AudioError> {
        let Some(capture) = self.capture.as_mut().filter(|c| c.is_started()) else { return Ok(()) };
        let events = capture.events();
        if let Err(e) = capture.stop() {
            tracing::warn!("stopping the microphone: {e}");
        }
        let (by, mut lost) = (Instant::now() + STOP_WITHIN, Ok(()));
        loop {
            match events.recv_deadline(by) {
                Ok(CaptureEvent::Stopped { dropped_frames }) => {
                    if dropped_frames > 0 {
                        tracing::warn!(dropped_frames, "audio dropped");
                    }
                    break;
                }
                Ok(CaptureEvent::Error(e @ AudioError::DeviceLost(_))) => {
                    if let Some(stream) = self.stream.as_mut() {
                        stream.code = Some(e.code());
                    }
                    lost = Err(e);
                }
                Ok(event) => self.on_audio(event),
                Err(e) => {
                    // What it still sends would be the next dictation's.
                    tracing::warn!("the microphone didn't stop ({e}): closing it");
                    self.close_mic();
                    return lost;
                }
            }
        }
        if lost.is_err() || self.stream.as_ref().is_some_and(|s| s.close_when_stopped) {
            self.close_mic();
        }
        lost
    }

    /// Dictating by the hotkey, the settings now ask for another stream: the
    /// next dictation opens it. The one now running goes on to its end.
    pub(super) fn replace_mic(&mut self) {
        let started = self.capture.as_ref().is_some_and(Mic::is_started);
        match self.stream.as_mut() {
            Some(stream) if started => {
                tracing::info!("microphone change applies after this dictation");
                stream.close_when_stopped = true;
            }
            _ => {
                self.close_mic();
            }
        }
    }

    /// Closes the microphone, releasing the device (so the desktop stops
    /// showing it in use), and says what the stream delivered. A try at
    /// reconnecting says it with its own event.
    pub(super) fn close_mic(&mut self) -> Option<Stream> {
        self.capture = None;
        self.mic_check = None;
        // Nothing more comes from the one there was.
        self.follow_mic();
        let stream = self.stream.take()?;
        if !self.reconnecting() {
            crate::telemetry::record("mic", None, || json!({"device": stream.device, "event": "closed", "detail": stream.telemetry()}));
        }
        Some(stream)
    }
}
