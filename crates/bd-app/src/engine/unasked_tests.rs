//! What reaches the typing side when something changes with speech on its
//! way there: what was dictated, and nothing said asleep or in a test.

use std::time::{Duration, Instant};

use super::State::{Asleep, Listening};
use super::inject::TypeJob;
use super::mic_rig::{AFTER, ASLEEP, BUILT_IN, Models, PAUSE, ROOM, Rig, SPEECH, TEST, USB, hotkey, settings};
use crate::mic::fake;
use crate::settings::Settings;

const HEADSET: &str = "Headset";

/// How it listens, and whether what's said then is to be typed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    Asleep,
    Awake,
    /// Dictating by the hotkey.
    Hotkey,
    /// A test: awake, asleep, one that listens by itself, and one during a
    /// dictation by the hotkey.
    TestAwake,
    TestAsleep,
    Test,
    TestHotkey,
}

/// How far what was said has come.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Saying,
    Recognizing,
    Cleaning,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    Nothing,
    Mode,
    ModeTwice,
    Off,
    Microphone,
    ModeAndMicrophone,
    Words,
    WordsAndMode,
    Lost,
    Hotkey,
    Reload,
    Test,
}

use Change::{Lost, Microphone, ModeAndMicrophone, ModeTwice, Nothing, Off, Reload, Words, WordsAndMode};

const CHANGES: [Change; 12] =
    [Nothing, Change::Mode, ModeTwice, Off, Microphone, ModeAndMicrophone, Words, WordsAndMode, Lost, Change::Hotkey, Reload, Change::Test];

impl Doing {
    fn test(self) -> bool {
        matches!(self, Doing::TestAwake | Doing::TestAsleep | Doing::Test | Doing::TestHotkey)
    }

    fn start(self, models: Models) -> Rig {
        let always = matches!(self, Doing::Asleep | Doing::Awake | Doing::TestAwake | Doing::TestAsleep);
        fake::devices(&[USB, HEADSET], Some(BUILT_IN));
        let mut rig = Rig::with_models(if always { settings(USB) } else { hotkey(USB) }, models);
        rig.loads();
        rig.say(ROOM);
        rig.answered();
        rig.until(Listening);
        match self {
            Doing::Asleep | Doing::TestAsleep => {
                rig.w.toggle();
                rig.until(Asleep);
            }
            Doing::Test => {
                rig.w.toggle();
                rig.finish();
            }
            _ => {}
        }
        rig.answered();
        if self.test() {
            rig.w.mic_test(true);
        }
        rig
    }

    fn voice(self) -> f32 {
        match self {
            Doing::Asleep => ASLEEP,
            Doing::Awake | Doing::Hotkey => SPEECH,
            _ => TEST,
        }
    }
}

fn wait(what: &str, so: impl Fn() -> bool) {
    let started = Instant::now();
    while !so() {
        assert!(started.elapsed() < Duration::from_secs(10), "never {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn speak(rig: &mut Rig, voice: f32, way: Way) {
    match way {
        Way::Saying => rig.say(voice),
        Way::Recognizing => {
            rig.models.hold_asr();
            rig.say(voice);
            rig.say(PAUSE);
            wait("recognizing", || rig.models.asr_held());
        }
        Way::Cleaning => {
            rig.models.hold();
            rig.say(voice);
            rig.say(PAUSE);
            if voice == SPEECH {
                wait("cleaning", || rig.models.held());
            } else {
                // It isn't to come to the model at all.
                rig.unread(1);
            }
        }
    }
}

fn switched(rig: &mut Rig, how: impl Fn(&mut Settings)) {
    let mut s = rig.w.settings.clone();
    how(&mut s);
    rig.w.apply(s);
}

fn change(rig: &mut Rig, change: Change) {
    let mode = |s: &mut Settings| s.voice_wake = !s.voice_wake;
    let other = |s: &mut Settings| s.microphone = HEADSET.into();
    match change {
        Nothing => {}
        Change::Mode => switched(rig, mode),
        ModeTwice => {
            switched(rig, mode);
            switched(rig, mode);
        }
        Off => switched(rig, |s| s.microphone_on = false),
        Microphone => switched(rig, other),
        ModeAndMicrophone => switched(rig, |s| {
            mode(s);
            other(s);
        }),
        Words => switched(rig, |s| s.blank_line_paragraphs = !s.blank_line_paragraphs),
        WordsAndMode => switched(rig, |s| {
            mode(s);
            s.blank_line_paragraphs = !s.blank_line_paragraphs;
        }),
        Lost => rig.lose(),
        Change::Hotkey => rig.w.toggle(),
        Reload => rig.w.request_reload(),
        Change::Test => {
            let on = !rig.w.testing;
            rig.w.mic_test(on);
        }
    }
}

/// Nothing is held, and all of it is taken in.
fn let_go(rig: &mut Rig) {
    rig.models.release_asr();
    rig.models.release();
    let started = Instant::now();
    loop {
        assert!(started.elapsed() < Duration::from_secs(20), "never done");
        rig.answered();
        if rig.w.loading.is_some() {
            rig.take_load();
        } else if rig.w.reconnecting() {
            rig.tick();
            if rig.w.capture.is_some() {
                rig.say(ROOM);
            }
        } else {
            return;
        }
    }
}

/// Dictating, from however it is now, `The end.`
fn say_the_end(rig: &mut Rig) {
    switched(rig, |s| s.microphone_on = true);
    let_go(rig);
    if rig.w.listening_since.is_none() {
        if rig.w.standby {
            // An utterance under way as it's woken is typed whole.
            rig.say(PAUSE);
        }
        rig.w.toggle();
        rig.until(Listening);
        rig.answered();
    }
    rig.say(AFTER);
    rig.w.toggle();
    let_go(rig);
    rig.finish();
}

/// The text typed, with what was taken back gone; nothing of what wasn't to
/// be typed, even for a moment.
fn page(rig: &Rig, name: &str) -> String {
    let mut page = String::new();
    for job in rig.jobs() {
        match job {
            TypeJob::Type(text, _) => {
                assert!(!text.contains("phone") && !text.contains("three"), "{name}: typed {text:?}");
                page.push_str(&text);
            }
            TypeJob::Erase(text) => {
                assert!(page.ends_with(&text), "{name}: erased {text:?} from {page:?}");
                page.truncate(page.len() - text.len());
            }
        }
    }
    page.trim().to_string()
}

fn run(doing: Doing, way: Way, what: Change, live: bool) -> Option<String> {
    let name = format!("{doing:?}, {way:?}, {what:?}{}", if live { ", live" } else { "" });
    // The rig goes with it: one that fails lets go of the models it held.
    let checked = std::panic::catch_unwind(|| {
        let mut rig = doing.start(Models::of(!live, live));
        speak(&mut rig, doing.voice(), way);
        change(&mut rig, what);
        if rig.w.testing {
            // Ended with it still on its way; or begun by the change.
            rig.w.mic_test(false);
        }
        let_go(&mut rig);
        say_the_end(&mut rig);
        page(&rig, &name)
    });
    let page = match checked {
        Ok(page) => page,
        Err(e) => return Some(e.downcast_ref::<String>().cloned().unwrap_or(name)),
    };
    let dictated = !doing.test() && doing != Doing::Asleep;
    // Always listening's reload is at once: what it was doing goes with it.
    let lost = what == Reload && doing == Doing::Awake;
    let wanted = if dictated && !lost { "It was late. The end." } else { "The end." };
    // Live, its first words may have been typed before.
    let right = page == wanted || (lost && live && page.starts_with("It was") && page.ends_with("The end."));
    (!right).then(|| format!("{name}: {page:?}, not {wanted:?}"))
}

fn every(doing: &[Doing], way: Way) {
    let mut wrong = Vec::new();
    for doing in doing {
        for what in CHANGES {
            for live in [false, true] {
                // An utterance under way as the hotkey wakes it is typed
                // whole: a first word said just before isn't to be lost.
                if (*doing, way, what) == (Doing::Asleep, Way::Saying, Change::Hotkey) {
                    continue;
                }
                // A streaming recognizer's live text isn't cleaned first.
                if !(live && way == Way::Cleaning) {
                    wrong.extend(run(*doing, way, what, live));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

const TESTS: [Doing; 4] = [Doing::TestAwake, Doing::TestAsleep, Doing::Test, Doing::TestHotkey];

#[test]
fn said_asleep_as_something_changes() {
    every(&[Doing::Asleep], Way::Saying);
}

#[test]
fn said_asleep_and_not_recognized_as_something_changes() {
    every(&[Doing::Asleep], Way::Recognizing);
}

#[test]
fn said_awake_as_something_changes() {
    every(&[Doing::Awake, Doing::Hotkey], Way::Saying);
}

#[test]
fn said_awake_and_not_recognized_as_something_changes() {
    every(&[Doing::Awake, Doing::Hotkey], Way::Recognizing);
}

#[test]
fn said_awake_and_not_cleaned_as_something_changes() {
    every(&[Doing::Awake, Doing::Hotkey], Way::Cleaning);
}

#[test]
fn recognized_asleep_or_in_a_test_as_something_changes() {
    every(&[Doing::Asleep, Doing::TestAwake, Doing::TestAsleep, Doing::Test, Doing::TestHotkey], Way::Cleaning);
}

#[test]
fn said_in_a_test_as_something_changes_and_it_ends() {
    every(&TESTS, Way::Saying);
}

#[test]
fn said_in_a_test_and_not_recognized_as_something_changes_and_it_ends() {
    every(&TESTS, Way::Recognizing);
}

#[test]
fn said_before_a_test_in_it_and_after_it() {
    for (doing, live) in [(Doing::Awake, false), (Doing::Hotkey, false), (Doing::Awake, true), (Doing::Hotkey, true)] {
        let mut rig = doing.start(Models::of(false, live));
        rig.say(SPEECH);
        rig.w.mic_test(true);
        rig.say(TEST);
        rig.w.mic_test(false);
        rig.say(AFTER);
        rig.w.toggle();
        let_go(&mut rig);
        rig.finish();
        assert_eq!(page(&rig, "a test"), "It was late. The end.", "{doing:?}, live {live}");
    }
}

#[test]
fn a_tests_last_words_unread_as_it_ends() {
    for doing in TESTS {
        let mut rig = doing.start(Models::default());
        // In the microphone's queue, and in its last chunk as it stops.
        fake::last().send(TEST);
        if doing == Doing::Test {
            fake::last().tail(TEST);
        }
        rig.w.mic_test(false);
        let_go(&mut rig);
        say_the_end(&mut rig);
        assert_eq!(page(&rig, "a test"), "The end.", "{doing:?}");
    }
}

#[test]
fn the_hotkey_ends_a_test_and_dictates_after_it() {
    let mut rig = Doing::Test.start(Models::default());
    rig.say(TEST);
    rig.w.toggle();
    assert!(!rig.w.testing && !rig.shows_test(), "the test heard only what the hotkey stopped");
    rig.w.toggle();
    rig.say(AFTER);
    rig.w.toggle();
    let_go(&mut rig);
    rig.finish();
    assert_eq!(page(&rig, "a test"), "The end.");
}

#[test]
fn a_test_going_on_as_the_models_are_loaded_again() {
    let mut rig = Doing::TestAwake.start(Models::default());
    rig.w.request_reload();
    let_go(&mut rig);
    rig.say(TEST);
    rig.w.mic_test(false);
    say_the_end(&mut rig);
    assert_eq!(page(&rig, "a test"), "The end.");
}

// ---- whose gain ---------------------------------------------------------------

/// Automatic gain, at which the old microphone's last sentence (two seconds,
/// loud) teaches.
fn learning(doing: Doing) -> Rig {
    let mut rig = doing.start(Models::default());
    rig.w.gains.insert(USB.into(), 1.2);
    rig.w.gains.insert(HEADSET.into(), 1.5);
    switched(&mut rig, |s| s.auto_gain = true);
    for _ in 0..63 {
        rig.say(0.15);
    }
    rig
}

fn gains(rig: &Rig) -> (f32, f32) {
    (rig.w.gains[USB], rig.w.gains[HEADSET])
}

fn is_the_old_ones(mut rig: Rig, why: &str) {
    let_go(&mut rig);
    let (old, new) = gains(&rig);
    assert!(old < 1.19, "{why}: the old one's wasn't learned ({old})");
    assert!((new - 1.5).abs() < 1e-6, "{why}: the new one's is {new}");
    assert!((rig.w.gain - 1.5).abs() < 1e-6, "{why}: {} in use", rig.w.gain);
}

#[test]
fn the_old_microphones_last_sentence_teaches_its_own_gain() {
    let mut rig = learning(Doing::Awake);
    change(&mut rig, Microphone);
    is_the_old_ones(rig, "being said");

    let mut rig = learning(Doing::Awake);
    rig.models.hold_asr();
    rig.say(PAUSE);
    wait("recognizing", || rig.models.asr_held());
    change(&mut rig, Microphone);
    is_the_old_ones(rig, "being recognized");

    let mut rig = learning(Doing::Awake);
    rig.say(PAUSE);
    rig.unread(1);
    change(&mut rig, Microphone);
    is_the_old_ones(rig, "unread");

    let mut rig = learning(Doing::Awake);
    change(&mut rig, ModeAndMicrophone);
    is_the_old_ones(rig, "with the mode");

    let mut rig = learning(Doing::Hotkey);
    change(&mut rig, Microphone);
    assert!((rig.w.starting_gain() - 1.2).abs() < 1e-6, "dictating on the old one, at {}", rig.w.starting_gain());
    rig.w.toggle();
    is_the_old_ones(rig, "dictating by the hotkey");
}
