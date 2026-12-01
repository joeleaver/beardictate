//! Always listening: getting the microphone back by itself when it goes
//! away.
//!
//! A Windows tester's USB microphone was invalidated by Windows once or
//! twice a day (WASAPI `AUDCLNT_E_DEVICE_INVALIDATED`), usually after a
//! while unused. The app turned the microphone off in the settings and
//! waited for the menu; the hotkey and the bear only said "the microphone
//! is off" in a notification Windows didn't show, so it looked dead until
//! the tester found the switch in Settings (2026-10-26 to 11-09 telemetry).
//! Now it keeps reopening the microphone until it's back, and says so on
//! the bear, the tray and Settings meanwhile. Only the menu (or Settings)
//! turns the microphone off.
//!
//! A stream that stops delivering audio without an error counts as gone too
//! (cpal waits for WASAPI's audio without a timeout, so it can't say so).
//!
//! **Open isn't back.** A device can open and deliver nothing (2026-11-29: a
//! USB microphone did for 23 minutes, then Windows invalidated it; counting
//! each open as back, the app reopened it every 8 s and showed itself awake
//! while deaf). One episode lasts from the loss until the first chunk of a
//! reopened stream: until then `recover` stays, `standby` is off, and the
//! stream is only a try. A chunk of silence is a chunk: `mic_silence.rs`
//! takes a silent microphone from there.
//!
//! **The chosen microphone first.** Lost, it's often missing for a moment as
//! Windows sets it up again. Opening the default input then means losing it
//! too, as it changes when the microphone returns. So a missing choice is
//! looked for for [`WAIT_FOR_CHOSEN`] before the default is opened.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use bd_audio::AudioError;
use serde_json::json;

use super::mic_stream::{Stream, error_code};
use super::{Ui, Worker};
use crate::clock;

/// What the tray and Settings say while it's reconnecting.
pub(super) const RECONNECTING: &str = "The microphone stopped working: reconnecting\u{2026}";

/// Back this soon, it carries on as it was (awake stays awake); later, it
/// comes back asleep, as the room may have moved on.
const RESUME_AWAKE_WITHIN: Duration = Duration::from_secs(60);

/// A running stream delivers a chunk every few tens of milliseconds, silent
/// or not; this long without one, it has stopped.
const STALLED_AFTER: Duration = Duration::from_secs(6);

/// How long a chosen microphone that's missing is looked for, every tick,
/// before the default input is opened instead.
const WAIT_FOR_CHOSEN: Duration = Duration::from_secs(6);

/// The hotkey leaves a stream opened this recently to deliver its first
/// chunk, rather than reopening it.
const JUST_OPENED: Duration = Duration::from_secs(2);

/// The next try after `failures` failed ones: at once (the next tick), then
/// backing off to every 15 seconds for as long as it takes.
fn retry_delay(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 => 0,
        1 => 2,
        2 => 5,
        3 => 10,
        _ => 15,
    })
}

/// Whether the `n`th try of an episode is sent: the first 20, then every
/// 20th (one that came out as none did before always is).
fn sent(n: u32) -> bool {
    n <= 20 || n.is_multiple_of(20)
}

/// What made an episode begin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Why {
    /// The stream reported that the device is gone.
    Lost,
    /// No chunk came for [`STALLED_AFTER`].
    Stalled,
    /// It didn't open when the microphone was turned on.
    OpenFailed,
    /// A reopen of a silent microphone failed.
    Silent,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Why::Lost => "lost",
            Why::Stalled => "stalled",
            Why::OpenFailed => "open_failed",
            Why::Silent => "silent",
        }
    }
}

/// One episode: from the microphone going until audio comes again.
#[derive(Debug)]
pub(super) struct Recover {
    /// Counts the run's episodes, from 1.
    id: u32,
    since: Instant,
    /// When to try next. Not while a try's stream is open.
    next: Instant,
    tries: u32,
    /// Failed tries, for the backoff (looking for a chosen microphone that's
    /// missing isn't one).
    failures: u32,
    /// Whether it was awake when the microphone went.
    awake: bool,
    /// The pipeline was suspended then, and knows for certain: what woke it,
    /// or sent it to sleep, may be unread.
    suspended: bool,
    /// The hotkey asked for the try now open: wake when audio comes.
    wake_asked: bool,
    why: Why,
    /// Look for the chosen microphone before the default input. Not when
    /// the microphone is first turned on: the default does at once.
    chosen_first: bool,
    /// Since when the chosen microphone has been missing.
    missing_since: Option<Instant>,
    /// How its tries have come out (result, code and device).
    outcomes: BTreeSet<(&'static str, Option<String>, Option<String>)>,
}

impl Recover {
    fn new(id: u32, awake: bool, why: Why) -> Self {
        let now = clock::now();
        Self {
            id,
            since: now,
            next: now,
            tries: 0,
            failures: 0,
            awake,
            suspended: false,
            wake_asked: false,
            why,
            chosen_first: why != Why::OpenFailed,
            missing_since: None,
            outcomes: BTreeSet::new(),
        }
    }

    fn may_fall_back(&self) -> bool {
        !self.chosen_first || self.missing_since.is_some_and(|since| clock::since(since) >= WAIT_FOR_CHOSEN)
    }

    #[cfg(test)]
    pub fn tried(&self) -> u32 {
        self.tries
    }

    fn failed(&mut self) {
        self.failures += 1;
        self.next = clock::now() + retry_delay(self.failures);
    }

    /// Logs and sends how a try came out: `stream`, if a device was found to
    /// open; `error`, if it didn't open or start.
    fn note_try(&mut self, result: &'static str, stream: Option<&Stream>, error: Option<&anyhow::Error>) {
        let code = error.and_then(error_code).or_else(|| stream.and_then(|s| s.code.clone()));
        let outcome = (result, code.clone(), stream.map(|s| s.device.clone()));
        let first = self.outcomes.insert(outcome);
        if !first && !sent(self.tries) {
            return;
        }
        let (device, fell_back) = named(stream);
        tracing::info!(episode = self.id, attempt = self.tries, result, code, device, fell_back, "reopening the microphone");
        crate::telemetry::record("state", None, || {
            let mut data = stream.map_or_else(|| json!({}), Stream::telemetry);
            data["code"] = json!(code);
            data["state"] = json!("mic_reopen");
            data["episode"] = json!(self.id);
            data["try"] = json!(self.tries);
            data["result"] = json!(result);
            data["error"] = json!(error.map(|e| format!("{e:#}")));
            data
        });
    }
}

/// A stream's device, and whether it's the default instead of the chosen
/// one, for the log.
fn named(stream: Option<&Stream>) -> (Option<&str>, Option<bool>) {
    (stream.map(|s| s.device.as_str()), stream.map(|s| s.fell_back))
}

impl<U: Ui> Worker<U> {
    /// The microphone went away while always listening: forget the stream
    /// and keep trying to open it again. During an episode, the stream
    /// being tried went.
    pub(super) fn lose_mic(&mut self, why: Why) {
        if self.reconnecting() {
            return self.try_lost(why);
        }
        let awake = self.is_awake();
        self.lose_mic_as(why, awake, None, None);
    }

    /// Starts an episode, coming back awake (if soon) when `awake`. With no
    /// stream open, `stream` is the one that went, or that didn't open;
    /// `code`: why a stream didn't open or start.
    pub(super) fn lose_mic_as(&mut self, why: Why, awake: bool, stream: Option<Stream>, code: Option<String>) {
        // What was said before it went is still typed. Ended first: a
        // `Slept` before the session's end was said, or asked for, before.
        self.end_session();
        if let Some(pipeline) = &self.pipeline {
            pipeline.suspend();
        }
        (self.asked, self.resuming) = (None, false);
        self.standby = false;
        // The episode knows it was awake, and for how long that counts.
        self.wake_after_load(false);
        self.listening_since = None;
        self.episodes += 1;
        // Before closing the stream, as the episode says what it delivered.
        self.recover = Some(Recover { suspended: self.pipeline.is_some(), ..Recover::new(self.episodes, awake, why) });
        let stream = self.close_mic().or(stream);
        tracing::warn!(episode = self.episodes, why = why.name(), awake, "microphone gone: reconnecting");
        crate::telemetry::record("state", None, || {
            let mut data = stream.as_ref().map_or_else(|| json!({}), Stream::telemetry);
            data["state"] = json!("mic_reconnecting");
            data["episode"] = json!(self.episodes);
            data["why"] = json!(why.name());
            if code.is_some() {
                data["code"] = json!(code);
            }
            data
        });
        self.publish();
    }

    /// The stream being tried went before its first chunk: the episode goes
    /// on.
    fn try_lost(&mut self, why: Why) {
        let wake_asked = self.recover.as_mut().is_some_and(|r| std::mem::take(&mut r.wake_asked));
        self.end_try(why.name());
        let Some(r) = self.recover.as_mut() else { return };
        if why == Why::Lost {
            // Windows may be setting the devices up again: the chosen one
            // may be missing for a moment.
            r.chosen_first = true;
            r.missing_since = None;
        }
        r.failed();
        if wake_asked {
            self.notify_not_back();
        }
    }

    /// Closes the stream being tried, if one is open, and says how it went.
    /// What the hotkey asked of it goes with it.
    fn end_try(&mut self, result: &'static str) {
        let stream = self.close_mic();
        if let (Some(r), Some(stream)) = (self.recover.as_mut(), stream) {
            r.note_try(result, Some(&stream), None);
            r.wake_asked = false;
        }
    }

    /// On the engine's tick (and when the hotkey or the bear asks): tries
    /// the microphone again when it's time, or `now`. It's back when audio
    /// comes ([`Self::audio_arrived`]).
    pub(super) fn retry_mic(&mut self, now: bool) {
        if !self.reconnecting() {
            return;
        }
        if !self.wants_standby() {
            self.stop_reconnecting();
            return self.publish();
        }
        if self.pipeline.is_none() || self.loading.is_some() {
            return;
        }
        if let Some(stream) = &self.stream {
            if !now || clock::since(stream.opened) < JUST_OPENED {
                return;
            }
            self.end_try("replaced");
        }
        let Some(r) = self.recover.as_mut() else { return };
        if !now && clock::now() < r.next {
            return;
        }
        r.tries += 1;
        let fall_back = r.may_fall_back();
        let opened = self.start_stream(fall_back);
        // It didn't work, but it's there: not missing any more.
        let chosen = &self.settings.microphone;
        let there = opened.is_err() && !chosen.is_empty() && crate::mic::is_present(chosen);
        let found = self.stream.as_ref().is_some_and(|s| !s.fell_back);
        let Some(r) = self.recover.as_mut() else { return };
        match opened {
            Ok(()) if found => r.missing_since = None,
            Ok(()) => {}
            Err((e, stream)) => {
                if r.tries == 1 {
                    tracing::warn!("reopening the microphone: {e:#}");
                }
                if matches!(e.downcast_ref::<AudioError>(), Some(AudioError::DeviceNotFound(_))) {
                    r.missing_since.get_or_insert_with(clock::now);
                    r.next = clock::now();
                } else {
                    if there {
                        r.missing_since = None;
                    }
                    r.failed();
                }
                r.note_try("failed", stream.as_ref(), Some(&e));
            }
        }
    }

    /// A chunk arrived from the stream being tried: the microphone is back.
    pub(super) fn audio_arrived(&mut self) {
        let Some(mut r) = self.recover.take() else { return };
        let away = clock::since(r.since);
        let soon = away <= RESUME_AWAKE_WITHIN;
        let wake = r.wake_asked || (r.awake && soon);
        let (device, fell_back) = named(self.stream.as_ref());
        tracing::info!(episode = r.id, tries = r.tries, away_s = away.as_secs(), wake, device, fell_back, "microphone back");
        r.note_try("back", self.stream.as_ref(), None);
        crate::telemetry::record("state", None, || {
            let mut data = self.stream.as_ref().map_or_else(|| json!({}), Stream::telemetry);
            for (key, value) in [
                ("state", json!("mic_back")),
                ("episode", json!(r.id)),
                ("why", json!(r.why.name())),
                ("tries", json!(r.tries)),
                ("away_ms", json!(crate::telemetry::ms(away))),
            ] {
                data[key] = value;
            }
            // One chunk, as this is the first.
            data.as_object_mut().map(|d| d.remove("chunks"));
            data
        });
        if let (Some(check), Some(mic)) = (self.mic_check.as_mut(), self.capture.as_ref()) {
            check.delivering(mic.format(), mic.fell_back());
        }
        self.standby = true;
        if self.pipeline.is_none() {
            // Models are loading: awake or not once they have.
            self.wake_after_load(wake);
        } else if soon && r.suspended && !r.wake_asked {
            // Not simply woken: "go to sleep" said before it went may be
            // recognized only now, and is not to be undone.
            self.resume(wake);
        } else if wake {
            self.set_awake(true);
        }
        self.publish();
    }

    /// Ends an episode without the microphone back: it was turned off.
    pub(super) fn stop_reconnecting(&mut self) {
        if !self.reconnecting() {
            return;
        }
        self.end_try("off");
        self.recover = None;
    }

    /// Another microphone was chosen during an episode: open it at once.
    pub(super) fn reconnect_to_chosen(&mut self) {
        self.end_try("replaced");
        if let Some(r) = self.recover.as_mut() {
            (r.failures, r.next) = (0, clock::now());
            (r.chosen_first, r.missing_since) = (false, None);
        }
        self.retry_mic(false);
    }

    /// The hotkey or the bear during an episode: try now rather than at the
    /// next retry, and wake once audio comes, as it was pressed to talk.
    pub(super) fn reconnect_now(&mut self) {
        self.retry_mic(true);
        match self.recover.as_mut() {
            Some(r) if self.stream.is_some() => r.wake_asked = true,
            Some(_) => self.notify_not_back(),
            None => {}
        }
    }

    fn notify_not_back(&mut self) {
        self.notifier.notify("mic", "The microphone isn't back yet", "beardictate keeps trying. Check that it's plugged in, or pick another in Settings › Microphone.");
    }

    /// It's to be awake when it's back, whatever it was.
    pub(super) fn wake_when_back(&mut self) {
        self.forget_suspended();
        self.woke_while_reconnecting();
    }

    /// The pipeline that was suspended has gone, or doesn't say any more
    /// whether it comes back awake: the episode does.
    pub(super) fn forget_suspended(&mut self) {
        if let Some(r) = self.recover.as_mut() {
            r.suspended = false;
        }
    }

    /// Woken just before the microphone went (the pipeline says so after):
    /// not awake now, but it comes back so.
    pub(super) fn woke_while_reconnecting(&mut self) {
        if let Some(r) = self.recover.as_mut() {
            r.awake = true;
        }
    }

    /// Sent to sleep just before the microphone went: it comes back so.
    pub(super) fn slept_while_reconnecting(&mut self) {
        if let Some(r) = self.recover.as_mut() {
            r.awake = false;
        }
    }

    /// Whether it's waiting for the microphone to come back.
    pub(super) fn reconnecting(&self) -> bool {
        self.recover.is_some()
    }

    /// On the engine's tick: a running stream that stopped delivering audio
    /// is as good as gone.
    pub(super) fn check_stalled(&mut self) {
        let device = self.capture.as_ref().is_some_and(crate::mic::Mic::is_device);
        if !device || !(self.standby || self.reconnecting()) || clock::since(self.last_chunk) < STALLED_AFTER {
            return;
        }
        if !self.reconnecting() {
            self.notifier.notify("mic", "Microphone stopped", "No audio is arriving from the microphone; reconnecting.");
        }
        self.lose_mic(Why::Stalled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tries_at_once_then_backs_off_to_every_fifteen_seconds() {
        assert_eq!(retry_delay(0), Duration::ZERO);
        assert!(retry_delay(1) < retry_delay(2));
        assert!(retry_delay(2) < retry_delay(3));
        assert_eq!(retry_delay(4), Duration::from_secs(15));
        assert_eq!(retry_delay(400), Duration::from_secs(15));
    }

    #[test]
    fn a_long_episode_sends_few_tries() {
        assert!((1..=20).all(sent));
        assert_eq!((21..=2000).filter(|n| sent(*n)).count(), 99);
    }
}
