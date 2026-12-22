//! The General page: where the words go, the shortcut, when the microphone
//! is on, and the app itself (the bear, the tray icon, sign-in,
//! notifications).

use std::cell::RefCell;
use std::rc::Rc;

use rinch::core::{KeyEventData, set_keyboard_interceptor};
use rinch::hotkey::{CaptureStep, HotkeyCapture};
use rinch::prelude::*;

use super::modes::modes;
use crate::engine::Press;
use crate::settings::TrayTheme;
use crate::ui::{Shared, change, check_hotkey};

/// What to do once "Change…" was clicked.
const PRESS: &str = "Press at least two keys, or Escape to cancel.";

pub(super) fn general(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let capturing = Signal::new(false);
    let note = Signal::new(String::new());
    // The capture's keyboard hook lives as long as the page: installed from
    // the "Change…" click, it went with the click's scope as soon as the
    // handler returned, and no key (not even Escape) ever reached it.
    let capture = Rc::new(RefCell::new(HotkeyCapture::new()));
    // Modifiers seen held, by kind ("Control", …), during a capture.
    let held: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    {
        let (s, capture, held) = (s.clone(), capture.clone(), held.clone());
        set_keyboard_interceptor(move |k: &KeyEventData| {
            if !capturing.get() {
                return false;
            }
            let step = feed_capture(&mut capture.borrow_mut(), &held, k);
            match step {
                CaptureStep::Pending(held) => note.set(if held.is_empty() { PRESS.into() } else { format!("{held}\u{2026}") }),
                CaptureStep::Cancelled => {
                    capturing.set(false);
                    note.set(String::new());
                }
                CaptureStep::Done(sc) => {
                    capturing.set(false);
                    let shortcut = sc.to_string();
                    match check_hotkey(&shortcut) {
                        Ok(()) => {
                            note.set(String::new());
                            change(&s, |st| st.hotkey = shortcut);
                        }
                        Err(why) => note.set(why.into()),
                    }
                }
            }
            true
        });
    }
    let start_capture = Rc::new(move || {
        *capture.borrow_mut() = HotkeyCapture::new();
        held.borrow_mut().clear();
        capturing.set(true);
        note.set(PRESS.into());
    });
    let (s1, s2, s3, s4, s5, s6) = (s.clone(), s.clone(), s.clone(), s.clone(), s.clone(), s.clone());
    let modes = modes(__scope, s);
    let listening = always_listening(__scope, s);
    let (settings, shortcut, status) = (s.settings, s.shortcut, s.status);
    let paths = s.paths.clone();
    let login = Signal::new(paths.starts_at_login());
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            Title { order: 3, "General" }
            {modes}
            div { style: "display: flex; flex-direction: column; gap: 6px;",
                Text { style: "font-weight: 600;", "Shortcut" }
                Text { size: "sm", color: "dimmed",
                    {move || shortcut.with(|sc| what_it_does(status.get().press, sc.usable(), settings.with(|st| st.voice_wake)))}
                }
                Group {
                    Kbd { {move || shortcut.with(|sc| sc.shown.clone())} }
                    Button { variant: "light", size: "xs", disabled: {move || capturing.get()}, onclick: { let f = start_capture.clone(); move || f() }, "Change…" }
                }
                if !note.with(String::is_empty) {
                    Text { size: "sm", color: "dimmed", {move || note.get()} }
                }
                if !shortcut.with(|sc| sc.note.is_empty()) {
                    Text { size: "sm", color: "dimmed", {move || shortcut.with(|sc| sc.note.clone())} }
                }
            }
            {listening}
            div { style: "display: flex; flex-direction: column; gap: 6px;",
                Text { style: "font-weight: 600;", "Stop after silence" }
                Text { size: "sm", color: "dimmed", "How long to wait without hearing you before dictation stops. Voices much quieter than yours don\u{2019}t count." }
                Select {
                    data: [5, 10, 20, 30, 60, 0].map(|m| SelectOption::new(m.to_string(), sleep_label(m))).to_vec(),
                    value_fn: move || settings.with(|st| st.sleep_after_mins).to_string(),
                    onchange: move |v: String| change(&s1, |st| st.sleep_after_mins = v.parse().unwrap_or(10)),
                }
            }
            div { style: "display: flex; flex-direction: column; gap: 14px;",
                Text { style: "font-weight: 600;", "App" }
                Switch {
                    label: "Bear on screen",
                    description: "Shows a small bear over your other windows. It is red while you dictate, green while your last sentences are finished, and amber when something needs your attention. Right-click the bear or the tray icon for the bear\u{2019}s menu.",
                    checked_fn: move || s2.settings.with(|st| st.show_bear),
                    onchange: move || change(&s3, |st| st.show_bear = !st.show_bear),
                }
                Select {
                    label: "Tray icon colors",
                    data: vec![
                        SelectOption::new("auto", "Match my desktop"),
                        SelectOption::new("light", "For a light taskbar"),
                        SelectOption::new("dark", "For a dark taskbar"),
                    ],
                    value_fn: move || theme_key(settings.with(|st| st.tray_theme)).to_string(),
                    onchange: move |v: String| change(&s4, |st| st.tray_theme = theme_from(&v)),
                }
                Switch {
                    label: "Start beardictate when I sign in",
                    description: "Dictation starts as soon as beardictate opens.",
                    checked_fn: move || login.get(),
                    onchange: move || {
                        let on = !login.get();
                        match paths.set_start_at_login(on) {
                            Ok(()) => login.set(on),
                            Err(e) => tracing::warn!("start at login: {e:#}"),
                        }
                    },
                }
                Switch {
                    label: "Notify me when something needs attention",
                    description: "For example, when the microphone stops working or text couldn\u{2019}t be typed.",
                    checked_fn: move || s5.settings.with(|st| st.notifications),
                    onchange: move || change(&s6, |st| st.notifications = !st.notifications),
                }
            }
        }
    }
}

/// Always listening, and without it, whether the microphone stays on
/// between dictations all the same.
fn always_listening(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let (a, b) = (s.clone(), s.clone());
    let settings = s.settings;
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 14px;",
            Switch {
                label: "Always listening",
                description: "Keeps the microphone on so you can say \u{201C}bear, wake up\u{201D} to start dictating and \u{201C}bear, go to sleep\u{201D} to stop.",
                checked_fn: move || settings.with(|st| st.voice_wake),
                onchange: move || change(&a, |st| st.voice_wake = !st.voice_wake),
            }
            if !settings.with(|st| st.voice_wake) {
                Switch {
                    label: "Keep the microphone on between dictations",
                    description: "Turn this on if your first word gets cut off. Your computer will show the microphone as always in use.",
                    checked_fn: move || settings.with(|st| st.keep_mic_open),
                    onchange: {let b = b.clone(); move || change(&b, |st| st.keep_mic_open = !st.keep_mic_open)},
                }
            }
        }
    }
}

/// Whether a key event says a modifier is held.
type Held = fn(&KeyEventData) -> bool;

/// Modifier kinds, the code of the left one, and whether an event says it's held.
const MODIFIERS: [(&str, &str, Held); 4] = [
    ("Control", "ControlLeft", |k| k.ctrl),
    ("Shift", "ShiftLeft", |k| k.shift),
    ("Alt", "AltLeft", |k| k.alt),
    ("Super", "SuperLeft", |k| k.meta),
];

/// The line under "Shortcut": what it does, or without one that works what a
/// click does, or what's to be put right first. `voice`: always listening.
fn what_it_does(press: Press, key: Option<&str>, voice: bool) -> String {
    if press == Press::Download {
        // It says "in Settings" elsewhere: this is Settings.
        return "Download the speech model first.".into();
    }
    let again = if voice { "again to go to sleep" } else { "again to stop" };
    press.first(key).unwrap_or_else(|| match key {
        Some(_) => format!("Press to start dictating, and {again}. You can also click the bear or the tray icon."),
        None => format!("Click the bear or the tray icon to start dictating, and {again}."),
    })
}

/// Feeds a key to the shortcut capture. A key whose event says a modifier
/// is held that the capture never saw go down (a platform or input that
/// reports modifiers only as flags) gets that modifier's press first.
fn feed_capture(capture: &mut HotkeyCapture, held: &RefCell<Vec<&'static str>>, k: &KeyEventData) -> CaptureStep {
    let down = k.kind == rinch::core::KeyEventKind::Down;
    let kind = MODIFIERS.iter().find(|(name, _, _)| k.code.starts_with(name) || (*name == "Super" && k.code.starts_with("Meta")));
    if let Some((name, _, _)) = kind {
        let mut h = held.borrow_mut();
        h.retain(|n| n != name);
        if down {
            h.push(name);
        }
    } else if down {
        for (name, code, on) in MODIFIERS {
            if on(k) && !held.borrow().contains(&name) {
                held.borrow_mut().push(name);
                let _ = capture.feed(&KeyEventData::new(name, code));
            }
        }
    }
    let step = capture.feed(k);
    if !matches!(step, CaptureStep::Pending(_)) {
        held.borrow_mut().clear();
    }
    step
}

fn sleep_label(minutes: u32) -> String {
    match minutes {
        0 => "Never".into(),
        60 => "After an hour".into(),
        m => format!("After {m} minutes"),
    }
}

fn theme_key(t: TrayTheme) -> &'static str {
    match t {
        TrayTheme::Auto => "auto",
        TrayTheme::Light => "light",
        TrayTheme::Dark => "dark",
    }
}

fn theme_from(v: &str) -> TrayTheme {
    match v {
        "light" => TrayTheme::Light,
        "dark" => TrayTheme::Dark,
        _ => TrayTheme::Auto,
    }
}
