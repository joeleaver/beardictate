//! Dictations following one another, and what ends them: stopping, the
//! microphone switched or changed, models loading.

use std::time::{Duration, Instant};

use bd_pipeline::Event;

use super::{Problem, State};
use super::mic_rig::{BUILT_IN, ROOM, Rig, SPEECH, USB, devices_opened, hotkey, off, settings};
use crate::mic::fake;
use crate::settings::Settings;

const HEADSET: &str = "Headset";

/// Dictating by the hotkey.
fn dictating(settings: Settings) -> Rig {
    fake::devices(&[USB, HEADSET], Some(BUILT_IN));
    let mut rig = Rig::with(settings);
    rig.until(State::Listening);
    assert!(rig.hears());
    rig
}

/// Takes in what the microphone sent, and nothing the pipeline says.
fn audio(rig: &mut Rig) {
    for _ in 0..1000 {
        let Some(e) = rig.w.capture.as_ref().and_then(|c| c.events().try_recv().ok()) else { return };
        rig.w.on_audio(e);
    }
    panic!("audio keeps coming");
}

/// Waits for the end of a dictation, without the engine hearing of it.
fn ended(rig: &Rig) -> Event {
    let events = rig.w.pipeline.as_ref().unwrap().events().clone();
    let started = Instant::now();
    loop {
        match events.recv_timeout(Duration::from_secs(5)) {
            Ok(Event::SessionEnded) => return Event::SessionEnded,
            Ok(_) => assert!(started.elapsed() < Duration::from_secs(5), "the dictation didn't end"),
            Err(e) => panic!("the dictation didn't end: {e}"),
        }
    }
}

/// Dictates once more: it's heard and typed, and ends.
fn works(rig: &mut Rig) {
    if rig.w.listening_since.is_none() {
        rig.w.toggle();
    }
    rig.until(State::Listening);
    assert!(rig.hears(), "deaf");
    fake::last().send(SPEECH);
    rig.pump();
    rig.w.toggle();
    assert!(rig.typed().contains("It was late"));
    rig.finish();
    rig.settle();
    assert!(!rig.w.busy(), "left finishing");
}

// ---- stopping and starting again -----------------------------------------

#[test]
fn the_end_of_one_dictation_does_not_close_the_next_ones_microphone() {
    for keep_open in [false, true] {
        let mut by_hotkey = hotkey(USB);
        by_hotkey.keep_mic_open = keep_open;
        let mut rig = dictating(by_hotkey.clone());
        rig.w.apply(off(settings(USB)));
        audio(&mut rig);
        rig.w.apply(by_hotkey);
        rig.w.toggle();
        assert_eq!(rig.state(), State::Listening);
        rig.settle();
        rig.until(State::Listening);
        assert_eq!(rig.state(), State::Listening, "the first's end changes nothing");
        assert!(rig.hears(), "deaf");
        works(&mut rig);
        assert_eq!(rig.state(), State::Idle);
    }
}

#[test]
fn the_end_of_one_dictation_does_not_cut_the_next_ones_tail() {
    let mut rig = dictating(hotkey(USB));
    rig.w.apply(hotkey(HEADSET));
    rig.w.toggle();
    audio(&mut rig);
    let end = ended(&rig);
    rig.w.toggle();
    assert!(rig.hears());
    // Its only words are still in the device when it's stopped.
    fake::last().tail(SPEECH);
    rig.w.toggle();
    rig.w.on_pipeline(end);
    assert!(rig.typed().contains("It was late"));
    rig.until(State::Idle);
    rig.settle();
    assert_eq!(rig.state(), State::Idle);
    assert!(!rig.w.busy());
}

#[test]
fn it_is_finishing_until_the_last_dictation_has_ended() {
    let mut rig = dictating(hotkey(USB));
    rig.w.toggle();
    audio(&mut rig);
    let end = ended(&rig);
    rig.w.toggle();
    rig.w.toggle();
    audio(&mut rig);
    rig.w.reload_when_idle = true;
    rig.w.on_pipeline(end);
    assert!(rig.w.pipeline.is_some(), "a reload would lose what the second said");
    assert_eq!(rig.state(), State::Cleaning);
    rig.w.reload_when_idle = false;
    rig.until(State::Idle);
    rig.settle();
    assert_eq!(rig.state(), State::Idle);
}

#[test]
fn a_microphone_chosen_while_dictating_is_the_next_ones() {
    let mut rig = dictating(hotkey(USB));
    rig.w.apply(hotkey(HEADSET));
    assert!(rig.hears(), "not cut off");
    rig.w.toggle();
    // Before the first is finished.
    rig.w.toggle();
    assert_eq!(devices_opened(), [USB, HEADSET]);
    works(&mut rig);
}

#[test]
fn a_microphone_chosen_while_finishing_is_the_next_ones() {
    let mut kept = hotkey(USB);
    kept.keep_mic_open = true;
    let mut rig = dictating(kept.clone());
    rig.w.toggle();
    kept.microphone = HEADSET.into();
    rig.w.apply(kept);
    rig.w.toggle();
    assert_eq!(devices_opened(), [USB, HEADSET]);
    works(&mut rig);
}

#[test]
fn a_microphone_chosen_while_dictating_is_always_listenings() {
    let mut rig = dictating(hotkey(USB));
    rig.w.apply(hotkey(HEADSET));
    rig.w.apply(settings(HEADSET));
    rig.settle();
    assert_eq!(devices_opened(), [USB, HEADSET]);
    assert!(rig.hears());
}

#[test]
fn a_chosen_microphones_close_does_not_outlive_the_stream() {
    let mut rig = dictating(hotkey(USB));
    rig.w.apply(hotkey(HEADSET));
    rig.lose();
    rig.settle();
    rig.w.toggle();
    rig.settle();
    assert!(rig.hears(), "the next dictation's microphone");
    works(&mut rig);
}

#[test]
fn keeping_the_microphone_open_does_not_close_always_listenings() {
    let mut rig = Rig::awake();
    rig.w.voice_toggle();
    rig.until(State::Asleep);
    let mut kept = settings(USB);
    kept.keep_mic_open = !kept.keep_mic_open;
    rig.w.apply(kept);
    assert!(rig.hears(), "deaf, and not reconnecting");
}

#[test]
fn a_microphone_lost_as_the_dictation_stops_still_ends_it() {
    let mut rig = dictating(hotkey(USB));
    fake::last().tail(SPEECH);
    fake::last().lose();
    // Stopped before the loss is read.
    rig.w.toggle();
    assert!(rig.typed().contains("It was late"));
    rig.until(State::Idle);
    rig.settle();
    assert_eq!(rig.state(), State::Idle);
    works(&mut rig);
}

#[test]
fn a_microphone_that_does_not_answer_a_stop_is_closed() {
    let mut rig = dictating(hotkey(USB));
    fake::last().send(SPEECH);
    fake::last().never_stops();
    rig.w.toggle();
    assert!(rig.w.capture.is_none());
    assert!(rig.typed().contains("It was late"), "what came is typed");
    rig.until(State::Idle);
    rig.settle();
    assert_eq!(rig.state(), State::Idle);
    works(&mut rig);
}

// ---- models loading ------------------------------------------------------

#[test]
fn an_awake_reload_comes_back_awake() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.finish_load();
    rig.until(State::Listening);
    assert!(rig.hears());
}

/// The states shown as a load the engine starts takes its course: `meanwhile`
/// happens during it, and then all that comes of it.
fn states_of_a_reload(rig: &mut Rig, meanwhile: impl FnOnce(&mut Rig)) -> Vec<State> {
    let from = rig.published();
    rig.w.request_reload();
    meanwhile(rig);
    rig.take_load();
    rig.settle();
    rig.states_since(from)
}

#[test]
fn an_awake_reload_is_not_shown_asleep_on_the_way() {
    use State::*;
    let mut rig = Rig::awake();
    rig.loads();
    assert_eq!(states_of_a_reload(&mut rig, |_| ()), [Loading, Listening]);
    assert_eq!(states_of_a_reload(&mut rig, |r| r.w.toggle()), [Loading, Asleep]);
    assert_eq!(states_of_a_reload(&mut rig, |_| ()), [Loading, Asleep]);
    assert_eq!(states_of_a_reload(&mut rig, |r| r.w.toggle()), [Loading, Listening]);
    assert_eq!(states_of_a_reload(&mut rig, |r| r.w.apply(off(settings(USB)))), [Loading, MicOff]);
    // Turned on, it opens, and is awake, in one step.
    assert_eq!(states_of_a_reload(&mut rig, |r| r.w.apply(settings(USB))), [Loading, Listening]);
    assert!(rig.hears());
}

#[test]
fn the_first_load_goes_straight_to_listening() {
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::new(USB);
    rig.loads();
    rig.w.apply(off(settings(USB)));
    rig.until(State::MicOff);
    rig.w.start_on_load = true;
    assert_eq!(states_of_a_reload(&mut rig, |_| ()), [State::Loading, State::Listening]);
}

#[test]
fn an_awake_reload_that_fails_is_never_shown_awake() {
    let mut rig = Rig::awake();
    let from = rig.published();
    rig.w.request_reload();
    rig.take_load();
    rig.settle();
    assert_eq!(rig.states_since(from), [State::Loading, State::NeedsYou(Problem::NotDownloaded)]);
    assert!(!rig.w.is_awake());
}

#[test]
fn a_reload_that_cannot_open_the_microphone_is_never_shown_awake() {
    let mut rig = Rig::awake();
    rig.loads();
    rig.w.apply(off(settings(USB)));
    rig.until(State::MicOff);
    fake::devices(&[], None);
    assert_eq!(
        states_of_a_reload(&mut rig, |r| r.w.apply(settings(USB))),
        [State::Loading, State::Reconnecting]
    );
}

#[test]
fn the_old_models_are_gone_before_the_next_load() {
    let mut rig = Rig::awake();
    let seen = rig.loads();
    // Mid-sentence, and slow to write it: the old pipeline has that to finish
    // before its models go, while a loader not held back would have begun.
    rig.models.slow(300);
    fake::last().send(SPEECH);
    audio(&mut rig);
    let mut other = settings(USB);
    other.models_dir = "/nonexistent/beardictate-other-models".into();
    rig.w.apply(other);
    assert!(rig.w.is_awake(), "to be, after");
    rig.take_load();
    assert_eq!(*seen.lock().unwrap(), [0]);
    rig.until(State::Listening);
    assert!(rig.hears());
    assert_eq!(rig.models.alive(), 1);
}

#[test]
fn a_load_with_stale_settings_is_gone_before_the_next() {
    let mut rig = Rig::awake();
    let seen = rig.loads();
    rig.w.request_reload();
    rig.w.request_reload();
    rig.take_load();
    assert!(rig.w.is_awake(), "to be, after");
    rig.take_load();
    assert_eq!(*seen.lock().unwrap(), [0, 0]);
    rig.until(State::Listening);
    assert_eq!(rig.models.alive(), 1);
}

#[test]
fn an_asleep_reload_comes_back_asleep() {
    let mut rig = Rig::awake();
    rig.w.voice_toggle();
    rig.until(State::Asleep);
    rig.begin_load();
    rig.finish_load();
    rig.settle();
    rig.until(State::Asleep);
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn a_load_after_one_that_failed_comes_back_asleep() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.fail_load();
    assert_eq!(rig.state(), State::NeedsYou(Problem::Load));
    assert_eq!(rig.status().since, None, "not awake");
    rig.begin_load();
    rig.finish_load();
    rig.settle();
    rig.until(State::Asleep);
    assert_eq!(rig.state(), State::Asleep, "nobody asked for it to type now");
    fake::last().send(SPEECH);
    rig.settle();
    assert!(rig.w.listening_since.is_none());
    rig.w.toggle();
    rig.until(State::Listening);
}

#[test]
fn the_microphone_turned_on_with_no_models_does_not_wake_it_later() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.fail_load();
    rig.w.apply(off(settings(USB)));
    rig.w.apply(settings(USB));
    rig.begin_load();
    rig.finish_load();
    fake::last().send(ROOM);
    rig.settle();
    rig.until(State::Asleep);
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn the_microphone_turned_on_during_a_load_starts_dictating() {
    let mut rig = Rig::awake();
    rig.w.apply(off(settings(USB)));
    rig.settle();
    rig.begin_load();
    rig.w.apply(settings(USB));
    rig.finish_load();
    rig.until(State::Listening);
    assert!(rig.hears());
}

#[test]
fn the_microphone_turned_off_during_a_load_stays_off() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.w.apply(off(settings(USB)));
    rig.finish_load();
    rig.settle();
    rig.until(State::MicOff);
    assert_eq!(rig.state(), State::MicOff);
    assert!(rig.w.capture.is_none());
    assert!(!rig.w.busy());
}

#[test]
fn another_microphone_chosen_during_a_load_keeps_it_awake_or_asleep() {
    for awake in [true, false] {
        let mut rig = Rig::awake();
        if !awake {
            rig.w.voice_toggle();
            rig.until(State::Asleep);
        }
        fake::devices(&[USB, HEADSET], Some(BUILT_IN));
        rig.begin_load();
        rig.w.apply(settings(HEADSET));
        rig.finish_load();
        rig.settle();
        rig.until(if awake { State::Listening } else { State::Asleep });
        assert_eq!(devices_opened().last().unwrap(), HEADSET);
        assert!(rig.hears());
    }
}

#[test]
fn the_hotkey_during_an_awake_reload_sends_it_to_sleep() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.w.toggle();
    assert!(rig.hears(), "always listening goes on");
    assert_eq!(rig.state(), State::Loading);
    rig.finish_load();
    rig.settle();
    rig.until(State::Asleep);
    assert_eq!(rig.state(), State::Asleep);
    assert!(!rig.w.busy(), "nothing to finish");
    rig.w.toggle();
    rig.until(State::Listening);
    fake::last().send(SPEECH);
    rig.pump();
    rig.w.toggle();
    assert!(rig.typed().contains("It was late"), "it hears");
}

#[test]
fn the_hotkey_during_a_reload_can_be_pressed_again() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.w.toggle();
    rig.w.toggle();
    rig.finish_load();
    rig.until(State::Listening);
    assert!(rig.hears());
    // Asleep, it's pressed to talk.
    rig.w.voice_toggle();
    rig.until(State::Asleep);
    rig.begin_load();
    rig.w.toggle();
    rig.finish_load();
    rig.until(State::Listening);
}

#[test]
fn the_hotkey_after_a_load_that_failed_loads_again() {
    let mut rig = Rig::awake();
    rig.begin_load();
    rig.fail_load();
    rig.w.toggle();
    assert!(rig.w.loading.is_some(), "the hotkey retries");
    assert!(rig.hears());
    rig.finish_load();
    rig.settle();
    rig.until(State::Asleep);
    assert_eq!(rig.state(), State::Asleep);
    assert!(!rig.w.busy());
}

#[test]
fn the_hotkey_during_a_load_with_the_microphone_off_is_ignored() {
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::with(hotkey(USB));
    rig.w.apply(off(settings(USB)));
    rig.settle();
    rig.begin_load();
    rig.w.toggle();
    rig.finish_load();
    rig.settle();
    rig.until(State::MicOff);
    assert_eq!(rig.state(), State::MicOff);
}
