//! A few seconds after a microphone opens, how loud it was: logged and sent
//! as telemetry with its format (a stream of only silence is
//! `mic_silence.rs`'s). And speech that keeps arriving quiet: a warning that stays on
//! the bear, the tray and Settings until a sentence comes in loud enough
//! (Windows silenced the notification for an alpha tester, who never saw it).

use std::time::{Duration, Instant};

use serde_json::json;

/// How often the level meter updates.
const METER_EVERY: Duration = Duration::from_millis(100);

use super::{Ui, Worker};
use crate::clock;

/// How long to listen before judging.
const LISTEN: Duration = Duration::from_secs(8);
/// Speech quieter than this (about -42 dBFS) is hard for the ASR, even
/// brought up: the microphone's own hiss comes up with it.
const QUIET: f32 = 0.008;
/// This many quiet sentences in a row earn a warning.
const QUIET_RUN: u8 = 3;
/// What the bear, the tray and Settings say meanwhile.
pub(super) const QUIET_WARNING: &str = "Your microphone is quiet: turn up its input volume in your system's sound settings, or move closer";

/// Quiet sentences in a row; whether the notification went out this run,
/// and whether the warning is showing.
#[derive(Debug, Default)]
pub(super) struct Quiet {
    run: u8,
    notified: bool,
    pub showing: bool,
}

impl Quiet {
    /// Notes a sentence of the user's at `level`; true when the warning
    /// should now show (`Some(true)`) or go (`Some(false)`).
    fn note(&mut self, level: f32) -> Option<bool> {
        if level >= QUIET {
            self.run = 0;
            return std::mem::take(&mut self.showing).then_some(false);
        }
        self.run = self.run.saturating_add(1);
        (self.run >= QUIET_RUN && !std::mem::replace(&mut self.showing, true)).then_some(true)
    }
}

pub(super) struct MicCheck {
    name: String,
    opened: Instant,
    peak: f32,
    /// Every chunk so far was exactly zero (not just very quiet).
    zeros: bool,
    /// Reopened while silent (`mic_silence.rs`) or reconnecting
    /// (`mic_recover.rs`): not sent again.
    reopened: bool,
    /// Whether it's logged where users' logs show it: not each reopen of a
    /// microphone that stays dead or silent.
    logged: bool,
}

impl MicCheck {
    /// Starts measuring `mic`, just opened; `reopened` when it's being
    /// reopened because it sent only silence, or nothing.
    pub fn new(mic: &crate::mic::Mic, reopened: bool, logged: bool) -> Self {
        let name = mic.name();
        if !reopened {
            let format = mic.format();
            crate::telemetry::record("mic", None, || json!({"device": name, "event": "opened", "detail": format, "fell_back": mic.fell_back()}));
        }
        Self { name, opened: clock::now(), peak: 0.0, zeros: true, reopened, logged }
    }

    /// The microphone reopened after it went away delivers audio: its format
    /// and level are sent after all.
    pub fn delivering(&mut self, format: Option<String>, fell_back: bool) {
        let name = &self.name;
        crate::telemetry::record("mic", None, || json!({"device": name, "event": "opened", "detail": format, "fell_back": fell_back}));
        self.reopened = false;
        self.logged = true;
        self.opened = clock::now();
    }
}

impl<U: Ui> Worker<U> {
    /// Notes how loud a chunk was (its RMS), while a check is running.
    pub(super) fn note_level(&mut self, rms: f32) {
        if let Some(check) = self.mic_check.as_mut() {
            check.peak = check.peak.max(rms);
            check.zeros &= rms == 0.0;
        }
    }

    /// On the engine's tick: judge the microphone once it has had time.
    pub(super) fn check_mic_level(&mut self) {
        let Some(check) = self.mic_check.as_ref() else { return };
        if clock::since(check.opened) < LISTEN {
            return;
        }
        let db = 20.0 * check.peak.max(1e-9).log10();
        let zeros = check.zeros;
        if check.logged {
            tracing::info!(device = %check.name, zeros, "microphone level over its first seconds: {db:.0} dBFS");
        } else {
            tracing::debug!(device = %check.name, zeros, "microphone level over its first seconds: {db:.0} dBFS");
        }
        if !check.reopened {
            let (device, db) = (check.name.clone(), db.round());
            crate::telemetry::record("mic", None, || {
                json!({"device": device, "event": "level", "detail": {"peak_dbfs": db, "zeros": zeros}})
            });
        }
        self.mic_check = None;
    }

    /// Notes how loud a sentence of the user's was; after a few quiet ones
    /// in a row, suggests turning the microphone up, until a loud one.
    pub(super) fn note_speech_level(&mut self, level: f32, words: usize) {
        if words == 0 {
            return;
        }
        match self.quiet.note(level) {
            Some(true) => {
                let db = 20.0 * level.max(1e-9).log10();
                tracing::info!("speech keeps arriving quiet ({db:.0} dBFS)");
                if !std::mem::replace(&mut self.quiet.notified, true) {
                    self.notifier.notify(
                        "mic-quiet",
                        "Your microphone is quiet",
                        "Words get missed or misheard. Turn up the microphone's input volume in your system's sound settings, or move closer to it.",
                    );
                }
            }
            Some(false) => tracing::info!("speech arrives loud enough again"),
            None => return,
        }
        self.publish();
    }

    /// The microphone gain to start from: learned for this microphone, or
    /// the manual setting.
    pub(super) fn starting_gain(&self) -> f32 {
        if self.settings.auto_gain {
            self.gains.get(&self.gain_of).copied().unwrap_or(1.0)
        } else {
            10f32.powf(self.settings.mic_gain_db.clamp(0.0, 30.0) / 20.0)
        }
    }

    /// The settings to run with now, and the gain to start from.
    pub(super) fn live_config(&self) -> bd_pipeline::PipelineConfig {
        let mut config = super::pipeline_config(&self.settings, self.starting_gain());
        config.microphone.clone_from(&self.gain_of);
        config
    }

    /// Goes over to the chosen microphone's gain, if it's on another's: each
    /// has its own learned gain. Not while one is still heard on.
    pub(super) fn follow_mic(&mut self) {
        if self.gain_of == self.settings.microphone {
            return;
        }
        self.gain_of.clone_from(&self.settings.microphone);
        if let Some(pipeline) = &self.pipeline {
            pipeline.reconfigure(self.live_config());
        }
        self.gain = self.starting_gain();
        self.quiet = Quiet::default();
    }

    /// The pipeline reports `microphone`'s gain after a sentence; remember
    /// it when it moved. Another may have been chosen since.
    pub(super) fn note_gain(&mut self, gain: f32, microphone: &str) {
        if microphone == self.gain_of {
            self.gain = gain;
            self.ui.gain(gain);
        }
        if !self.settings.auto_gain {
            return;
        }
        let key = microphone.to_string();
        let old = self.gains.get(&key).copied().unwrap_or(1.0);
        if (gain - old).abs() > old * 0.02 {
            self.gains.insert(key, gain);
            self.paths.save_gains(&self.gains);
        }
    }

    /// Feeds the level meter: the loudest chunk, after gain, ten times a second.
    pub(super) fn note_meter(&mut self, rms: f32) {
        self.meter_peak = self.meter_peak.max(rms * self.gain);
        if self.meter_at.elapsed() >= METER_EVERY {
            self.ui.meter(std::mem::take(&mut self.meter_peak));
            self.meter_at = Instant::now();
        }
    }

    /// The Microphone page's test: the mic listens, nothing is typed, and
    /// what's heard is shown there.
    pub(super) fn mic_test(&mut self, on: bool) {
        if on == self.testing {
            return;
        }
        // What it has heard so far is from before this.
        self.hear_waiting();
        self.set_testing(on);
        tracing::info!(on, "microphone test");
        if on {
            self.mark_test();
            if self.settings.voice_wake {
                if self.reconnecting() {
                    self.retry_mic(true);
                } else if !self.standby && self.settings.microphone_on {
                    self.stand_by(false);
                }
            } else if self.listening_since.is_none() && self.pipeline.is_some() {
                self.test_dictation = self.start_or_say();
                if !self.test_dictation {
                    // It isn't listening, so there's no test.
                    self.set_testing(false);
                    self.mark_test();
                    self.publish();
                }
            }
        } else if self.test_dictation {
            // Still the one it started: one that ended meanwhile (the mode
            // was switched, the hotkey pressed) isn't the test's to stop.
            // First, so that all of it is of the test.
            self.stop();
        }
        if !on {
            self.mark_test();
        }
    }

    /// The page shows what the engine says, so that they agree.
    fn set_testing(&mut self, on: bool) {
        self.testing = on;
        self.ui.testing(on);
    }

    /// Tells the pipeline where, in what it's heard, the test starts or ends:
    /// what's said during it isn't typed, whenever it's recognized, and what
    /// was said before or after is.
    fn mark_test(&self) {
        if let Some(pipeline) = &self.pipeline {
            pipeline.set_testing(self.testing);
        }
    }

    /// Takes in the audio that waits to be.
    fn hear_waiting(&mut self) {
        let Some(events) = self.capture.as_ref().map(crate::mic::Mic::events) else { return };
        for event in events.try_iter().take(events.len()) {
            self.on_audio(event);
            if self.capture.is_none() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quiet_warning_shows_after_a_run_and_goes_with_a_loud_sentence() {
        let mut q = Quiet::default();
        assert_eq!(q.note(0.002), None);
        assert_eq!(q.note(0.002), None);
        assert_eq!(q.note(0.002), Some(true));
        assert!(q.showing);
        assert_eq!(q.note(0.002), None, "already showing");
        assert_eq!(q.note(0.05), Some(false));
        assert!(!q.showing);
        assert_eq!(q.note(0.05), None);
        // Quiet again: it shows again (the notification only once a run).
        for _ in 0..2 {
            q.note(0.002);
        }
        assert_eq!(q.note(0.002), Some(true));
    }
}
