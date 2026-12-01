//! The microphone, or a WAV file standing in for it.
//!
//! `BD_TEST_WAV=<file>` makes every dictation "hear" that file, played in
//! real time from the start, then silence until stopped. It exists for
//! end-to-end tests in a nested session, where there is no microphone to
//! use (and where recording the room would be wrong).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use bd_audio::{AudioChunk, Capture, CaptureConfig, CaptureEvent, OpenError, SelectedInput, downmix_into, resample_to_16k};
use bd_core::SAMPLE_RATE;
use crossbeam_channel::{Receiver, Sender, unbounded};

pub const TEST_WAV_ENV: &str = "BD_TEST_WAV";

#[cfg(test)]
pub mod fake;

pub enum Mic {
    Device(Box<Capture>),
    #[cfg(test)]
    Fake(fake::FakeMic),
    File(FileMic),
}

/// Why a microphone didn't open, and which one it was, if one was found.
pub struct NotOpened {
    pub error: anyhow::Error,
    pub selected: Option<SelectedInput>,
}

impl From<OpenError> for NotOpened {
    fn from(e: OpenError) -> Self {
        Self { error: e.error.into(), selected: e.selected }
    }
}

impl From<anyhow::Error> for NotOpened {
    fn from(error: anyhow::Error) -> Self {
        Self { error, selected: None }
    }
}

impl Mic {
    pub fn open(config: CaptureConfig) -> Result<Mic, NotOpened> {
        #[cfg(test)]
        if let Some(opened) = fake::open(&config) {
            return Ok(Mic::Fake(opened?));
        }
        if let Some(path) = std::env::var_os(TEST_WAV_ENV) {
            tracing::warn!(path = ?path, "{TEST_WAV_ENV} is set: dictating from a file, not the microphone");
            return Ok(Mic::File(FileMic::open(path.into())?));
        }
        Ok(Mic::Device(Box::new(Capture::open(config)?)))
    }

    pub fn name(&self) -> String {
        match self {
            Mic::Device(c) => c.device_name().to_string(),
            #[cfg(test)]
            Mic::Fake(f) => f.name.clone(),
            Mic::File(f) => f.path.display().to_string(),
        }
    }

    pub fn events(&self) -> Receiver<CaptureEvent> {
        match self {
            Mic::Device(c) => c.events().clone(),
            #[cfg(test)]
            Mic::Fake(f) => f.events.clone(),
            Mic::File(f) => f.events.clone(),
        }
    }

    /// The device's own stream format (rate, channels, sample type), for
    /// telemetry; `None` for a file.
    pub fn format(&self) -> Option<String> {
        match self {
            Mic::Device(c) => {
                let f = c.native_format();
                Some(format!("{} Hz, {} ch, {:?}", f.sample_rate, f.channels, f.sample_format))
            }
            #[cfg(test)]
            Mic::Fake(_) => None,
            Mic::File(_) => None,
        }
    }

    /// The chosen microphone was missing: this is the default input.
    pub fn fell_back(&self) -> bool {
        match self {
            Mic::Device(c) => c.fell_back_to_default(),
            #[cfg(test)]
            Mic::Fake(f) => f.fell_back,
            Mic::File(_) => false,
        }
    }

    /// A real microphone, rather than a file played as one.
    pub fn is_device(&self) -> bool {
        !matches!(self, Mic::File(_))
    }

    pub fn is_alive(&self) -> bool {
        match self {
            Mic::Device(c) => c.is_alive(),
            #[cfg(test)]
            Mic::Fake(f) => f.alive.load(Ordering::Relaxed),
            Mic::File(_) => true,
        }
    }

    /// Started, and not stopped since: a stop ends what it sends with
    /// [`CaptureEvent::Stopped`].
    pub fn is_started(&self) -> bool {
        match self {
            Mic::Device(c) => c.is_started(),
            #[cfg(test)]
            Mic::Fake(f) => f.started,
            Mic::File(f) => f.playing.is_some(),
        }
    }

    pub fn start(&mut self) -> Result<()> {
        match self {
            Mic::Device(c) => Ok(c.start()?),
            #[cfg(test)]
            Mic::Fake(f) => f.start(),
            Mic::File(f) => {
                f.start();
                Ok(())
            }
        }
    }

    pub fn stop(&mut self) -> Result<()> {
        match self {
            Mic::Device(c) => Ok(c.stop()?),
            #[cfg(test)]
            Mic::Fake(f) => {
                f.stop();
                Ok(())
            }
            Mic::File(f) => {
                f.stop();
                Ok(())
            }
        }
    }
}

/// Whether a microphone of this name is there now.
pub fn is_present(name: &str) -> bool {
    #[cfg(test)]
    if let Some(present) = fake::is_present(name) {
        return present;
    }
    bd_audio::list_input_devices().is_ok_and(|all| all.iter().any(|d| d.name == name))
}

pub struct FileMic {
    path: PathBuf,
    samples: Arc<Vec<f32>>,
    tx: Sender<CaptureEvent>,
    events: Receiver<CaptureEvent>,
    playing: Option<Arc<AtomicBool>>,
}

impl FileMic {
    fn open(path: PathBuf) -> Result<FileMic> {
        let mut reader = hound::WavReader::open(&path).with_context(|| format!("opening {}", path.display()))?;
        let spec = reader.spec();
        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
            hound::SampleFormat::Int => {
                let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
                reader.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>()?
            }
        };
        let mut mono = Vec::new();
        downmix_into(&interleaved, usize::from(spec.channels), &mut mono);
        let samples = resample_to_16k(&mono, spec.sample_rate)?;
        let (tx, events) = unbounded();
        Ok(FileMic { path, samples: Arc::new(samples), tx, events, playing: None })
    }

    fn start(&mut self) {
        let playing = Arc::new(AtomicBool::new(true));
        self.playing = Some(playing.clone());
        let (samples, tx) = (self.samples.clone(), self.tx.clone());
        thread::spawn(move || {
            let chunk = SAMPLE_RATE as usize / 10;
            let mut offset = 0usize;
            while playing.load(Ordering::Acquire) {
                let part: Vec<f32> = if offset < samples.len() {
                    samples[offset..(offset + chunk).min(samples.len())].to_vec()
                } else {
                    vec![0.0; chunk]
                };
                let len = part.len();
                let rms = bd_audio::rms(&part);
                let _ = tx.send(CaptureEvent::Chunk(AudioChunk { rms, offset: offset as u64, samples: part }));
                offset += len;
                thread::sleep(Duration::from_millis(100));
            }
            let _ = tx.send(CaptureEvent::Stopped { dropped_frames: 0 });
        });
    }

    fn stop(&mut self) {
        if let Some(p) = self.playing.take() {
            p.store(false, Ordering::Release);
        }
    }
}
