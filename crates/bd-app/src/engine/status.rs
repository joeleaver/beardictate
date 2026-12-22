//! What the engine tells the UI about itself: its state, what that state
//! says, and the warning to show on the bear, the tray and Settings.

use std::time::Instant;

use super::{Press, Ui, Worker, inject, load, mic_check, mic_recover, mic_silence};

/// What stops it dictating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The speech model isn't downloaded yet.
    NotDownloaded,
    /// The models didn't load.
    Load,
    /// Nothing can be typed into other apps.
    Typing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Loading,
    Idle,
    /// Always listening: the microphone is open, waiting for "bear, wake up"
    /// or the hotkey.
    Asleep,
    /// Always listening, with the microphone turned off from the menu.
    MicOff,
    /// Always listening, but the microphone went away, or sends only
    /// silence: trying to reopen it (see `engine/mic_recover.rs` and
    /// `engine/mic_silence.rs`).
    Reconnecting,
    Listening,
    /// Stopped listening; the last sentences are still being cleaned.
    Cleaning,
    /// `detail` says what to do, or what went wrong.
    NeedsYou(Problem),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub state: State,
    /// The cleanup model's name, or what needs attention.
    pub detail: String,
    /// When listening started.
    pub since: Option<Instant>,
    /// Always listening: the hotkey wakes and sends to sleep.
    pub voice: bool,
    /// What the shortcut, or a click on the bear, does now.
    pub press: Press,
    /// Always listening: the microphone is on, or being got back.
    pub mic: bool,
    /// Something the user should fix, shown on the bear, in the tray's
    /// tooltip and menu and in Settings (a notification alone can be
    /// silenced by the system).
    pub warning: Option<Warning>,
}

/// The shortcut, as far as the engine needs it: keys as people write them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutState {
    /// Pressing this does something. It may not be the one in the settings:
    /// a desktop can choose its own.
    Works(String),
    /// Another program holds this one.
    Taken(String),
    /// There's none known to work: the desktop declined it, is still asking
    /// or didn't say which it is, or it couldn't be registered.
    Unusable,
}

/// Something the user should know and fix, besides the state.
#[derive(Debug, Clone, PartialEq)]
pub enum Warning {
    /// Speech keeps arriving quiet (`mic_check.rs`).
    Quiet,
    /// Words couldn't be typed, and are on the clipboard (`inject.rs`).
    Clipboard,
    /// Another program holds the shortcut (as people write it); it's being
    /// tried again (`hotkey_wiring.rs`).
    ShortcutTaken(String),
    /// Dictating by the hotkey, the microphone sends only digital silence
    /// (`mic_silence.rs`; always listening shows `State::Reconnecting`).
    Silent,
}

impl Warning {
    /// What the tooltip and Settings say.
    pub fn text(&self) -> String {
        match self {
            Warning::Quiet => mic_check::QUIET_WARNING.to_string(),
            Warning::Clipboard => inject::CLIPBOARD_WARNING.to_string(),
            Warning::Silent => mic_silence::SILENT_WARNING.to_string(),
            Warning::ShortcutTaken(sc) => format!("Another program is using {sc}. Choose a different shortcut in Settings \u{203A} General."),
        }
    }
}

impl<U: Ui> Worker<U> {
    pub(super) fn publish(&self) {
        let (state, detail) = if self.loading.is_some() {
            (State::Loading, self.loading_detail.clone())
        } else if let Some(e) = &self.load_error {
            let problem = if e == load::NOT_DOWNLOADED { Problem::NotDownloaded } else { Problem::Load };
            (State::NeedsYou(problem), e.clone())
        } else if let Some(e) = &self.injector_error {
            (State::NeedsYou(Problem::Typing), e.clone())
        } else if self.standby && self.silence.showing() {
            // Awake or asleep: nothing can be heard until it's back.
            (State::Reconnecting, mic_silence::REOPENING.to_string())
        } else if self.reconnecting() {
            // Also while what was said before it went is being finished.
            (State::Reconnecting, mic_recover::RECONNECTING.to_string())
        } else if self.listening_since.is_some() {
            (State::Listening, if self.reload_when_idle { self.loads_when_idle() } else { self.cleanup_name.clone() })
        } else if self.cleaning() {
            (State::Cleaning, self.cleanup_name.clone())
        } else if self.standby {
            (State::Asleep, self.cleanup_name.clone())
        } else if self.settings.voice_wake {
            (State::MicOff, self.cleanup_name.clone())
        } else {
            (State::Idle, self.cleanup_name.clone())
        };
        let finishing = self.cleaning() && self.reconnecting();
        crate::telemetry::set_dictating(finishing || matches!(state, State::Listening | State::Cleaning));
        let warning = self.warning();
        let mic = self.standby || self.reconnecting();
        self.ui.status(Status {
            state,
            detail,
            since: self.listening_since,
            voice: self.settings.voice_wake,
            press: self.press(),
            mic,
            warning,
        });
        self.pad.look.set(state);
        self.sync_pad();
    }

    /// The warning to show on the bear, the tray and Settings, if any: the
    /// most pressing one.
    pub(super) fn warning(&self) -> Option<Warning> {
        if self.on_clipboard.is_some() {
            Some(Warning::Clipboard)
        } else if let ShortcutState::Taken(sc) = &self.shortcut {
            Some(Warning::ShortcutTaken(sc.clone()))
        } else if self.silence.showing() && !self.settings.voice_wake {
            Some(Warning::Silent)
        } else {
            self.quiet.showing.then_some(Warning::Quiet)
        }
    }

    /// The UI says what became of the shortcut (again at every try).
    pub(super) fn shortcut_changed(&mut self, state: ShortcutState) {
        if state == self.shortcut {
            return;
        }
        if let ShortcutState::Taken(sc) = &state {
            self.notifier.notify("hotkey", &format!("{sc} is in use"), &Warning::ShortcutTaken(sc.clone()).text());
        }
        self.shortcut = state;
        self.publish();
    }

    pub(super) fn busy(&self) -> bool {
        self.listening_since.is_some() || self.cleaning()
    }
}
