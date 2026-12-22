//! Settings changes, applied to the running engine: from the Settings
//! window, or the settings file edited by hand (watched).

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use super::{Ui, Worker, notes};
use crate::mic::Mic;
use crate::settings::Settings;

impl<U: Ui> Worker<U> {
    pub(super) fn apply(&mut self, new: Settings) {
        self.apply_settings(new);
        // The microphone turned off, or the mode switched from under it.
        self.end_unheard_test();
    }

    fn apply_settings(&mut self, new: Settings) {
        if new != self.settings {
            notes::settings(&new);
        }
        let old = std::mem::replace(&mut self.settings, new);
        let s = &self.settings;
        self.notifier.set_enabled(s.notifications);
        // (A dictation by the hotkey goes on with the microphone it's on.)
        let dictating = !self.standby && !self.reconnecting() && self.capture.as_ref().is_some_and(Mic::is_started);
        if !dictating {
            self.follow_mic();
        }
        let s = &self.settings;
        if old.microphone != s.microphone {
            // A silent episode was about the other one.
            self.silence.reset();
        }
        let replace = old.microphone != s.microphone || old.keep_mic_open != s.keep_mic_open;
        if (old.voice_wake, old.microphone_on) != (s.voice_wake, s.microphone_on) {
            self.apply_rest(&old);
            return self.switch_mic(old.microphone_on, replace);
        }
        if self.standby {
            // Always listening keeps it open whatever `keep_mic_open` says.
            if old.microphone != s.microphone {
                // A different microphone: reopen it, staying asleep or awake.
                self.catch_up();
                let awake = self.is_awake();
                self.leave_standby();
                self.stand_by(awake);
            }
        } else if self.reconnecting() {
            if old.microphone != s.microphone {
                self.reconnect_to_chosen();
            }
        } else if replace {
            self.replace_mic();
        }
        self.apply_rest(&old);
        if old.pad() != self.settings.pad() {
            // Where the words go can decide what the shortcut is good for.
            self.publish();
        }
    }

    /// The model and live pipeline settings.
    fn apply_rest(&mut self, old: &Settings) {
        let s = &self.settings;
        if old.models() != s.models() {
            self.request_reload();
        } else if old.live() != s.live()
            && let Some(pipeline) = &self.pipeline
        {
            tracing::info!("settings applied");
            pipeline.reconfigure(self.live_config());
        }
    }

    pub(super) fn request_reload(&mut self) {
        if self.loading.is_some() {
            // One load at a time: two at once hold two copies of the model.
            // The one running is stale; load again when it lands.
            self.reload_after_load = true;
            return;
        }
        // Always listening is awake for hours; waiting for "go to sleep"
        // would keep the old model all that time. Reload now and wake again
        // after (speech during the few seconds of loading isn't typed).
        let waits = self.cleaning() || (self.listening_since.is_some() && !self.standby);
        if waits {
            self.reload_when_idle = true;
            self.publish();
        } else {
            self.start_load();
        }
    }

    pub(super) fn watch_files(&mut self) {
        let now = mtime(&self.paths.settings);
        if now != self.settings_mtime {
            self.settings_mtime = now;
            // List and case modes aren't in the file: they carry over.
            let loaded = self.paths.load().map(|mut s| {
                s.list_mode = self.settings.list_mode;
                s.case_mode = self.settings.case_mode;
                s
            });
            match loaded {
                Ok(s) if s != self.settings => {
                    tracing::info!("settings file changed");
                    self.ui.settings_changed(s.clone());
                    self.apply(s);
                }
                Ok(_) => {}
                Err(e) => self.notifier.notify("settings", "Settings file has a mistake", &format!("{e:#}")),
            }
        }
    }
}

pub(super) fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}
