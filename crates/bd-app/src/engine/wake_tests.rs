//! The pipeline says it woke or went to sleep a little after it was told, or
//! heard it said. Here the engine reads that late: after the mode, the
//! microphone or the models changed.

use super::State::{Asleep, Cleaning, Idle, Listening, Loading, MicOff, Reconnecting};
use super::mic_rig::{AFTER, ASLEEP, BUILT_IN, PAUSE, ROOM, Rig, SPEECH, USB, hotkey, off, settings};
use super::{TICK, clock};
use crate::mic::fake;
use crate::settings::Settings;

fn asleep() -> Rig {
    let mut rig = Rig::awake();
    rig.w.toggle();
    rig.until(Asleep);
    rig.answered();
    rig
}

/// Woken, or sent to sleep, with that unread, and then the settings change.
/// Gives the states shown from the change on, once all is answered.
fn late(rig: &mut Rig, changes: &[Settings]) -> Vec<super::State> {
    rig.toggle_unread();
    let from = rig.published();
    for settings in changes {
        rig.w.apply(settings.clone());
    }
    rig.answered();
    rig.states_since(from)
}

// ---- the mode or the microphone switched -----------------------------------

#[test]
fn woken_as_the_mode_is_switched() {
    let mut rig = asleep();
    assert_eq!(late(&mut rig, &[hotkey(USB)]), [Cleaning, Idle]);
    assert!(!rig.hears());
}

#[test]
fn woken_as_the_microphone_is_turned_off() {
    let mut rig = asleep();
    assert_eq!(late(&mut rig, &[off(settings(USB))]), [Cleaning, MicOff]);
    assert!(rig.w.capture.is_none());
}

#[test]
fn asleep_as_the_mode_is_switched_and_the_hotkey_dictates() {
    let mut rig = Rig::awake();
    rig.toggle_unread();
    rig.w.apply(hotkey(USB));
    let from = rig.published();
    rig.w.toggle();
    rig.answered();
    assert_eq!(rig.states_since(from), [Listening]);
    assert!(rig.hears());
}

#[test]
fn asleep_as_the_microphone_is_turned_off_is_not_shown_again() {
    let mut rig = Rig::awake();
    assert_eq!(late(&mut rig, &[off(settings(USB))]), [Cleaning, MicOff]);
}

#[test]
fn woken_before_the_microphone_is_turned_off_and_on() {
    let mut rig = asleep();
    assert_eq!(late(&mut rig, &[off(settings(USB)), settings(USB)]), [Cleaning, Asleep, Listening]);
    assert!(rig.hears());
}

#[test]
fn asleep_before_the_microphone_is_turned_off_and_on() {
    let mut rig = Rig::awake();
    assert_eq!(late(&mut rig, &[off(settings(USB)), settings(USB)]), [Cleaning, Asleep, Listening]);
    assert!(rig.hears());
}

#[test]
fn woken_before_the_mode_is_switched_and_back() {
    // Always listening again, and nobody has woken it there.
    let mut rig = asleep();
    assert_eq!(late(&mut rig, &[hotkey(USB), settings(USB)]), [Cleaning, Asleep]);
    assert!(rig.hears());
}

#[test]
fn woken_again_after_all_that() {
    let mut rig = asleep();
    late(&mut rig, &[off(settings(USB)), settings(USB), hotkey(USB), settings(USB)]);
    assert_eq!(rig.state(), Asleep);
    rig.w.toggle();
    rig.until(Listening);
    rig.w.toggle();
    rig.until(Asleep);
}

// ---- the models loaded again -------------------------------------------------

/// Loads the models again: the states shown from there.
fn reload(rig: &mut Rig) -> Vec<super::State> {
    let from = rig.published();
    rig.loads();
    rig.w.request_reload();
    rig.take_load();
    rig.answered();
    // What was read late is shown first, for what it's worth.
    let states = rig.states_since(from);
    states.into_iter().skip_while(|s| *s != Loading).collect()
}

#[test]
fn woken_as_the_models_are_loaded_again() {
    let mut rig = asleep();
    rig.toggle_unread();
    assert_eq!(reload(&mut rig), [Loading, Listening]);
}

#[test]
fn asleep_as_the_models_are_loaded_again() {
    let mut rig = Rig::awake();
    rig.toggle_unread();
    assert_eq!(reload(&mut rig), [Loading, Asleep]);
}

#[test]
fn told_to_wake_and_not_answered_as_the_models_are_loaded_again() {
    let mut rig = asleep();
    rig.w.toggle();
    assert_eq!(reload(&mut rig), [Loading, Listening]);
}

#[test]
fn turned_on_with_other_models_after_dictating_by_the_hotkey() {
    // The reload waits for the hotkey's dictation to end, and the microphone
    // turned on with it is to be awake.
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::with(off(hotkey(USB)));
    rig.loads();
    rig.until(Listening);
    let mut on = settings(USB);
    on.models_dir = "/nonexistent/beardictate-other-models".into();
    rig.w.apply(on);
    rig.until(Loading);
    rig.take_load();
    rig.answered();
    assert_eq!(rig.state(), Listening);
    assert!(rig.hears());
}

// ---- another microphone, or it goes ------------------------------------------

#[test]
fn woken_as_another_microphone_is_chosen() {
    let mut rig = asleep();
    fake::devices(&[USB, "Headset"], Some(BUILT_IN));
    late(&mut rig, &[settings("Headset")]);
    assert_eq!(rig.state(), Listening);
    assert_eq!(fake::last().device, "Headset");
}

#[test]
fn asleep_as_another_microphone_is_chosen() {
    let mut rig = Rig::awake();
    fake::devices(&[USB, "Headset"], Some(BUILT_IN));
    late(&mut rig, &[settings("Headset")]);
    assert_eq!(rig.state(), Asleep);
}

#[test]
fn woken_before_the_microphone_was_turned_off_and_on_and_lost() {
    // What was read late woke the session before the one that was lost,
    // which was asleep.
    let mut rig = asleep();
    rig.toggle_unread();
    rig.w.apply(hotkey(USB));
    rig.w.apply(settings(USB));
    lose(&mut rig);
    assert_eq!(rig.state(), Reconnecting);
    rig.answered();
    rig.tick();
    fake::last().send(ROOM);
    rig.pump();
    rig.answered();
    assert_eq!(rig.state(), Asleep);
}

#[test]
fn woken_just_before_the_microphone_was_lost_still_comes_back_awake() {
    let mut rig = asleep();
    rig.toggle_unread();
    lose(&mut rig);
    rig.answered();
    rig.tick();
    fake::last().send(ROOM);
    rig.pump();
    rig.answered();
    assert_eq!(rig.state(), Listening);
}

/// "Wake up" and "go to sleep" as the recognizer would have them: told, and
/// unasked as far as the engine knows.
fn told(rig: &mut Rig, awake: bool, unread: usize) {
    rig.w.pipeline.as_ref().expect("a pipeline").set_awake(awake);
    rig.unread(unread);
}

/// The state it comes back in.
fn back(rig: &mut Rig) -> super::State {
    rig.answered();
    rig.tick();
    fake::last().send(ROOM);
    rig.pump();
    rig.answered();
    rig.settle();
    rig.state()
}

#[test]
fn woken_and_asleep_again_just_before_the_microphone_was_lost() {
    let mut rig = asleep();
    told(&mut rig, true, 1);
    told(&mut rig, false, 2);
    lose(&mut rig);
    assert_eq!(back(&mut rig), Asleep);
}

#[test]
fn asleep_just_before_the_microphone_was_lost_comes_back_asleep() {
    let mut rig = Rig::awake();
    told(&mut rig, false, 1);
    lose(&mut rig);
    assert_eq!(back(&mut rig), Asleep);
}

#[test]
fn asleep_and_woken_again_just_before_the_microphone_was_lost() {
    let mut rig = Rig::awake();
    told(&mut rig, false, 1);
    told(&mut rig, true, 2);
    lose(&mut rig);
    assert_eq!(back(&mut rig), Listening);
}

#[test]
fn awake_when_the_microphone_was_lost_comes_back_awake() {
    let mut rig = Rig::awake();
    lose(&mut rig);
    assert_eq!(back(&mut rig), Listening);
}

/// The microphone goes, and the engine hears that before the pipeline.
fn lose(rig: &mut Rig) {
    fake::last().lose();
    let events = rig.w.capture.as_ref().expect("open").events();
    let gone = events.try_iter().find(|e| matches!(e, bd_audio::CaptureEvent::Error(_)));
    rig.w.on_audio(gone.expect("the microphone says it's lost"));
}

// ---- audio back before that is read ------------------------------------------

/// Audio comes again, and the engine has read nothing from the pipeline since
/// the microphone went.
fn audio_back(rig: &mut Rig) {
    clock::testing::advance(TICK);
    rig.w.on_tick();
    rig.say(ROOM);
    assert!(!rig.w.reconnecting(), "it isn't back");
}

/// Dictation the recognizer is held at, so that what comes after waits.
fn busy(rig: &mut Rig) {
    rig.models.hold_asr();
    rig.say(SPEECH);
    rig.say(PAUSE);
    let started = std::time::Instant::now();
    while !rig.models.asr_held() {
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "never recognizing");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// As it's then, with nothing left to say; what's typed.
fn then(mut rig: Rig) -> (super::State, String) {
    rig.models.release_asr();
    rig.answered();
    let text = rig.jobs().into_iter().map(|job| match job {
        super::inject::TypeJob::Type(text, _) => text,
        super::inject::TypeJob::Erase(text) => panic!("erased {text:?}"),
    });
    let text = text.collect::<String>().trim().to_string();
    assert_eq!(rig.w.is_awake(), rig.state() == Listening, "{text:?}");
    (rig.state(), text)
}

fn said(rig: &Rig, awake: bool) {
    rig.w.pipeline.as_ref().expect("a pipeline").set_awake(awake);
}

#[test]
fn asleep_before_the_microphone_went_and_read_after_it_is_back() {
    let mut rig = Rig::awake();
    told(&mut rig, false, 1);
    lose(&mut rig);
    audio_back(&mut rig);
    assert_eq!(then(rig).0, Asleep);

    // Not even recognized as it's back.
    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    audio_back(&mut rig);
    rig.say(ASLEEP);
    assert_eq!(then(rig), (Asleep, "It was late.".into()));
}

#[test]
fn a_wake_after_that_sleep_still_wakes() {
    // Said once it's back.
    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    audio_back(&mut rig);
    said(&rig, true);
    rig.say(AFTER);
    rig.say(PAUSE);
    rig.models.release_asr();
    rig.until(Listening);
    let text = rig.typed() + &rig.typed();
    assert_eq!(text.trim(), "It was late. The end.");
    assert_eq!(then(rig).0, Listening);

    // The hotkey, while it's away, and once it's back.
    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    rig.w.toggle();
    rig.say(ROOM);
    assert!(!rig.w.reconnecting());
    assert_eq!(then(rig).0, Listening);

    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    audio_back(&mut rig);
    rig.w.toggle();
    assert_eq!(then(rig).0, Listening);

    // Pressed again: asleep, as it was.
    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    audio_back(&mut rig);
    rig.w.set_awake(false);
    assert_eq!(then(rig).0, Asleep);
}

#[test]
fn awake_before_the_microphone_went_and_read_after_it_is_back() {
    // What's said as soon as it's back is typed.
    let mut rig = Rig::awake();
    busy(&mut rig);
    lose(&mut rig);
    audio_back(&mut rig);
    rig.say(AFTER);
    rig.say(PAUSE);
    rig.models.release_asr();
    let text = rig.typed() + &rig.typed();
    assert_eq!(text.trim(), "It was late. The end.");
    assert_eq!(then(rig).0, Listening);

    // Woken just before.
    let mut rig = asleep();
    rig.toggle_unread();
    lose(&mut rig);
    audio_back(&mut rig);
    rig.until(Listening);
    assert_eq!(then(rig).0, Listening);
}

#[test]
fn asleep_before_the_microphone_went_twice() {
    let mut rig = Rig::awake();
    busy(&mut rig);
    said(&rig, false);
    lose(&mut rig);
    audio_back(&mut rig);
    lose(&mut rig);
    audio_back(&mut rig);
    assert_eq!(then(rig).0, Asleep);
}

#[test]
fn the_models_loaded_again_while_it_is_away() {
    // The new pipeline wasn't suspended: the episode says what it was.
    for (awake, state) in [(true, Listening), (false, Asleep)] {
        let mut rig = if awake { Rig::awake() } else { asleep() };
        rig.loads();
        lose(&mut rig);
        rig.answered();
        rig.w.request_reload();
        rig.take_load();
        audio_back(&mut rig);
        assert_eq!(then(rig).0, state);
    }
}

#[test]
fn turned_on_while_it_is_away_comes_back_awake() {
    let mut rig = asleep();
    lose(&mut rig);
    rig.answered();
    rig.w.stand_by(true);
    audio_back(&mut rig);
    assert_eq!(then(rig).0, Listening);
}
