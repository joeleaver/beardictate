//! A test that isn't hearing anything, and won't by itself, isn't on: it's
//! refused, saying why, or it ends, and dictation after it is typed in full.
//! One whose microphone is being got back, or that's heard on another, goes
//! on. And "go to sleep" said before the microphone went holds through a
//! load begun before the pipeline says so.

use std::time::Duration;

use bd_pipeline::Event;

use super::State::{Asleep, Listening, MicOff, Reconnecting};
use super::inject::TypeJob;
use super::mic_rig::{AFTER, BUILT_IN, PAUSE, ROOM, Rig, SPEECH, TEST, USB, hotkey, off};
use crate::mic::fake;
use crate::settings::Settings;

const HEADSET: &str = "Headset";

/// Dictating by the hotkey, not now.
fn by_hotkey() -> Rig {
    fake::devices(&[USB, HEADSET], Some(BUILT_IN));
    let mut rig = Rig::with(hotkey(USB));
    rig.loads();
    rig.say(ROOM);
    rig.until(Listening);
    rig.w.toggle();
    rig.finish();
    rig
}

/// Always listening, awake.
fn awake() -> Rig {
    let mut rig = Rig::awake();
    fake::devices(&[USB, HEADSET], Some(BUILT_IN));
    rig.loads();
    rig
}

fn switched(rig: &mut Rig, how: impl Fn(&mut Settings)) {
    let mut s = rig.w.settings.clone();
    how(&mut s);
    rig.w.apply(s);
}

/// A test is on, and the page says so.
fn testing(rig: &Rig, why: &str) {
    assert!(rig.w.testing && rig.shows_test(), "{why}: no test");
}

/// No test is on, and the page says so.
fn none(rig: &Rig, why: &str) {
    assert!(!rig.w.testing, "{why}: the test is still on");
    assert!(!rig.shows_test(), "{why}: the page shows a test");
}

/// No test, and a notification said why.
fn refused(rig: &Rig, why: &str) {
    none(rig, why);
    assert!(rig.w.notifier.shown.contains(&"mic-test"), "{why}: nothing said why");
}

/// Dictates `The end.` from however it is now, and gives all that was typed,
/// none of it the test's.
fn the_end(rig: &mut Rig) -> String {
    rig.answered();
    if rig.w.listening_since.is_none() {
        rig.w.toggle();
        rig.until(Listening);
        rig.answered();
    }
    rig.say(AFTER);
    rig.w.toggle();
    rig.answered();
    rig.finish();
    let mut page = String::new();
    for job in rig.jobs() {
        match job {
            TypeJob::Type(text, _) => {
                assert!(!text.contains("three"), "the test's words were typed: {text:?}");
                page.push_str(&text);
            }
            TypeJob::Erase(text) => panic!("erased {text:?}"),
        }
    }
    page.trim().to_string()
}

// ---- it ends ------------------------------------------------------------------

#[test]
fn the_hotkey_ends_a_test_whose_dictation_it_stops() {
    let mut rig = by_hotkey();
    rig.w.mic_test(true);
    testing(&rig, "started");
    rig.say(TEST);
    rig.w.toggle();
    none(&rig, "the hotkey stopped what it heard");
    assert_eq!(the_end(&mut rig), "The end.");

    // A dictation it began during.
    let mut rig = by_hotkey();
    rig.w.toggle();
    rig.say(SPEECH);
    rig.w.mic_test(true);
    rig.say(TEST);
    rig.w.toggle();
    none(&rig, "the hotkey stopped the dictation it heard");
    assert_eq!(the_end(&mut rig), "It was late. The end.");
}

#[test]
fn a_lost_microphone_ends_a_test_by_the_hotkey() {
    let mut rig = by_hotkey();
    rig.w.mic_test(true);
    rig.say(TEST);
    rig.lose();
    none(&rig, "lost");
    assert_eq!(the_end(&mut rig), "The end.");
}

#[test]
fn turning_the_microphone_off_ends_a_test() {
    let mut rig = awake();
    rig.w.mic_test(true);
    rig.say(TEST);
    switched(&mut rig, |s| s.microphone_on = false);
    none(&rig, "off");
    rig.answered();
    assert_eq!(rig.state(), MicOff);
    switched(&mut rig, |s| s.microphone_on = true);
    assert_eq!(the_end(&mut rig), "The end.");
}

#[test]
fn switching_to_the_hotkey_ends_a_test() {
    let mut rig = awake();
    rig.w.mic_test(true);
    rig.say(TEST);
    switched(&mut rig, |s| s.voice_wake = false);
    none(&rig, "nothing listens by the hotkey");
    assert_eq!(the_end(&mut rig), "The end.");
}

#[test]
fn a_load_that_fails_ends_a_test() {
    let mut rig = awake();
    rig.w.mic_test(true);
    rig.begin_load();
    testing(&rig, "the models load again: it listens once they have");
    rig.fail_load();
    none(&rig, "failed");
    rig.w.request_reload();
    rig.take_load();
    assert_eq!(the_end(&mut rig), "The end.");
}

// ---- it's refused ---------------------------------------------------------------

#[test]
fn a_test_asked_for_with_the_microphone_off_is_refused() {
    let mut rig = awake();
    switched(&mut rig, |s| s.microphone_on = false);
    rig.answered();
    rig.w.mic_test(true);
    refused(&rig, "off");
    // Turned on from the tray, it wakes, and types.
    switched(&mut rig, |s| s.microphone_on = true);
    rig.until(Listening);
    assert_eq!(the_end(&mut rig), "The end.");
}

#[test]
fn a_test_asked_for_while_the_models_load_is_refused() {
    for always in [false, true] {
        let mut rig = if always { awake() } else { by_hotkey() };
        rig.begin_load();
        rig.w.mic_test(true);
        refused(&rig, &format!("always listening {always}"));
        rig.finish_load();
        rig.answered();
        assert_eq!(the_end(&mut rig), "The end.", "always listening {always}");
    }
}

#[test]
fn a_test_asked_for_after_a_failed_load_is_refused() {
    for always in [false, true] {
        let mut rig = if always { awake() } else { by_hotkey() };
        rig.begin_load();
        rig.fail_load();
        rig.w.mic_test(true);
        refused(&rig, &format!("always listening {always}"));
        rig.w.request_reload();
        rig.take_load();
        assert_eq!(the_end(&mut rig), "The end.", "always listening {always}");
    }
}

/// The notification's text: a cause, or only what to do.
#[test]
fn a_refused_test_says_what_to_do() {
    let mut rig = awake();
    rig.begin_load();
    rig.w.on_loaded(Err(super::load::NOT_DOWNLOADED.into()));
    assert_eq!(rig.w.why_untestable(), "Download the speech model in Settings.");
    rig.begin_load();
    rig.fail_load();
    assert_eq!(rig.w.why_untestable(), "The speech model didn\u{2019}t load: no room for the model");
    // The menu doesn't offer the microphone until they load.
    rig.w.apply(off(rig.w.settings.clone()));
    assert_eq!(rig.w.why_untestable(), "The speech model didn\u{2019}t load: no room for the model");
}

#[test]
fn a_test_whose_microphone_doesnt_start_is_refused() {
    let mut rig = awake();
    // Gone, with nothing to fall back on.
    fake::devices(&[], None);
    rig.lose();
    assert_eq!(rig.state(), Reconnecting);
    rig.w.mic_test(true);
    refused(&rig, "nothing opened");
    fake::devices(&[USB], Some(BUILT_IN));
    rig.tick_while(|w| w.capture.is_none());
    rig.say(ROOM);
    rig.answered();
    assert_eq!(the_end(&mut rig), "The end.");
}

#[test]
fn two_clicks_on_test_end_with_none() {
    let mut rig = by_hotkey();
    rig.w.toggle_mic_test();
    rig.w.toggle_mic_test();
    none(&rig, "clicked twice");
    assert_eq!(the_end(&mut rig), "The end.");
}

// ---- it goes on -----------------------------------------------------------------

/// The test hears what's said now, and types none of it; ended, dictation
/// after it is typed.
fn still_testing(mut rig: Rig, why: &str) {
    testing(&rig, why);
    rig.say(TEST);
    rig.say(PAUSE);
    rig.w.mic_test(false);
    none(&rig, why);
    assert_eq!(the_end(&mut rig), "The end.", "{why}");
}

#[test]
fn a_test_goes_on_while_its_microphone_is_got_back() {
    let mut rig = awake();
    rig.w.mic_test(true);
    rig.lose();
    testing(&rig, "reconnecting");
    rig.tick_while(|w| w.capture.is_none());
    rig.say(ROOM);
    rig.answered();
    assert_eq!(rig.state(), Listening);
    still_testing(rig, "back");
}

#[test]
fn a_test_goes_on_on_another_microphone() {
    for always in [false, true] {
        let mut rig = if always { awake() } else { by_hotkey() };
        rig.w.mic_test(true);
        switched(&mut rig, |s| s.microphone = HEADSET.into());
        rig.answered();
        still_testing(rig, &format!("another microphone, always listening {always}"));
    }
}

#[test]
fn a_test_goes_on_asleep_and_into_always_listening() {
    let mut rig = awake();
    rig.w.mic_test(true);
    rig.w.toggle();
    rig.until(Asleep);
    still_testing(rig, "asleep");

    let mut rig = by_hotkey();
    rig.w.mic_test(true);
    switched(&mut rig, |s| s.voice_wake = true);
    rig.answered();
    assert!(rig.w.standby, "listening");
    still_testing(rig, "always listening");
}

// ---- asleep before the microphone went, and a load ---------------------------

/// Awake; "go to sleep" said, the microphone lost and back before that's
/// recognized; then everything the pipeline says up to the end of the
/// session the loss ended. Its answer to being told to be as it was
/// ([`Event::StayedAsleep`]) is still to be read, or said.
fn slept_and_back() -> Rig {
    let mut rig = awake();
    rig.models.hold_asr();
    rig.say(SPEECH);
    rig.say(PAUSE);
    let started = std::time::Instant::now();
    while !rig.models.asr_held() {
        assert!(started.elapsed() < Duration::from_secs(10), "never recognizing");
        std::thread::sleep(Duration::from_millis(1));
    }
    rig.w.pipeline.as_ref().expect("a pipeline").set_awake(false);
    fake::last().lose();
    rig.say(ROOM);
    assert!(rig.w.reconnecting(), "lost");
    rig.tick();
    rig.say(ROOM);
    assert!(!rig.w.reconnecting() && rig.w.resuming, "back, and resuming");
    rig.models.release_asr();
    let events = rig.w.pipeline.as_ref().expect("a pipeline").events().clone();
    for _ in 0..100 {
        let event = events.recv_timeout(Duration::from_secs(10)).expect("the session ends");
        let ended = matches!(event, Event::SessionEnded);
        rig.w.on_pipeline(event);
        if ended {
            return rig;
        }
    }
    panic!("the session never ended");
}

#[test]
fn asleep_before_the_microphone_went_holds_through_a_load() {
    let mut rig = slept_and_back();
    assert!(!rig.w.is_awake(), "a load now would wake it");
    rig.w.request_reload();
    rig.take_load();
    rig.answered();
    assert_eq!(rig.state(), Asleep);
    assert_eq!(the_end(&mut rig), "It was late. The end.");
}

#[test]
fn a_wake_after_that_still_wakes() {
    let mut rig = slept_and_back();
    rig.w.toggle();
    rig.answered();
    assert_eq!(rig.state(), Listening);
    rig.w.request_reload();
    rig.take_load();
    rig.answered();
    assert_eq!(rig.state(), Listening, "the load keeps it awake");
}
