//! The bear's menu, one list for both places it opens: the tray icon's
//! right-click and the on-screen bear's ([`crate::bear`]). Each entry says
//! what it does as an [`Act`], which the bear's window sends back by value.

use rinch::menu::{Menu, MenuItem};
use rinch::prelude::*;
use serde::{Deserialize, Serialize};

use crate::engine::{self, Problem, State, Warning};
use crate::settings::Destination;
use crate::engine_send;
use crate::ui::{Section, Shared, capitalized, change};

/// What a menu entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "kebab-case")]
pub enum Act {
    /// Start or stop dictating (or wake up and go to sleep).
    Toggle,
    Microphone { on: bool },
    Destination { to: Destination },
    Tidy { on: bool },
    Dialog { on: bool },
    /// The bear on screen.
    Bear { on: bool },
    /// List mode: items on lines of their own, bare.
    List { on: bool },
    /// A case mode: title case, lower case, all caps, or normal.
    Case { to: bd_pipeline::CaseMode },
    RestartToUpdate,
    Settings,
    /// Settings, at the Microphone page.
    MicrophoneSettings,
    /// Settings, at General (where the shortcut is).
    ShortcutSettings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Entry {
    /// Greyed out when `act` is `None`.
    Item { label: String, act: Option<Act> },
    /// Greyed out when `act` is `None`.
    Check { label: String, on: bool, act: Option<Act> },
    /// One of a run of radio entries.
    Radio { label: String, on: bool, act: Act },
    Separator,
}

fn item(label: impl Into<String>, act: Option<Act>) -> Entry {
    Entry::Item { label: label.into(), act }
}

/// The case modes, as the menu shows them.
const CASES: [(bd_pipeline::CaseMode, &str); 4] = [
    (bd_pipeline::CaseMode::Normal, "Normal case"),
    (bd_pipeline::CaseMode::Title, "Title Case"),
    (bd_pipeline::CaseMode::Lower, "lowercase"),
    (bd_pipeline::CaseMode::Upper, "ALL CAPS"),
];

/// The menu for the current state and settings.
pub fn entries(shared: &Shared) -> Vec<Entry> {
    let status = shared.status.get();
    let shortcut = shared.shortcut.get();
    let settings = shared.settings.get();
    // "Wake up   (Ctrl+`)", or without a shortcut that works, "Wake up".
    let toggle = |label: &str| {
        let label = shortcut.usable().map_or_else(|| label.to_string(), |sc| format!("{label}   ({sc})"));
        item(label, Some(Act::Toggle))
    };
    let mut out = vec![match status.state {
        State::Loading => item(status.detail.clone(), None),
        State::Listening if status.voice => toggle("Go to sleep"),
        State::Asleep => toggle("Wake up"),
        State::MicOff => item("Microphone off", None),
        State::Reconnecting if status.since.is_some() => toggle("Go to sleep"),
        State::Reconnecting => item("Try the microphone again", Some(Act::Toggle)),
        State::Listening => toggle("Stop dictating"),
        // Loading again wouldn't help.
        State::NeedsYou(Problem::Typing) => item("Start dictating", None),
        State::NeedsYou(Problem::NotDownloaded | Problem::Load) => item("Try again", Some(Act::Toggle)),
        State::Idle | State::Cleaning => toggle("Start dictating"),
    }];
    if matches!(status.state, State::NeedsYou(_)) {
        out.push(item(capitalized(&shorten(&status.detail, 70)), None));
    }
    match &status.warning {
        Some(Warning::Clipboard) => out.push(item("\u{26A0} Press Ctrl+V to paste your last words", None)),
        Some(Warning::ShortcutTaken(sc)) => {
            out.push(item(format!("\u{26A0} {sc} is in use. Choose another\u{2026}"), Some(Act::ShortcutSettings)));
        }
        Some(Warning::Silent) => out.push(item("\u{26A0} No sound from the microphone\u{2026}", Some(Act::MicrophoneSettings))),
        Some(Warning::Quiet) => out.push(item("\u{26A0} Your microphone is quiet\u{2026}", Some(Act::MicrophoneSettings))),
        None => {}
    }
    if status.voice && status.state != State::Loading {
        let on = status.state != State::MicOff;
        let label = if on { "Turn microphone off" } else { "Turn microphone on" };
        out.push(item(label, Some(Act::Microphone { on: !on })));
    }
    out.push(Entry::Separator);
    for d in Destination::ALL {
        out.push(Entry::Radio { label: d.label().into(), on: settings.destination == d, act: Act::Destination { to: d } });
    }
    out.push(Entry::Check { label: "Tidy up".into(), on: settings.tidy, act: Some(Act::Tidy { on: !settings.tidy }) });
    // Dialog does nothing without Tidy up.
    out.push(Entry::Check { label: "Dialog".into(), on: settings.dialog, act: settings.tidy.then_some(Act::Dialog { on: !settings.dialog }) });
    out.push(Entry::Check { label: "List mode".into(), on: settings.list_mode, act: Some(Act::List { on: !settings.list_mode }) });
    out.push(Entry::Separator);
    for (mode, label) in CASES {
        out.push(Entry::Radio { label: label.into(), on: settings.case_mode == mode, act: Act::Case { to: mode } });
    }
    out.push(Entry::Separator);
    out.push(Entry::Check { label: "Bear on screen".into(), on: settings.show_bear, act: Some(Act::Bear { on: !settings.show_bear }) });
    if let crate::update::Phase::Ready { version } = shared.updates.phase.get() {
        out.push(Entry::Separator);
        out.push(item(format!("Restart to update ({version})"), Some(Act::RestartToUpdate)));
    }
    out.extend([Entry::Separator, item("Settings…", Some(Act::Settings)), Entry::Separator, item("Quit beardictate", Some(Act::Quit))]);
    out
}

/// Does what an entry says. On the UI thread.
pub fn perform(shared: &Shared, act: Act) {
    match act {
        Act::Toggle => engine_send(engine::Command::Toggle),
        Act::Microphone { on } => change(shared, |st| st.microphone_on = on),
        Act::Destination { to } => change(shared, |st| st.destination = to),
        Act::Tidy { on } => change(shared, |st| st.tidy = on),
        Act::Dialog { on } => change(shared, |st| st.dialog = on),
        Act::Bear { on } => change(shared, |st| st.show_bear = on),
        Act::List { on } => change(shared, |st| st.list_mode = on),
        Act::Case { to } => change(shared, |st| st.case_mode = to),
        Act::RestartToUpdate => crate::update::restart_to_update(),
        // On the section it was last left on.
        Act::Settings => crate::window::show(),
        Act::MicrophoneSettings => {
            shared.section.set(Section::Microphone);
            crate::window::show();
        }
        Act::ShortcutSettings => {
            shared.section.set(Section::General);
            crate::window::show();
        }
        Act::Quit => close_current_window(),
    }
}

/// The entries as the tray's menu.
pub fn tray(shared: &Shared, entries: Vec<Entry>) -> Menu {
    let mut menu = Menu::new();
    // Each run of radio entries shares a signal holding the checked one.
    let mut group: Option<Signal<usize>> = None;
    for (i, entry) in entries.into_iter().enumerate() {
        let s = shared.clone();
        menu = match entry {
            Entry::Item { label, act: None } => {
                group = None;
                menu.item(MenuItem::new(label).enabled(false))
            }
            Entry::Item { label, act: Some(act) } => {
                group = None;
                menu.item(MenuItem::new(label).on_click(move || perform(&s, act)))
            }
            Entry::Check { label, on, act } => {
                group = None;
                let check = MenuItem::checkbox(label, Signal::new(on));
                menu.item(match act {
                    Some(act) => check.on_click(move || perform(&s, act)),
                    None => check.enabled(false),
                })
            }
            Entry::Radio { label, on, act } => {
                let g = *group.get_or_insert_with(|| Signal::new(usize::MAX));
                if on {
                    g.set(i);
                }
                menu.item(MenuItem::radio(label, g, i).on_click(move || perform(&s, act)))
            }
            Entry::Separator => {
                group = None;
                menu.separator()
            }
        };
    }
    menu
}

pub fn shorten(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    if line.chars().count() <= max {
        return line.to_string();
    }
    let cut: String = line.chars().take(max - 1).collect();
    format!("{cut}\u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Status;
    use crate::hotkey_wiring::Shortcut;
    use crate::settings::{Paths, Settings};
    use crate::update::Updates;

    fn shared(settings: Settings) -> Shared {
        // Nothing is written there.
        let paths = Paths::in_dir(&std::env::temp_dir().join("bd-menu-tests"));
        let updates = Updates::spawn(paths.updates.clone(), false, None);
        Shared::new(paths, settings, updates)
    }

    fn at(s: &Shared, state: State, detail: &str) -> Entry {
        s.status.set(Status { state, detail: detail.into(), since: None, voice: false, warning: None });
        entries(s).swap_remove(0)
    }

    /// What the first entry does depends on which problem it is, whatever
    /// its text says.
    #[test]
    fn only_a_load_that_failed_can_be_tried_again() {
        let s = shared(Settings::default());
        for detail in ["", "Can't type", "no such file"] {
            assert_eq!(at(&s, State::NeedsYou(Problem::Typing), detail), item("Start dictating", None));
            for problem in [Problem::Load, Problem::NotDownloaded] {
                assert_eq!(at(&s, State::NeedsYou(problem), detail), item("Try again", Some(Act::Toggle)));
            }
        }
    }

    #[test]
    fn a_shortcut_is_named_only_while_it_works() {
        let s = shared(Settings::default());
        s.shortcut.set(Shortcut::works("Ctrl+`".into()));
        assert_eq!(at(&s, State::Idle, ""), item("Start dictating   (Ctrl+`)", Some(Act::Toggle)));
        s.shortcut.set(Shortcut { key: Some("Ctrl+`".into()), works: false, note: "taken".into() });
        assert_eq!(at(&s, State::Idle, ""), item("Start dictating", Some(Act::Toggle)));
        s.shortcut.set(Shortcut { key: None, works: false, note: "declined".into() });
        assert_eq!(at(&s, State::Asleep, ""), item("Wake up", Some(Act::Toggle)));
    }

    #[test]
    fn dialog_is_greyed_out_without_tidy_up() {
        let dialog = |tidy, dialog| {
            let mut settings = Settings::default();
            (settings.tidy, settings.dialog) = (tidy, dialog);
            let s = shared(settings);
            entries(&s).into_iter().find(|e| matches!(e, Entry::Check { label, .. } if label == "Dialog")).expect("a Dialog entry")
        };
        for on in [true, false] {
            assert_eq!(dialog(false, on), Entry::Check { label: "Dialog".into(), on, act: None });
            assert_eq!(dialog(true, on), Entry::Check { label: "Dialog".into(), on, act: Some(Act::Dialog { on: !on }) });
        }
    }
}
