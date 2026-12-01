//! The microphone changed together with the mode, and the microphone test
//! ending after something else took over.

use super::State::{Asleep, Idle, Listening, MicOff};
use super::mic_rig::{BUILT_IN, ROOM, Rig, SPEECH, USB, devices_opened, hotkey, off, settings};
use crate::mic::fake;
use crate::settings::Settings;

const HEADSET: &str = "Headset";

/// Dictating by the hotkey, the microphone kept open.
fn dictating(settings: Settings) -> Rig {
    fake::devices(&[USB, HEADSET], Some(BUILT_IN));
    let mut rig = Rig::with(kept(settings));
    rig.until(Listening);
    rig
}

/// The same, stopped: the microphone is still open.
fn kept_open(settings: Settings) -> Rig {
    let mut rig = dictating(settings);
    rig.w.toggle();
    rig.finish();
    assert_eq!(rig.state(), Idle);
    assert!(rig.w.capture.is_some());
    rig
}

fn kept(mut settings: Settings) -> Settings {
    settings.keep_mic_open = true;
    settings
}

fn on_the_headset(rig: &Rig) {
    assert_eq!(devices_opened(), [USB, HEADSET]);
    assert!(rig.hears());
    assert!(!fake::opens()[0].running(), "the old one is let go of");
}

#[test]
fn always_listening_with_another_microphone() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.apply(kept(settings(HEADSET)));
    rig.answered();
    assert_eq!(rig.state(), Asleep);
    on_the_headset(&rig);
}

#[test]
fn always_listening_turned_on_with_another_microphone_while_dictating() {
    let mut rig = dictating(off(hotkey(USB)));
    fake::last().tail(SPEECH);
    rig.w.apply(kept(settings(HEADSET)));
    rig.answered();
    assert_eq!(rig.state(), Listening);
    on_the_headset(&rig);
}

#[test]
fn the_hotkey_with_another_microphone() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.apply(kept(settings(USB)));
    rig.answered();
    rig.w.apply(kept(hotkey(HEADSET)));
    rig.answered();
    rig.w.toggle();
    on_the_headset(&rig);
}

#[test]
fn another_microphone_with_a_switch_the_hotkey_has_no_use_for() {
    // Turning the microphone off is always listening's, and the settings
    // file can have both changed.
    let mut rig = kept_open(hotkey(USB));
    rig.w.apply(kept(off(hotkey(HEADSET))));
    assert_eq!(rig.state(), Idle);
    rig.w.toggle();
    on_the_headset(&rig);
}

#[test]
fn the_same_while_dictating_applies_after_the_dictation() {
    let mut rig = dictating(hotkey(USB));
    rig.w.apply(kept(off(hotkey(HEADSET))));
    assert_eq!((rig.state(), devices_opened()), (Listening, vec![USB.to_string()]));
    assert!(rig.hears());
    rig.w.toggle();
    rig.finish();
    rig.w.toggle();
    on_the_headset(&rig);
}

#[test]
fn no_longer_kept_open_with_a_switch_the_hotkey_has_no_use_for() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.apply(off(hotkey(USB)));
    assert!(rig.w.capture.is_none(), "still open");
}

#[test]
fn each_microphone_has_its_own_gain() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.gains.insert(HEADSET.into(), 4.0);
    rig.w.gain = 2.0;
    rig.w.settings.auto_gain = true;
    let mut both = kept(settings(HEADSET));
    both.auto_gain = true;
    rig.w.apply(both);
    rig.answered();
    assert!((rig.w.gain - 4.0).abs() < 1e-6, "{}", rig.w.gain);
    // And the pipeline's: it says the gain it used with what it heard.
    fake::last().send(SPEECH);
    rig.pump();
    rig.w.toggle();
    rig.until(Listening);
    fake::last().send(SPEECH);
    rig.pump();
    rig.w.toggle();
    rig.until(Asleep);
    assert!(rig.w.gain >= 4.0 / 1.5, "still the old microphone's: {}", rig.w.gain);
}

#[test]
fn off_with_another_microphone() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.apply(kept(off(settings(HEADSET))));
    assert_eq!(rig.state(), MicOff);
    assert!(rig.w.capture.is_none());
}

// ---- the microphone test --------------------------------------------------------

/// The hotkey's mode, with a microphone test listening.
fn testing() -> Rig {
    let mut rig = kept_open(hotkey(USB));
    rig.w.mic_test(true);
    assert_eq!(rig.state(), Listening);
    rig
}

#[test]
fn a_test_ends_what_it_started() {
    let mut rig = testing();
    assert!(rig.shows_test());
    rig.w.mic_test(false);
    assert!(!rig.shows_test());
    rig.finish();
    assert_eq!(rig.state(), Idle);
    assert!(!rig.hears());
}

/// Always listening is turned on during the test, which then ends.
fn always_listening_meanwhile(settings: Settings, state: super::State) {
    let mut rig = testing();
    rig.w.settings.microphone_on = state == Asleep;
    rig.w.apply(kept(settings));
    rig.answered();
    assert_eq!(rig.state(), state);
    let from = rig.published();
    rig.w.mic_test(false);
    assert!(rig.hears(), "it's deaf");
    for _ in 0..5 {
        fake::last().send(ROOM);
        rig.tick();
    }
    assert!(rig.hears());
    assert!(rig.states_since(from).iter().all(|s| *s == state), "{:?}", rig.states_since(from));
    assert_eq!((rig.w.episodes, rig.notices(), rig.w.ending), (0, 0, 0));
}

#[test]
fn a_test_ending_after_always_listening_was_turned_on_awake() {
    always_listening_meanwhile(settings(USB), Listening);
}

#[test]
fn a_test_ending_after_always_listening_was_turned_on() {
    always_listening_meanwhile(settings(USB), Asleep);
}

#[test]
fn a_test_ending_does_not_end_a_dictation_of_the_hotkeys() {
    let mut rig = testing();
    rig.w.toggle();
    rig.finish();
    rig.w.toggle();
    let from = rig.published();
    rig.w.mic_test(false);
    assert_eq!(rig.state(), Listening);
    assert!(rig.hears() && rig.published() == from);
}

#[test]
fn a_test_ending_after_the_microphone_went_does_not_end_the_next_dictation() {
    let mut rig = testing();
    rig.lose();
    rig.finish();
    rig.w.toggle();
    assert!(rig.hears());
    rig.w.mic_test(false);
    assert!(rig.hears());
    assert_eq!(rig.state(), Listening);
}

/// A test whose microphone opens and doesn't start.
fn does_not_start(mut rig: Rig) {
    fake::fail_starts(true);
    rig.w.mic_test(true);
    assert!(rig.w.capture.is_none(), "left open");
    assert_eq!((rig.state(), rig.notices()), (Idle, 1));
    assert!(!rig.w.testing && !rig.shows_test(), "there's a test, deaf");
    rig.w.mic_test(false);
    fake::fail_starts(false);
    rig.w.toggle();
    assert_eq!(rig.state(), Listening);
    assert!(rig.hears());
}

#[test]
fn a_test_that_does_not_start_leaves_nothing_open() {
    let mut rig = kept_open(hotkey(USB));
    rig.w.close_mic();
    does_not_start(rig);
}

#[test]
fn a_test_that_does_not_start_on_the_microphone_kept_open() {
    does_not_start(kept_open(hotkey(USB)));
}
