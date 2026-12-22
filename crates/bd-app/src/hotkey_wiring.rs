//! The dictation hotkey: registered at start, rebound when the setting
//! changes, and registered again until it works when another program holds
//! the shortcut.
//!
//! A Windows tester's Ctrl+Space was taken at the first start of each day
//! (by something else starting with Windows) and free again later; the app
//! tried once, so the hotkey stayed dead until a restart, and every
//! settings change tried and failed again (2026-11-05 telemetry).

use std::cell::RefCell;
use std::rc::Rc;

use rinch::hotkey::{self, Binding, HotkeyError, HotkeySpec, HotkeyState};
use rinch::prelude::*;
use rinch::reactive::{Effect, untracked};

use crate::engine::{Command, ShortcutState};
use crate::engine_send;
use crate::settings::Settings;
use crate::ui::{Shared, capitalized, check_hotkey, readable};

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
    /// What Settings shows for it: the keys as people write them, or that
    /// there are none, or that they aren't known.
    pub shown: String,
    /// Whether `shown` is keys that do something when pressed.
    pub works: bool,
    /// What's wrong with it, or who chose it; empty for nothing to say.
    pub note: String,
}

impl Shortcut {
    /// One that works, with nothing to say about it.
    pub fn works(key: String) -> Self {
        Shortcut { shown: key, works: true, note: String::new() }
    }

    fn broken(shown: impl Into<String>, note: impl Into<String>) -> Self {
        Shortcut { shown: shown.into(), works: false, note: note.into() }
    }

    /// The shortcut to tell people to press, if there's one known to work.
    pub fn usable(&self) -> Option<&str> {
        self.works.then_some(self.shown.as_str())
    }

    /// The same for the engine; `taken`: another program holds it.
    pub fn for_engine(&self, taken: bool) -> ShortcutState {
        match self.usable() {
            Some(key) => ShortcutState::Works(key.to_string()),
            None if taken => ShortcutState::Taken(self.shown.clone()),
            None => ShortcutState::Unusable,
        }
    }

    /// What `b`, for the shortcut `wanted`, comes to.
    pub fn bound(b: &Binding, wanted: &str) -> Self {
        let wanted = readable(wanted);
        match b {
            Binding::Exact(sc) => Self::works(readable(&sc.to_string())),
            Binding::Pending => Self::broken(wanted, "Your desktop is asking you to approve this shortcut."),
            Binding::Declined => Self::broken("None", "Your desktop declined the shortcut."),
            // The desktop (a Wayland portal) keeps its own shortcut: say where
            // to change it when it isn't the one chosen here.
            Binding::SystemChosen { description } => match description.as_deref().and_then(described) {
                Some(key) if key.eq_ignore_ascii_case(&wanted) => Self::works(wanted),
                Some(key) => Shortcut {
                    note: format!("Your desktop set this shortcut to {key}. Change it in your desktop\u{2019}s shortcut settings."),
                    ..Self::works(key)
                },
                None => Self::unknown(),
            },
            _ => Self::unknown(),
        }
    }

    /// The desktop gave no keys. KDE and GNOME do that when none are
    /// assigned (KDE's dialog turned down, at the next start), Hyprland
    /// always, GNOME also for more than two: there may be one or not.
    fn unknown() -> Self {
        Self::broken("Not known", "Your desktop didn\u{2019}t say which keys it uses, if any. Look in your desktop\u{2019}s shortcut settings.")
    }

    /// What `wanted` failing to register comes to.
    pub fn failed(wanted: &str, e: &HotkeyError) -> Self {
        let key = readable(wanted);
        let note = match e {
            HotkeyError::Conflict(_) => format!("Another program is using {key}. Choose a different shortcut, or close that program."),
            e => format!("This shortcut couldn\u{2019}t be set: {e}"),
        };
        Self::broken(key, note)
    }
}

/// The keys in a desktop's description of a shortcut; `None` if it's blank.
/// KDE gives the keys alone ("Meta+Z"), GNOME a sentence in the user's
/// language with its own spelling in it ("Press <ctrl>grave").
fn described(text: &str) -> Option<String> {
    let text = text.trim();
    let mut rest = text.find('<').map_or("", |at| &text[at..]);
    let mut keys = String::new();
    while let Some((modifier, after)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
        keys += &if modifier.eq_ignore_ascii_case("control") { "Ctrl".to_string() } else { capitalized(modifier) };
        keys.push('+');
        rest = after;
    }
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
    if keys.is_empty() || end == 0 {
        // Not GNOME's spelling: as it is.
        let text = text.strip_prefix("Press ").unwrap_or(text);
        return (!text.is_empty()).then(|| text.to_string());
    }
    let key = &rest[..end];
    Some(keys + &if key == "grave" { "`".to_string() } else { capitalized(key) })
}

/// The tries at a taken shortcut: one timer at most, for whichever is wanted
/// when it goes off.
#[derive(Default)]
struct Retry {
    armed: bool,
    tries: u32,
    /// The shortcut found taken at the last attempt.
    taken: Option<String>,
}

impl Retry {
    /// `wanted` is taken: how long to set a timer for, unless one is set.
    fn found_taken(&mut self, wanted: &str) -> Option<u32> {
        self.taken = Some(wanted.to_string());
        (!std::mem::replace(&mut self.armed, true)).then(|| retry_after_ms(self.tries))
    }

    /// The timer went off: the shortcut to try, if one is still taken.
    fn due(&mut self) -> Option<String> {
        self.armed = false;
        self.tries += 1;
        self.taken.take()
    }
}

#[derive(Clone)]
struct Wiring {
    shown: Signal<Shortcut>,
    settings: Signal<Settings>,
    slot: Rc<RefCell<Option<hotkey::Hotkey>>>,
    retry: Rc<RefCell<Retry>>,
}

/// Registers the dictation hotkey and rebinds it when the setting changes.
pub fn wire_hotkey(shared: &Shared) {
    let w = Wiring {
        shown: shared.shortcut,
        settings: shared.settings,
        slot: Rc::new(RefCell::new(None)),
        retry: Rc::default(),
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
            w.retry.borrow_mut().tries = 0;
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
        self.retry.borrow_mut().taken = None;
        if let Err(why) = check_hotkey(wanted) {
            self.show(Shortcut::broken("None", why), false);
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
                let tries = std::mem::take(&mut self.retry.borrow_mut().tries);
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
        let tries = self.retry.borrow().tries;
        // Logged once per shortcut, not every retry.
        if tries == 0 {
            tracing::warn!("hotkey {wanted}: {e}");
        }
        // Taken, it's on the bear and in the tray too: the notification may
        // be silenced, and the tester never looked at Settings.
        let taken = matches!(e, HotkeyError::Conflict(_));
        self.show(Shortcut::failed(wanted, e), taken);
        if taken {
            self.retry(wanted);
        }
    }

    /// Tries a taken shortcut again later.
    fn retry(&self, wanted: &str) {
        let Some(delay) = self.retry.borrow_mut().found_taken(wanted) else { return };
        let w = self.clone();
        set_timeout(delay, move || {
            let due = w.retry.borrow_mut().due();
            if let Some(wanted) = due {
                w.apply(&wanted);
            }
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

    /// A second taken shortcut chosen while the first one's timer runs is
    /// what that timer tries; one that works needs no try.
    #[test]
    fn the_shortcut_last_found_taken_is_the_one_tried_again() {
        let mut r = Retry::default();
        assert_eq!(r.found_taken("Ctrl+Space"), Some(5_000));
        assert_eq!(r.found_taken("Ctrl+Alt+D"), None, "one timer");
        assert_eq!(r.due().as_deref(), Some("Ctrl+Alt+D"));
        assert_eq!(r.found_taken("Ctrl+Alt+D"), Some(5_000), "and again");
        r.taken = None; // It was changed, and works.
        assert_eq!(r.due(), None);
        assert!(!r.armed);
    }

    fn wiring() -> Wiring {
        Wiring {
            shown: Signal::new(Shortcut::works("Ctrl+`".into())),
            settings: Signal::new(Settings::default()),
            slot: Rc::default(),
            retry: Rc::default(),
        }
    }

    /// A timer still running for a taken shortcut doesn't bring it back once
    /// another is chosen.
    #[test]
    fn a_shortcut_no_longer_wanted_is_not_tried_again() {
        let _sent = crate::engine_sent();
        let w = wiring();
        w.retry.borrow_mut().found_taken("Ctrl+Space");
        // One key alone: refused before the system is asked for it.
        w.apply("A");
        assert_eq!(w.shown.get().shown, "None");
        assert_eq!(w.retry.borrow_mut().due(), None);
    }

    const WANTED: &str = "Ctrl+Backquote";

    fn system(description: Option<&str>) -> Shortcut {
        Shortcut::bound(&Binding::SystemChosen { description: description.map(Into::into) }, WANTED)
    }

    #[test]
    fn the_keys_and_what_to_say_about_them_are_apart() {
        for same in ["Ctrl+`", "ctrl+`", "Press <ctrl>grave", "Dr\u{FC}cken Sie <Control>grave"] {
            assert_eq!(system(Some(same)), Shortcut::works("Ctrl+`".into()), "{same}");
        }
        for (says, key) in [("Meta+Z", "Meta+Z"), ("Meta+Page Up", "Meta+Page Up"), ("Press <super><shift>z or <alt>b", "Super+Shift+Z"), ("Ctrl+<", "Ctrl+<"), ("Press F9", "F9")] {
            let other = system(Some(says));
            assert_eq!(other.usable(), Some(key));
            assert!(other.note.contains(key), "{}", other.note);
        }
        // Not to be pressed yet, or at all.
        let conflict = HotkeyError::Conflict(WANTED.into());
        for (s, shown) in [
            (Shortcut::bound(&Binding::Pending, WANTED), "Ctrl+`"),
            (Shortcut::bound(&Binding::Declined, WANTED), "None"),
            (Shortcut::failed(WANTED, &conflict), "Ctrl+`"),
            (Shortcut::failed(WANTED, &HotkeyError::Platform("no".into())), "Ctrl+`"),
        ] {
            assert_eq!((s.shown.as_str(), s.usable()), (shown, None));
            assert!(!s.note.is_empty(), "{s:?} says why");
        }
    }

    /// There may be keys or not: none are named, nor said to be missing.
    #[test]
    fn keys_the_desktop_does_not_name_are_not_known() {
        for blank in [None, Some(""), Some("  ")] {
            let s = system(blank);
            assert_eq!((s.usable(), s.shown.as_str()), (None, "Not known"), "{blank:?}");
            assert!(s.note.contains("if any"), "{}", s.note);
        }
    }

    /// The window and the engine hear of it together.
    #[test]
    fn what_became_of_it_reaches_the_engine() {
        let sent = crate::engine_sent();
        let w = wiring();
        let taken = Shortcut::failed(WANTED, &HotkeyError::Conflict(WANTED.into()));
        for (s, is_taken, state) in [
            (system(Some("Meta+Z")), false, ShortcutState::Works("Meta+Z".into())),
            (taken, true, ShortcutState::Taken("Ctrl+`".into())),
            (system(None), false, ShortcutState::Unusable),
            (Shortcut::bound(&Binding::Pending, WANTED), false, ShortcutState::Unusable),
        ] {
            w.show(s.clone(), is_taken);
            assert_eq!(w.shown.get(), s);
            let Ok(Command::Shortcut(told)) = sent.try_recv() else { panic!("the engine wasn't told of {s:?}") };
            assert_eq!(told, state);
        }
    }
}
