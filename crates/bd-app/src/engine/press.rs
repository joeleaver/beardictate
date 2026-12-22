//! What the shortcut, or a click on the bear or the tray icon, does now, and
//! the words for it. The Bear Pad, the tooltip, the menu, Settings' button
//! and its shortcut row all take it from here, so none of them can name
//! something that does nothing.

use super::{Ui, Worker, load};
use crate::ui::capitalized;

/// What [`super::Command::Toggle`] does as things are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Nothing worth naming: the models are loading, or no app would get
    /// the words.
    Nothing,
    Dictate,
    Stop,
    /// Always listening: it wakes, or goes to sleep.
    Wake,
    Sleep,
    /// The microphone is gone or silent: tries it now.
    RetryMic,
    /// The models didn't load: loads them again.
    RetryLoad,
    /// The same, which is no use until the speech model is downloaded.
    Download,
    /// Always listening with the microphone off: only says so.
    MicOff,
}

/// "press Ctrl+`", or with no shortcut known to work, "click the bear" (the
/// tray's icon is one too).
pub fn press(key: Option<&str>) -> String {
    key.map_or_else(|| "click the bear".to_string(), |key| format!("press {key}"))
}

impl Press {
    /// Its name in the menu and on Settings' button.
    pub fn label(self) -> &'static str {
        match self {
            Press::Nothing | Press::Dictate => "Start dictating",
            Press::Stop => "Stop dictating",
            Press::Wake => "Wake up",
            Press::Sleep => "Go to sleep",
            Press::RetryMic => "Try the microphone again",
            Press::RetryLoad | Press::Download => "Try again",
            Press::MicOff => "Microphone off",
        }
    }

    /// What to do next, with `key` the shortcut if it works.
    pub fn how(self, key: Option<&str>) -> String {
        let press = press(key);
        match self {
            Press::Nothing => String::new(),
            Press::Dictate => format!("{press} to dictate"),
            Press::Stop => format!("{press} to stop"),
            Press::Wake => format!("say \u{201C}bear, wake up\u{201D} or {press}"),
            Press::Sleep => format!("{press} to go to sleep"),
            Press::RetryMic | Press::RetryLoad => format!("{press} to try again"),
            Press::Download => "download the speech model in Settings".into(),
            Press::MicOff => "turn it on from the bear\u{2019}s menu".into(),
        }
    }

    /// When something has to be put right before dictating: what, and how.
    pub fn first(self, key: Option<&str>) -> Option<String> {
        let how = self.how(key);
        match self {
            Press::MicOff => Some(format!("Microphone off · {how}")),
            Press::RetryLoad => Some(format!("Couldn\u{2019}t load · {how}")),
            Press::Download => Some(capitalized(&how)),
            _ => None,
        }
    }
}

impl<U: Ui> Worker<U> {
    /// Follows `toggle_dictation` and `voice_toggle`.
    pub(super) fn press(&self) -> Press {
        let awake = self.listening_since.is_some();
        // Words go to the pad whether or not other apps can be typed into.
        let useful = self.injector_error.is_none() || self.settings.pad();
        if self.loading.is_some() {
            Press::Nothing
        } else if self.load_error.as_deref() == Some(load::NOT_DOWNLOADED) {
            Press::Download
        } else if self.pipeline.is_none() {
            Press::RetryLoad
        } else if !self.settings.voice_wake {
            match awake {
                true => Press::Stop,
                false if useful => Press::Dictate,
                false => Press::Nothing,
            }
        } else if self.reconnecting() || (self.standby && self.silence.showing() && !awake) {
            Press::RetryMic
        } else if !self.standby {
            Press::MicOff
        } else if awake {
            Press::Sleep
        } else if useful {
            Press::Wake
        } else {
            Press::Nothing
        }
    }
}
