//! What the engine does with each pipeline event: type, erase, report.

use std::time::Instant;

use bd_pipeline::Event;

use super::inject::{TypeJob, Typed};
use super::{Ui, Worker};
use crate::clock;

impl<U: Ui> Worker<U> {
    pub(super) fn on_pipeline(&mut self, event: Event) {
        let live_typing = !self.settings.pad();
        super::notes::note(&event, live_typing, self.testing);
        match event {
            Event::Text { id, text, .. } if self.testing => {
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
                self.cleaning = false;
                self.settle_pauses();
                if std::mem::take(&mut self.reopen_mic) && !self.standby && !self.reconnecting() {
                    // The next dictation opens the newly chosen microphone.
                    self.close_mic();
                }
                if self.reload_when_idle && !self.busy() {
                    self.start_load();
                    return;
                }
                self.publish();
            }
            Event::Erase { id, text, .. } if self.testing => {
                tracing::info!(segment = id, chars = text.chars().count(), "microphone test: not erased");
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
                tracing::info!("voice wake: awake");
                if self.woke_while_reconnecting() {
                    return;
                }
                self.listening_since = Some(Instant::now());
                self.last_heard = clock::now();
                self.pad.dismissed = false;
                self.publish();
            }
            Event::Slept => {
                tracing::info!("voice wake: asleep");
                self.settle_pauses();
                self.listening_since = None;
                self.last_dictation = Some(Instant::now());
                // Not before what's still being finished is (`SessionEnded`).
                if self.reload_when_idle && !self.cleaning {
                    self.start_load();
                    return;
                }
                self.publish();
            }
            // Counts only, never the words: enough to see in the log which
            // sentence went missing, and when.
            Event::Transcribed { id, text, audio, level, gain, far, .. } => {
                let db = 20.0 * level.max(1e-9).log10();
                let words = text.split_whitespace().count();
                tracing::info!(segment = id, words, ms = audio.as_millis(), gain = format!("{:.1}", gain), far, "heard ({db:.0} dBFS)");
                // Someone else's voice says nothing about the user's microphone,
                // and isn't the user speaking to it.
                if !far && words > 0 {
                    self.last_heard = clock::now();
                    self.note_speech_level(level, words);
                }
                self.note_gain(gain);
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
            Event::PadSend { text } if self.testing => {
                tracing::info!(chars = text.chars().count(), "microphone test: pad not typed");
            }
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

    // ---- settings -----------------------------------------------------------
}
