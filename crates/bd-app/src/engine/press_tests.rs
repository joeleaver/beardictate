//! Every state × always listening or not × microphone on or off × what
//! became of the shortcut: what the pad, the tooltip and the menu tell people
//! to do is what works.

use rinch::hotkey::{Binding, HotkeyError};

use super::load::NOT_DOWNLOADED;
use super::mic_rig::{ROOM, Rig, USB, hotkey, off, settings};
use super::{Press, State};
use crate::hotkey_wiring::Shortcut;
use crate::menu::{self, Act, Entry};
use crate::mic::fake;
use crate::settings::{Destination, Settings};
use crate::ui::{Shared, main_button, tooltip};

/// How the engine got where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    Resting,
    Dictating,
    /// Models loading, or failed to: the first since the app started, or
    /// after others.
    Loading,
    FirstLoadFailed,
    LoadFailed,
    NotDownloaded,
    /// The last sentences are still being tidied.
    Finishing,
    /// The microphone unplugged, and a load failing meanwhile.
    Lost,
    LostAndLoadFailed,
    /// The microphone sends only silence.
    SilentAwake,
    SilentAsleep,
    /// Nothing can be typed into other apps, with the words going there, or
    /// into the pad.
    CantType,
    CantTypeDictating,
    CantTypeIntoPad,
}

/// By the hotkey, always listening, and that with the microphone off.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Hotkey,
    Always,
    Off,
}

/// The table: what a press does, and whether the microphone is on (or being
/// got back) as the menu has it.
#[rustfmt::skip]
const TABLE: &[(At, Mode, Press, bool)] = &[
    (At::Resting,           Mode::Hotkey, Press::Dictate,   false),
    (At::Resting,           Mode::Always, Press::Wake,      true),
    (At::Resting,           Mode::Off,    Press::MicOff,    false),
    (At::Dictating,         Mode::Hotkey, Press::Stop,      false),
    (At::Dictating,         Mode::Always, Press::Sleep,     true),
    (At::Loading,           Mode::Hotkey, Press::Nothing,   false),
    (At::Loading,           Mode::Always, Press::Nothing,   true),
    (At::Loading,           Mode::Off,    Press::Nothing,   false),
    (At::FirstLoadFailed,   Mode::Hotkey, Press::RetryLoad, false),
    (At::FirstLoadFailed,   Mode::Always, Press::RetryLoad, false),
    (At::FirstLoadFailed,   Mode::Off,    Press::RetryLoad, false),
    (At::LoadFailed,        Mode::Hotkey, Press::RetryLoad, false),
    (At::LoadFailed,        Mode::Always, Press::RetryLoad, true),
    (At::LoadFailed,        Mode::Off,    Press::RetryLoad, false),
    (At::NotDownloaded,     Mode::Hotkey, Press::Download,  false),
    (At::NotDownloaded,     Mode::Always, Press::Download,  true),
    (At::NotDownloaded,     Mode::Off,    Press::Download,  false),
    (At::Finishing,         Mode::Hotkey, Press::Dictate,   false),
    (At::Finishing,         Mode::Off,    Press::MicOff,    false),
    (At::Lost,              Mode::Always, Press::RetryMic,  true),
    (At::LostAndLoadFailed, Mode::Always, Press::RetryLoad, true),
    (At::SilentAwake,       Mode::Hotkey, Press::Stop,      false),
    (At::SilentAwake,       Mode::Always, Press::Sleep,     true),
    (At::SilentAsleep,      Mode::Always, Press::RetryMic,  true),
    (At::CantType,          Mode::Hotkey, Press::Nothing,   false),
    (At::CantType,          Mode::Always, Press::Nothing,   true),
    (At::CantType,          Mode::Off,    Press::MicOff,    false),
    (At::CantTypeDictating, Mode::Hotkey, Press::Stop,      false),
    (At::CantTypeDictating, Mode::Always, Press::Sleep,     true),
    (At::CantTypeIntoPad,   Mode::Hotkey, Press::Dictate,   false),
    (At::CantTypeIntoPad,   Mode::Always, Press::Wake,      true),
    (At::CantTypeIntoPad,   Mode::Off,    Press::MicOff,    false),
];

fn asked(mode: Mode) -> Settings {
    match mode {
        Mode::Hotkey => hotkey(USB),
        Mode::Always => settings(USB),
        Mode::Off => off(settings(USB)),
    }
}

/// Dictating, as it is once loaded.
fn dictating(mode: Mode) -> Rig {
    fake::devices(&[USB], None);
    let mut rig = Rig::with(asked(mode));
    rig.answered();
    rig.settle();
    rig
}

fn resting(mode: Mode) -> Rig {
    let mut rig = dictating(mode);
    if mode == Mode::Off {
        // (The first load turns it on.)
        rig.w.apply(asked(mode));
    } else {
        rig.w.toggle();
    }
    rig.answered();
    rig.finish();
    rig
}

fn silent(rig: &mut Rig) {
    for _ in 0..200 {
        if rig.w.silence.showing() {
            return;
        }
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    panic!("it never took the microphone for silent");
}

fn arrive(at: At, mode: Mode) -> Rig {
    let cant_type = |mut rig: Rig, to: Destination| {
        let mut s = rig.w.settings.clone();
        s.destination = to;
        rig.w.injector_error = Some("no".into());
        rig.w.apply(s);
        rig.w.publish();
        rig
    };
    match at {
        At::Resting => resting(mode),
        At::Dictating => dictating(mode),
        At::Loading => {
            let mut rig = resting(mode);
            rig.begin_load();
            rig
        }
        At::FirstLoadFailed => {
            let mut rig = resting(mode);
            // As if the app had just started.
            if mode == Mode::Always {
                rig.w.leave_standby();
            }
            (rig.w.start_on_load, rig.w.capture) = (true, None);
            rig.begin_load();
            rig.fail_load();
            rig
        }
        At::LoadFailed => {
            let mut rig = resting(mode);
            rig.begin_load();
            rig.fail_load();
            rig
        }
        At::NotDownloaded => {
            let mut rig = resting(mode);
            rig.begin_load();
            rig.w.on_loaded(Err(NOT_DOWNLOADED.into()));
            rig
        }
        At::Finishing => {
            let mut rig = dictating(if mode == Mode::Off { Mode::Always } else { mode });
            // The pipeline's answer isn't read yet.
            if mode == Mode::Off {
                rig.w.apply(asked(mode));
            } else {
                rig.w.toggle();
            }
            assert_eq!(rig.state(), State::Cleaning);
            rig
        }
        At::Lost | At::LostAndLoadFailed => {
            let mut rig = dictating(mode);
            fake::last().send(ROOM);
            rig.pump();
            rig.lose();
            if at == At::LostAndLoadFailed {
                rig.begin_load();
                rig.fail_load();
            }
            rig
        }
        At::SilentAwake => {
            let mut rig = dictating(mode);
            silent(&mut rig);
            rig
        }
        At::SilentAsleep => {
            let mut rig = resting(mode);
            silent(&mut rig);
            rig
        }
        At::CantType => cant_type(resting(mode), Destination::App),
        At::CantTypeDictating => cant_type(dictating(mode), Destination::App),
        At::CantTypeIntoPad => cant_type(resting(mode), Destination::Pad),
    }
}

/// Everything that can become of a shortcut, whether another program holds
/// it, and the key to name if there's one that works.
fn shortcuts() -> Vec<(Shortcut, bool, Option<&'static str>)> {
    let wanted = "Ctrl+Backquote";
    let system = |d: Option<&str>| Shortcut::bound(&Binding::SystemChosen { description: d.map(Into::into) }, wanted);
    vec![
        (Shortcut::works("Ctrl+`".into()), false, Some("Ctrl+`")),
        (system(Some("Ctrl+`")), false, Some("Ctrl+`")),
        (system(Some("Meta+Z")), false, Some("Meta+Z")),
        (system(None), false, None),
        (system(Some(" ")), false, None),
        (Shortcut::bound(&Binding::Pending, wanted), false, None),
        (Shortcut::bound(&Binding::Declined, wanted), false, None),
        (Shortcut::failed(wanted, &HotkeyError::Conflict(wanted.into())), true, None),
        (Shortcut::failed(wanted, &HotkeyError::Platform("no".into())), false, None),
    ]
}

/// What the UI has of the engine, on this thread.
fn shared() -> Shared {
    let paths = crate::settings::Paths::in_dir(&std::env::temp_dir().join("bd-press-tests"));
    let updates = crate::update::Updates::spawn(paths.updates.clone(), false, None);
    Shared::new(paths, Settings::default(), updates)
}

/// The menu's microphone item, if it's there: what it says, and turns it to.
fn mic_item(entries: &[Entry]) -> Option<(String, bool)> {
    entries.iter().find_map(|e| match e {
        Entry::Item { label, act: Some(Act::Microphone { on }) } => Some((label.clone(), *on)),
        _ => None,
    })
}

#[test]
fn what_people_are_told_to_do_works() {
    let shared = shared();
    for &(at, mode, press, mic) in TABLE {
        let mut rig = arrive(at, mode);
        let row = format!("{at:?}, {mode:?}");
        assert_eq!((rig.status().press, rig.status().mic), (press, mic), "{row}");
        for (shortcut, taken, key) in shortcuts() {
            let row = format!("{row}, {shortcut:?}");
            rig.w.shortcut_changed(shortcut.for_engine(taken));
            shared.status.set(rig.status());
            shared.settings.set(rig.w.settings.clone());
            shared.shortcut.set(shortcut.clone());

            // The pad and the tooltip (its first lines: a warning may follow).
            let tip = tooltip(&rig.status(), &shortcut);
            let tip = tip.split("\n\u{26A0}").next().unwrap().to_string();
            // (With the words going into other apps, there's no pad.)
            let pad = (at != At::CantType).then(|| rig.w.pad_status());
            for text in pad.into_iter().chain([tip]) {
                let row = format!("{row}: {text}");
                let lower = text.to_lowercase();
                assert!(!lower.contains("press ") || key.is_some_and(|k| text.contains(&format!("ress {k}"))), "{row}");
                assert!(!lower.contains("click the bear") || key.is_none(), "{row}");
                let named = lower.contains("press ") || lower.contains("click the bear");
                assert!(!named || !matches!(press, Press::Nothing | Press::MicOff | Press::Download), "{row}");
                assert!(!lower.contains("to dictate") || press == Press::Dictate, "{row}");
                assert!(!lower.contains("to try again") || matches!(press, Press::RetryLoad | Press::RetryMic), "{row}");
                assert!(!lower.contains("to stop") || press == Press::Stop, "{row}");
                assert!(!lower.contains("go to sleep") || press == Press::Sleep, "{row}");
                assert!(!lower.contains("bear, wake up") || (press == Press::Wake && rig.w.standby), "{row}");
                assert!(!lower.contains("turn it on") || press == Press::MicOff, "{row}");
            }

            let entries = menu::entries(&shared);
            let offered = mic_item(&entries);
            let Entry::Item { label, act } = &entries[0] else { panic!("{row}: {:?}", entries[0]) };
            let live = !matches!(press, Press::Nothing | Press::MicOff);
            assert_eq!(*act, live.then_some(Act::Toggle), "{row}: {label}");
            assert_eq!(label.contains(" ("), key.is_some() && matches!(press, Press::Dictate | Press::Stop | Press::Wake | Press::Sleep), "{row}: {label}");
            assert!(!label.contains(" (") || label.ends_with(&format!("({})", key.unwrap())), "{row}: {label}");
            assert_eq!(main_button(&shared).1, press == Press::MicOff, "{row}");

            // Turning it off is offered while it's on, and on only where that
            // turns it on, which is wherever the pad says to do it there.
            let expected = match press {
                _ if at == At::Loading => None,
                Press::MicOff => Some(("Turn microphone on".to_string(), true)),
                _ => mic.then(|| ("Turn microphone off".to_string(), false)),
            };
            assert_eq!(offered, expected, "{row}");
        }
        does(&mut rig, press, &row);
        drop(rig);

        // The microphone's item, picked.
        let on = press == Press::MicOff;
        if at != At::Loading && (on || mic) {
            let mut rig = arrive(at, mode);
            let mut s = rig.w.settings.clone();
            s.microphone_on = on;
            rig.w.apply(s);
            assert_eq!(rig.status().mic, on, "{row}");
            assert_eq!(rig.w.capture.is_some(), on, "{row}");
            assert!(!on || rig.w.is_awake(), "{row}: turned on, it's awake");
        }
    }
}

/// The shortcut, a click on the bear or the menu's first item does `press`.
fn does(rig: &mut Rig, press: Press, row: &str) {
    let (mic, notices) = (rig.w.standby, rig.notices());
    rig.w.toggle();
    match press {
        Press::Dictate => assert!(rig.w.listening_since.is_some() && rig.hears(), "{row}"),
        Press::Stop => assert!(rig.w.listening_since.is_none(), "{row}"),
        Press::Wake => assert!(rig.w.is_awake() && rig.hears(), "{row}"),
        Press::Sleep => assert!(rig.w.standby && !rig.w.is_awake(), "{row}"),
        Press::RetryMic => {
            fake::last().send(ROOM);
            rig.pump();
            assert!(rig.w.standby && rig.w.is_awake() && !rig.w.silence.showing(), "{row}");
        }
        Press::RetryLoad | Press::Download => assert!(rig.w.loading.is_some(), "{row}"),
        Press::MicOff => {
            assert!(!rig.w.standby && rig.w.capture.is_none(), "{row}");
            assert_eq!(rig.notices(), notices + 1, "{row}: it says so");
        }
        // Nothing is said of it, whatever it does.
        Press::Nothing => assert_eq!(rig.w.standby, mic, "{row}"),
    }
}

/// The texts themselves, for a shortcut that works and one that doesn't.
#[test]
fn the_words() {
    let says = |at, mode, state: Shortcut| {
        let mut rig = arrive(at, mode);
        rig.w.shortcut_changed(state.for_engine(false));
        (rig.w.pad_status(), tooltip(&rig.status(), &state))
    };
    let works = || Shortcut::works("Ctrl+`".into());
    let unknown = || Shortcut::bound(&Binding::SystemChosen { description: None }, "Ctrl+Backquote");
    let same = |s: &str| (s.to_string(), s.to_string());
    let off = "Microphone off · turn it on from the bear\u{2019}s menu";
    assert_eq!(says(At::Resting, Mode::Off, works()), same(off));
    assert_eq!(says(At::Resting, Mode::Hotkey, works()), ("Press Ctrl+` to dictate".into(), "Press Ctrl+` to dictate\nTidying: off".into()));
    assert_eq!(says(At::Resting, Mode::Hotkey, unknown()), ("Click the bear to dictate".into(), "Click the bear to dictate\nTidying: off".into()));
    let (_, asleep) = says(At::Resting, Mode::Always, works());
    assert_eq!(asleep, "Asleep · say \u{201C}bear, wake up\u{201D} or press Ctrl+`\nTidying: off");
    let (pad, tip) = says(At::LoadFailed, Mode::Off, works());
    assert_eq!(pad, "Couldn\u{2019}t load · press Ctrl+` to try again");
    assert_eq!(tip, "no room for the model\nPress Ctrl+` to try again");
    assert_eq!(says(At::LoadFailed, Mode::Always, unknown()).0, "Couldn\u{2019}t load · click the bear to try again");
    assert_eq!(says(At::NotDownloaded, Mode::Off, works()), same(NOT_DOWNLOADED));
    assert_eq!(says(At::CantTypeIntoPad, Mode::Off, works()).0, off);
}

/// Choosing the pad, which gets the words whatever other apps take.
#[test]
fn the_pad_makes_a_press_useful_again() {
    let mut rig = arrive(At::CantType, Mode::Hotkey);
    let mut s = rig.w.settings.clone();
    s.destination = Destination::Pad;
    rig.w.apply(s);
    assert_eq!(rig.status().press, Press::Dictate);
}
