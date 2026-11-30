//! The open microphone stream: opening and closing it, and what it has
//! delivered (telemetry, docs/telemetry.md).

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bd_audio::{AudioError, CaptureConfig, StreamPolicy};
use serde_json::{Value, json};

use super::{Ui, Worker, mic_check};
use crate::clock;
use crate::mic::Mic;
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
}

impl Stream {
    fn new(mic: &Mic) -> Self {
        Self { device: mic.name(), fell_back: mic.fell_back(), opened: clock::now(), chunks: 0, first_chunk: None, code: None }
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

/// Why a stream didn't open or start, and the stream if it opened.
pub(super) type NotStarted = (anyhow::Error, Option<Stream>);

/// The error's code, when it's the microphone's.
pub(super) fn error_code(e: &anyhow::Error) -> Option<String> {
    e.downcast_ref::<AudioError>().map(AudioError::code)
}

impl<U: Ui> Worker<U> {
    /// Opens the chosen microphone if none is open; `fall_back`: or the
    /// default input when it's missing.
    pub(super) fn open_mic(&mut self, fall_back: bool) -> Result<()> {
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
            let capture = Mic::open(config).context("opening the microphone")?;
            if self.reconnecting() {
                // `note_try` logs it, and not every time: a microphone can
                // stay dead for days, and the log isn't capped.
                tracing::debug!(device = %capture.name(), "microphone open");
            } else {
                let format = capture.format().unwrap_or_default();
                tracing::info!(device = %capture.name(), format, fell_back = capture.fell_back(), "microphone open");
            }
            crate::telemetry::known_microphone(&capture.name());
            let again = self.silence.showing() || self.reconnecting();
            self.mic_check = Some(mic_check::MicCheck::new(&capture, again));
            self.silence.opened();
            self.stream = Some(Stream::new(&capture));
            self.capture = Some(capture);
        }
        Ok(())
    }

    /// Opens and starts the microphone for always listening; audio hasn't
    /// come from it yet. An error comes with the stream, when it opened but
    /// didn't start.
    pub(super) fn start_stream(&mut self, fall_back: bool) -> Result<(), NotStarted> {
        self.open_mic(fall_back).map_err(|e| (e, None))?;
        if let Err(e) = self.capture.as_mut().expect("opened above").start().context("starting the microphone") {
            let stream = self.close_mic();
            return Err((e, stream));
        }
        self.last_chunk = clock::now();
        Ok(())
    }

    /// Closes the microphone, releasing the device (so the desktop stops
    /// showing it in use), and says what the stream delivered. A try at
    /// reconnecting says it with its own event.
    pub(super) fn close_mic(&mut self) -> Option<Stream> {
        self.capture = None;
        self.mic_check = None;
        let stream = self.stream.take()?;
        if !self.reconnecting() {
            crate::telemetry::record("mic", None, || json!({"device": stream.device, "event": "closed", "detail": stream.telemetry()}));
        }
        Some(stream)
    }
}
