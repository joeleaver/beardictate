//! The Microphone page's test: the microphone listens, nothing is typed, and
//! what's heard is shown there (DESIGN, "A microphone test types nothing").
//!
//! A test that isn't hearing anything, and won't by itself, isn't on: one
//! that can't start is refused, saying why, and one whose listening stops
//! ends. One whose microphone is being got back, or whose models are being
//! loaded again, will hear by itself, and carries on.

use super::{Ui, Worker, load};

impl<U: Ui> Worker<U> {
    /// Starts or ends the test. The page asks; what it shows is what the
    /// engine says ([`Ui::testing`]).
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
            self.start_test();
        } else {
            if self.test_dictation {
                // Still the one it started: one that ended meanwhile isn't
                // the test's to stop. First, so that all of it is of the
                // test.
                self.stop();
            }
            self.mark_test();
        }
    }

    /// The test's button ([`super::Command::ToggleMicTest`]): two clicks
    /// end with the test off, however soon the second comes.
    pub(super) fn toggle_mic_test(&mut self) {
        self.mic_test(!self.testing);
    }

    /// Has the microphone listen for the test just begun, or refuses it.
    fn start_test(&mut self) {
        let loaded = self.pipeline.is_some() && self.loading.is_none();
        if self.settings.voice_wake {
            if !self.settings.microphone_on || !loaded {
                // Not for the test to turn on, or to wait for.
            } else if self.reconnecting() {
                self.retry_mic(true);
            } else if !self.standby {
                self.stand_by(false);
            }
        } else if loaded && self.listening_since.is_none() {
            // A start that fails says why.
            self.test_dictation = self.start_or_say();
            if !self.test_dictation {
                return self.refuse_test(None);
            }
        }
        // A try at getting the microphone back that opened will hear, if
        // anything will; none open, nothing is listening.
        let trying = !self.reconnecting() || self.stream.is_some();
        if !(loaded && trying && self.test_hears()) {
            let why = self.why_untestable();
            self.refuse_test(Some(why));
        }
    }

    /// Why a test can't start now, for the notification.
    pub(super) fn why_untestable(&self) -> String {
        // The menu offers the microphone only once the models have loaded.
        if self.load_error.as_deref() == Some(load::NOT_DOWNLOADED) {
            format!("{}.", load::NOT_DOWNLOADED)
        } else if let Some(e) = &self.load_error {
            format!("The speech model didn\u{2019}t load: {e}")
        } else if self.loading.is_some() || self.pipeline.is_none() {
            "The speech model is still loading. Try again in a moment.".into()
        } else if self.settings.voice_wake && !self.settings.microphone_on {
            "Turn the microphone on from the bear\u{2019}s menu, then test it.".into()
        } else {
            "The microphone didn't start. Check that it\u{2019}s plugged in, or choose another.".into()
        }
    }

    /// The test asked for is none: `why`, unless that was said already.
    fn refuse_test(&mut self, why: Option<String>) {
        if let Some(why) = why {
            self.notifier.notify("mic-test", "The microphone can't be tested now", &why);
        }
        tracing::info!("microphone test: nothing to hear, so none");
        self.set_testing(false);
        self.mark_test();
        self.publish();
    }

    /// Whether a test would hear the microphone now, or will by itself:
    /// always listening with it on, running, or being got back, or with the
    /// models loading again; by the hotkey, a dictation going on.
    pub(super) fn test_hears(&self) -> bool {
        if self.settings.voice_wake {
            let running = self.pipeline.is_some() && (self.standby || self.reconnecting());
            self.wants_standby() && (self.loading.is_some() || running)
        } else {
            self.pipeline.is_some() && self.listening_since.is_some()
        }
    }

    /// Ends a test that no longer hears anything, and won't by itself: what
    /// it listened to stopped (the hotkey, the microphone lost or turned off,
    /// the mode switched, a load that failed). After whatever ended that, so
    /// that nothing said in the test is typed, and what's said after it is.
    pub(super) fn end_unheard_test(&mut self) {
        if !self.testing || self.test_hears() {
            return;
        }
        tracing::info!("microphone test: nothing to hear any more, so it ends");
        self.test_dictation = false;
        self.set_testing(false);
        self.mark_test();
        self.publish();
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
