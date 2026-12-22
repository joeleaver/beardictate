//! The dictation hotkey: registered at start, rebound when the setting
//! changes, and registered again until it works when another program holds
//! the shortcut.
//!
//! A Windows tester's Ctrl+Space was taken at the first start of each day
//! (by something else starting with Windows) and free again later; the app
//! tried once, so the hotkey stayed dead until a restart, and every
//! settings change tried and failed again (2026-11-05 telemetry).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rinch::hotkey::{self, Binding, HotkeyError, HotkeySpec, HotkeyState};
use rinch::prelude::*;
use rinch::reactive::{Effect, untracked};

use crate::engine::{Command, ShortcutState};
use crate::engine_send;
use crate::settings::Settings;
use crate::ui::{Shared, check_hotkey, readable};

/// How long to wait before trying a taken shortcut again: soon at first
/// (a program still starting up, or our previous copy still quitting),
/// then twice a minute for as long as it stays taken.
fn retry_after_ms(tries: u32) -> u32 {
    match tries {
        0..=11 => 5_000,
        _ => 30_000,
    }
}

/// The shortcut as the window, the menu and the tooltip show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shortcut {
    /// As people write it; `None` when there's none.
    pub key: Option<String>,
    /// Whether pressing it does something.
    pub works: bool,
    /// What's wrong with it, or who chose it; empty for nothing to say.
    pub note: String,
}

impl Shortcut {
    /// One that works, with nothing to say about it.
    pub fn works(key: String) -> Self {
        Shortcut { key: Some(key), works: true, note: String::new() }
    }

    fn broken(key: Option<String>, note: String) -> Self {
        Shortcut { key, works: false, note }
    }

    /// The shortcut to tell people to press, if there's one that works.
    pub fn usable(&self) -> Option<&str> {
        self.key.as_deref().filter(|_| self.works)
    }

    /// The same for the engine; `taken`: another program holds it.
    fn for_engine(&self, taken: bool) -> ShortcutState {
        match (self.usable(), &self.key) {
            (Some(key), _) => ShortcutState::Works(key.to_string()),
            (None, Some(key)) if taken => ShortcutState::Taken(key.clone()),
            _ => ShortcutState::Unusable,
        }
    }

    /// What `b`, for the shortcut `wanted`, comes to.
    fn bound(b: &Binding, wanted: &str) -> Self {
        let wanted = readable(wanted);
        match b {
            Binding::Exact(sc) => Self::works(readable(&sc.to_string())),
            // The desktop (a Wayland portal) keeps its own shortcut: say where
            // to change it when it isn't the one chosen here.
            Binding::SystemChosen { description: Some(d) } if !d.trim().is_empty() && !d.eq_ignore_ascii_case(&wanted) => Shortcut {
                note: format!("Your desktop set this shortcut to {d}. Change it in your desktop\u{2019}s shortcut settings."),
                ..Self::works(d.clone())
            },
            Binding::Pending => Self::broken(Some(wanted), "Your desktop is asking you to approve this shortcut.".into()),
            Binding::Declined => Self::broken(None, "Your desktop declined the shortcut. Click the bear to dictate.".into()),
            _ => Self::works(wanted),
        }
    }

    /// What `wanted` failing to register comes to.
    fn failed(wanted: &str, e: &HotkeyError) -> Self {
        let key = readable(wanted);
        let note = match e {
            HotkeyError::Conflict(_) => format!("Another program is using {key}. Choose a different shortcut, or close that program."),
            e => format!("This shortcut couldn\u{2019}t be set: {e}"),
        };
        Self::broken(Some(key), note)
    }
}

#[derive(Clone)]
struct Wiring {
    shown: Signal<Shortcut>,
    settings: Signal<Settings>,
    slot: Rc<RefCell<Option<hotkey::Hotkey>>>,
    /// A retry is waiting on a timer (only ever one).
    retry_armed: Rc<Cell<bool>>,
    tries: Rc<Cell<u32>>,
}

/// Registers the dictation hotkey and rebinds it when the setting changes.
pub fn wire_hotkey(shared: &Shared) {
    let w = Wiring {
        shown: shared.shortcut,
        settings: shared.settings,
        slot: Rc::new(RefCell::new(None)),
        retry_armed: Rc::new(Cell::new(false)),
        tries: Rc::new(Cell::new(0)),
    };
    // Only the shortcut itself matters here: the engine saves the settings
    // for other reasons (the microphone going away, say), and each save
    // used to re-run the registration.
    let wanted = Memo::new({
        let settings = shared.settings;
        move || settings.with(|st| st.hotkey.clone())
    });
    Effect::new(move || {
        let shortcut = wanted.get();
        untracked(|| {
            w.tries.set(0);
            w.apply(&shortcut);
        });
    });
}

impl Wiring {
    fn wanted(&self) -> String {
        untracked(|| self.settings.with(|st| st.hotkey.clone()))
    }

    /// Makes the hotkey `wanted`: rebinds a registered one, or registers.
    fn apply(&self, wanted: &str) {
        if let Err(why) = check_hotkey(wanted) {
            self.show(Shortcut::broken(None, why.into()), false);
            return;
        }
        let result = {
            let slot = self.slot.borrow();
            slot.as_ref().map(|hk| hk.rebind(wanted).map(|()| hk.binding()))
        };
        match result {
            Some(Ok(binding)) => self.show(Shortcut::bound(&binding, wanted), false),
            // The old binding stays in force.
            Some(Err(e)) => self.failed(wanted, &e),
            None => self.register(wanted),
        }
    }

    /// Shows the shortcut in the window, the menu and the tooltip, and tells
    /// the engine, for the Bear Pad and the warning.
    fn show(&self, shortcut: Shortcut, taken: bool) {
        engine_send(Command::Shortcut(shortcut.for_engine(taken)));
        self.shown.set(shortcut);
    }

    fn register(&self, wanted: &str) {
        let spec = HotkeySpec::new(wanted.to_string()).id("dictate").description("Start or stop dictating");
        match hotkey::register(spec, |ev| {
            // A toggle: act on the press. Bindings are always two keys or
            // more, so a release never needs telling apart from a chord.
            tracing::info!(state = ?ev.state, "hotkey");
            if ev.state == HotkeyState::Pressed {
                engine_send(Command::Toggle);
            }
        }) {
            Ok(hk) => {
                let tries = self.tries.replace(0);
                tracing::info!(backend = ?hotkey::backend(), binding = ?hk.binding(), tries, "hotkey registered");
                self.show(Shortcut::bound(&hk.binding(), wanted), false);
                let w = self.clone();
                hk.on_binding_change(move |b| w.show(Shortcut::bound(b, &w.wanted()), false));
                *self.slot.borrow_mut() = Some(hk);
            }
            Err(e) => self.failed(wanted, &e),
        }
    }

    fn failed(&self, wanted: &str, e: &HotkeyError) {
        let tries = self.tries.get();
        // Logged once per shortcut, not every retry.
        if tries == 0 {
            tracing::warn!("hotkey {wanted}: {e}");
        }
        // Taken, it's on the bear and in the tray too: the notification may
        // be silenced, and the tester never looked at Settings.
        let taken = matches!(e, HotkeyError::Conflict(_));
        self.show(Shortcut::failed(wanted, e), taken);
        if taken {
            self.retry(wanted.to_string());
        }
    }

    /// Tries a taken shortcut again later, while it's still the one wanted.
    fn retry(&self, wanted: String) {
        if self.retry_armed.replace(true) {
            return;
        }
        let delay = retry_after_ms(self.tries.get());
        let w = self.clone();
        set_timeout(delay, move || {
            w.retry_armed.set(false);
            if w.wanted() != wanted {
                return; // A new shortcut was chosen; its own attempt ran.
            }
            w.tries.set(w.tries.get() + 1);
            w.apply(&wanted);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_soon_then_twice_a_minute() {
        assert_eq!(retry_after_ms(0), 5_000);
        assert_eq!(retry_after_ms(11), 5_000);
        assert_eq!(retry_after_ms(12), 30_000);
        assert_eq!(retry_after_ms(1000), 30_000);
    }

    #[test]
    fn the_key_and_what_to_say_about_it_are_apart() {
        let wanted = "Ctrl+Backquote";
        let system = |d: Option<&str>| Shortcut::bound(&Binding::SystemChosen { description: d.map(Into::into) }, wanted);
        for same in [None, Some("Ctrl+`"), Some("ctrl+`"), Some("")] {
            assert_eq!(system(same), Shortcut::works("Ctrl+`".into()), "{same:?}");
        }
        let other = system(Some("Meta+Z"));
        assert_eq!(other.usable(), Some("Meta+Z"));
        assert!(other.note.contains("Meta+Z"), "{}", other.note);

        // Not to be pressed yet, or at all.
        let pending = Shortcut::bound(&Binding::Pending, wanted);
        assert_eq!((pending.key.as_deref(), pending.usable()), (Some("Ctrl+`"), None));
        let declined = Shortcut::bound(&Binding::Declined, wanted);
        assert_eq!((declined.key.as_deref(), declined.usable()), (None, None));
        let taken = Shortcut::failed(wanted, &HotkeyError::Conflict(wanted.into()));
        assert_eq!((taken.key.as_deref(), taken.usable()), (Some("Ctrl+`"), None));
        let refused = Shortcut::failed(wanted, &HotkeyError::Platform("no".into()));
        assert_eq!((refused.key.as_deref(), refused.usable()), (Some("Ctrl+`"), None));
        // What the engine hears of each.
        assert_eq!(system(None).for_engine(false), ShortcutState::Works("Ctrl+`".into()));
        assert_eq!(other.for_engine(false), ShortcutState::Works("Meta+Z".into()));
        assert_eq!(taken.for_engine(true), ShortcutState::Taken("Ctrl+`".into()));
        for s in [&pending, &declined, &refused] {
            assert_eq!(s.for_engine(false), ShortcutState::Unusable, "{s:?}");
        }
        for s in [pending, declined, taken, refused] {
            assert!(!s.note.is_empty(), "{s:?} says why");
        }
    }
}
