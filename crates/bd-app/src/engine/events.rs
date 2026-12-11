//! What the engine does with each pipeline event: type, erase, report.

use std::time::Instant;

use bd_pipeline::Event;

use super::inject::{TypeJob, Typed};
use super::{Ui, Worker};
use crate::clock;

impl<U: Ui> Worker<U> {
    pub(super) fn on_pipeline(&mut self, event: Event) {
        let live_typing = !self.settings.pad();
        super::notes::note(&event, self.recognizer);
        match event {
            Event::Tested { id, text } => {
                tracing::info!(segment = id, chars = text.chars().count(), "microphone test: not typed");
            }
            Event::Text { id, take_back, text, cleanup, .. } => {
                tracing::info!(segment = id, chars = text.chars().count(), "typing");
                bd_pipeline::dump::typed(id, &text);
                if take_back > 0 {
                    // The trailing space before a break or a closing mark.
                    let _ = self.type_text.send(TypeJob::Erase(" ".repeat(take_back)));
                }
                let typed = Typed { segment: Some(id), take_back, live: cleanup.is_none() && live_typing, pad: false };
                let _ = self.type_text.send(TypeJob::Type(text, typed));
            }
            Event::SessionEnded => {
                self.ending = self.ending.saturating_sub(1);
                self.settle_pauses();
                if self.reload_when_idle && !self.busy() {
                    self.start_load();
                    return;
                }
                self.publish();
            }
            Event::Erase { id, text, .. } => {
                tracing::info!(segment = id, chars = text.chars().count(), "erasing");
                let _ = self.type_text.send(TypeJob::Erase(text));
            }
            Event::ScratchTooLate => {
                self.notifier.notify(
                    "scratch",
                    "Nothing to scratch",
                    "\"Scratch that\" only takes back text from the current dictation; earlier text is left as is.",
                );
            }
            Event::Error { stage, message } => {
                let what = match stage {
                    bd_pipeline::Stage::Asr => "Speech recognition",
                    bd_pipeline::Stage::Cleanup => "Post-processing",
                };
                self.notifier.notify("pipeline", &format!("{what} failed on a sentence"), &message);
            }
            Event::Woke => {
                let current = self.about_this_session();
                tracing::info!(current, "voice wake: awake");
                // The session the microphone's going ended, this woke.
                if self.ending == 1 {
                    self.before_the_mic_went(true);
                }
                if !current {
                    return;
                }
                self.answered(true);
                self.set_listening();
                self.publish();
            }
            Event::Slept => {
                let current = self.about_this_session();
                tracing::info!(current, "voice wake: asleep");
                if self.ending == 1 {
                    // Said so before the microphone went (what its going
                    // sent to sleep is said after the session's end).
                    self.before_the_mic_went(false);
                }
                self.settle_pauses();
                self.last_dictation = Some(Instant::now());
                if !current {
                    return;
                }
                self.answered(false);
                self.listening_since = None;
                // Not before what's still being finished is (`SessionEnded`).
                if self.reload_when_idle && !self.cleaning() {
                    self.start_load();
                    return;
                }
                self.publish();
            }
            Event::StayedAsleep => {
                if self.about_this_session() && std::mem::take(&mut self.resuming) {
                    // It isn't to wake after all: it had gone to sleep before
                    // the microphone went.
                    tracing::info!("voice wake: still asleep");
                    self.asked = None;
                    self.publish();
                } else {
                    // Told otherwise since, which it may have been already.
                    self.answered(false);
                }
            }
            // Counts only, never the words: enough to see in the log which
            // sentence went missing, and when.
            Event::Transcribed { id, text, audio, level, gain, microphone, far, .. } => {
                let db = 20.0 * level.max(1e-9).log10();
                let words = text.split_whitespace().count();
                tracing::info!(segment = id, words, ms = audio.as_millis(), gain = format!("{:.1}", gain), far, "heard ({db:.0} dBFS)");
                // Someone else's voice says nothing about the user's microphone,
                // and isn't the user speaking to it.
                if !far && words > 0 {
                    self.last_heard = clock::now();
                    if *microphone == *self.gain_of {
                        self.note_speech_level(level, words);
                    }
                }
                self.note_gain(gain, &microphone);
                if self.testing {
                    self.ui.heard(text, level);
                }
            }
            Event::Scratched { id } => tracing::info!(segment = id, "scratched"),
            Event::Rejoined { id, onto } => tracing::info!(segment = id, onto, "went on the list item before"),
            Event::Paused(pause) if !self.testing => self.add_pause(pause),
            Event::Paused(_) => {}
            Event::Pad(view) => self.on_pad_view(view),
            Event::CaseMode(mode) => {
                self.settings.case_mode = mode;
                super::notes::settings(&self.settings);
                self.ui.settings_changed(self.settings.clone());
                self.sync_pad();
            }
            Event::ListMode(on) => {
                self.settings.list_mode = on;
                super::notes::settings(&self.settings);
                self.ui.settings_changed(self.settings.clone());
                self.sync_pad();
            }
            // For alpha telemetry (not wired yet).
            Event::Partial { .. } | Event::Commanded { .. } | Event::Cleaned { .. } => {}
            Event::PadSend { text } => {
                tracing::info!(chars = text.chars().count(), "typing the pad");
                let typed = Typed { segment: None, take_back: 0, live: false, pad: true };
                let _ = self.type_text.send(TypeJob::Type(text, typed));
            }
            Event::PadNotFound { words } if self.settings.pad() => {
                self.notifier.notify("pad", "Not in the pad", &format!("\u{201C}{words}\u{201D} isn't in the pad, so nothing was changed."));
            }
            Event::PadNotFound { words } => {
                self.notifier.notify("pad", "Nothing changed", &format!("\u{201C}{words}\u{201D} isn't in what you dictated in the last minute (or it can't be reached from the cursor any more), so nothing was changed."));
            }
        }
    }

    /// Whether a `Woke` or `Slept` read now is about the microphone as it
    /// is: always listening has it on, and everything that ended before has
    /// been said to have (the pipeline speaks in order, so until then it's
    /// speaking of a session that's over, from before the microphone was
    /// turned off or the mode switched).
    fn about_this_session(&self) -> bool {
        self.standby && self.ending == 0
    }

    /// Tells the pipeline to wake or go to sleep. It says when it has.
    pub(super) fn set_awake(&mut self, awake: bool) {
        if let Some(pipeline) = self.pipeline.as_ref() {
            pipeline.set_awake(awake);
            self.asked = Some(awake);
            self.resuming = false;
        }
    }

    /// Tells the pipeline to be as it was before it was suspended
    /// ([`Self::lose_mic_as`]): awake, as far as the engine knows, or not. It
    /// says which.
    pub(super) fn resume(&mut self, awake: bool) {
        if let Some(pipeline) = self.pipeline.as_ref() {
            pipeline.resume();
            self.asked = awake.then_some(true);
            self.resuming = true;
        }
    }

    /// It woke, or went to sleep, before the microphone went: that's how it
    /// comes back, or (back already, and told to be as it was) how the
    /// pipeline will say it is. A load begun before it says so goes by
    /// this. Told anything since, that wins.
    fn before_the_mic_went(&mut self, awake: bool) {
        if self.reconnecting() {
            if awake {
                self.woke_while_reconnecting();
            } else {
                self.slept_while_reconnecting();
            }
        } else if self.resuming {
            self.asked = awake.then_some(true);
        }
    }

    /// It has woken, or gone to sleep.
    fn answered(&mut self, awake: bool) {
        self.asked = self.asked.filter(|asked| *asked != awake);
    }

    /// Takes in what the pipeline has said so far, before something that
    /// ends its session or replaces it: what comes after is too late.
    pub(super) fn catch_up(&mut self) {
        let Some(events) = self.pipeline.as_ref().map(|p| p.events().clone()) else { return };
        for event in events.try_iter().take(events.len()) {
            self.on_pipeline(event);
            if self.pipeline.is_none() {
                // A reload was waiting for that, and has begun.
                return;
            }
        }
    }
}
