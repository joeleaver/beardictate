//! The microphone lost while always listening: one episode until audio
//! arrives again, and the chosen microphone before the default one.

use std::time::Duration;

use super::mic_recover::RECONNECTING;
use super::mic_rig::{BUILT_IN, ROOM, Rig, SPEECH, USB, devices_opened, gaps, loaded, settings};
use super::State;
use crate::mic::fake;
use crate::settings::Settings;
use crate::telemetry::testing::{events, states};

/// Every surface says it's reconnecting, and none that it's awake, since
/// the first `from` statuses.
fn reconnecting_since(rig: &Rig, from: usize) {
    for s in rig.since(from) {
        assert_eq!((s.state, s.since), (State::Reconnecting, None), "{s:?}");
        assert_eq!(s.detail, RECONNECTING);
    }
    assert_eq!(rig.state(), State::Reconnecting);
    assert_eq!(rig.w.pad_status(), RECONNECTING);
}

fn off(mut settings: Settings) -> Settings {
    settings.microphone_on = false;
    settings
}

#[test]
fn a_dead_microphone_is_one_episode_until_audio_arrives() {
    let mut rig = Rig::awake();
    let from = rig.published();
    rig.lose();
    rig.settle();
    for _ in 0..(23 * 60 / 2) {
        rig.tick();
    }
    rig.settle();
    assert!(states("mic_back").is_empty(), "no audio came");
    assert_eq!(states("mic_reconnecting").len(), 1, "one episode");
    assert_eq!(rig.notices(), 1);
    // The streams opened after the loss: 6 s to find each dead, then a
    // growing wait.
    let gaps = &gaps()[1..];
    assert!(gaps.windows(2).all(|w| w[0] <= w[1]), "{gaps:?}");
    assert!(gaps[0] < 10 && *gaps.last().unwrap() >= 6 + 15, "{gaps:?}");

    reconnecting_since(&rig, from);

    fake::last().send(ROOM);
    rig.until(State::Asleep);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep, "the room has moved on");
    let back = states("mic_back");
    assert_eq!(back.len(), 1);
    assert_eq!(back[0]["tries"], fake::opens().len() as u64 - 1);
    assert!(back[0]["away_ms"].as_u64().unwrap() >= 22 * 60 * 1000, "{}", back[0]);
    rig.quiet_room(60);
    assert_eq!((rig.state(), states("mic_back").len()), (State::Asleep, 1));
}

#[test]
fn opening_is_not_coming_back() {
    let mut rig = Rig::awake();
    let from = rig.published();
    rig.lose();
    rig.tick();
    assert_eq!(fake::opens().len(), 2, "reopened");
    rig.settle();
    reconnecting_since(&rig, from);
    assert!(states("mic_back").is_empty());
}

#[test]
fn audio_within_a_minute_stays_awake() {
    let mut rig = Rig::awake();
    rig.lose();
    // The first two streams opened deliver nothing.
    rig.ticks(20);
    rig.tick_while(|w| w.capture.is_none());
    assert_eq!(fake::opens().len(), 4);
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
    assert_eq!(states("mic_reconnecting").len(), 1);
    rig.quiet_room(20);
    assert_eq!((rig.state(), states("mic_back").len()), (State::Listening, 1));
}

#[test]
fn the_minute_counts_from_the_first_loss() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(64);
    fake::last().send(ROOM);
    rig.until(State::Asleep);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn asleep_comes_back_asleep() {
    let mut rig = Rig::awake();
    rig.w.voice_toggle();
    rig.until(State::Asleep);
    rig.lose();
    rig.tick();
    fake::last().send(ROOM);
    rig.until(State::Asleep);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn a_replaced_streams_audio_is_not_recovery() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(14);
    let opens = fake::opens();
    assert!(opens.len() >= 3);
    let from = rig.published();
    for old in &opens[..opens.len() - 1] {
        old.send(ROOM);
    }
    rig.settle();
    rig.tick();
    reconnecting_since(&rig, from);
    assert!(states("mic_back").is_empty());
}

#[test]
fn a_stream_lost_before_its_first_chunk_is_the_same_episode() {
    let mut rig = Rig::awake();
    let from = rig.published();
    rig.lose();
    for _ in 0..10 {
        // Each stream opened is lost 2 s later.
        rig.ticks(2);
        if rig.w.capture.is_some() {
            rig.lose();
        }
    }
    let tried = fake::opens().len() - 1;
    assert!((3..10).contains(&tried), "backed off: {tried} tries in 20 s");
    rig.settle();
    reconnecting_since(&rig, from);
    assert_eq!(states("mic_reconnecting").len(), 1);
    assert_eq!(rig.notices(), 1);
    rig.tick_while(|w| w.capture.is_none());
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
}

#[test]
fn turning_the_microphone_off_ends_the_episode() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    let stream = fake::last();
    rig.w.apply(off(settings(USB)));
    rig.settle();
    assert_eq!(rig.state(), State::MicOff);
    assert!(rig.w.capture.is_none(), "the device is released");
    stream.send(ROOM);
    let opens = fake::opens().len();
    rig.ticks(60);
    assert_eq!((rig.state(), fake::opens().len()), (State::MicOff, opens));
    assert!(states("mic_back").is_empty());
    // On again: a fresh start, awake.
    rig.w.apply(settings(USB));
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert!(states("mic_back").is_empty(), "not a recovery");
}

#[test]
fn turning_the_microphone_off_while_none_is_open_ends_the_episode() {
    let mut rig = Rig::awake();
    fake::devices(&[], None);
    rig.lose();
    rig.ticks(4);
    rig.w.apply(off(settings(USB)));
    rig.settle();
    assert_eq!(rig.state(), State::MicOff);
    fake::devices(&[USB], Some(BUILT_IN));
    rig.ticks(60);
    assert_eq!((rig.state(), fake::opens().len()), (State::MicOff, 1));
}

#[test]
fn the_hotkey_tries_at_once_and_wakes_it_when_audio_comes() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(120);
    rig.tick_while(|w| w.capture.is_some());
    let opens = fake::opens().len();
    rig.w.voice_toggle();
    assert_eq!(fake::opens().len(), opens + 1, "without waiting for the backoff");
    rig.settle();
    assert_eq!(rig.state(), State::Reconnecting, "nothing heard yet");
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
}

#[test]
fn the_hotkeys_try_that_brings_nothing_does_not_wake_it_later() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(120);
    rig.tick_while(|w| w.capture.is_some());
    rig.w.voice_toggle();
    let asked = fake::opens().len();
    rig.tick_while(|_| fake::opens().len() == asked);
    assert_eq!(states("mic_reconnecting").len(), 1);
    assert!(rig.notices() >= 2, "the press is answered");
    fake::last().send(ROOM);
    rig.until(State::Asleep);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn a_replaced_tries_wake_goes_with_it() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(120);
    rig.tick_while(|w| w.capture.is_some());
    rig.w.voice_toggle();
    rig.tick();
    // Pressed again, with the microphone now missing.
    fake::devices(&[], None);
    rig.w.voice_toggle();
    assert!(rig.w.capture.is_none());
    fake::devices(&[USB], Some(BUILT_IN));
    rig.tick_while(|w| w.capture.is_none());
    fake::last().send(ROOM);
    rig.until(State::Asleep);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep);
}

#[test]
fn always_listening_with_the_microphone_off_ends_a_hotkey_dictation() {
    fake::devices(&[USB], Some(BUILT_IN));
    let mut hotkey = settings(USB);
    hotkey.voice_wake = false;
    let mut rig = Rig::with(hotkey);
    rig.until(State::Listening);
    rig.w.apply(off(settings(USB)));
    assert!(rig.w.listening_since.is_none());
    fake::last().stopped();
    rig.settle();
    assert_eq!(rig.state(), State::MicOff);
    assert!(!rig.w.busy(), "not left finishing");
    assert!(rig.w.capture.is_none(), "the device is released");
}

#[test]
fn a_microphone_kept_open_is_released_when_switched_off() {
    fake::devices(&[USB], Some(BUILT_IN));
    let mut hotkey = settings(USB);
    hotkey.voice_wake = false;
    hotkey.keep_mic_open = true;
    let mut rig = Rig::with(hotkey);
    rig.until(State::Listening);
    rig.w.stop();
    fake::last().stopped();
    rig.until(State::Idle);
    assert!(rig.w.capture.is_some());
    rig.w.apply(off(settings(USB)));
    assert!(rig.w.capture.is_none());
    assert_eq!(rig.state(), State::MicOff);
}

#[test]
fn off_and_on_during_a_load_comes_back_awake() {
    let mut rig = Rig::awake();
    rig.w.note_wake_after_load();
    rig.w.pipeline = None;
    rig.w.apply(off(settings(USB)));
    rig.w.apply(settings(USB));
    rig.w.on_loaded(Ok(loaded(&settings(USB))));
    fake::last().send(ROOM);
    rig.until(State::Listening);
}

#[test]
fn a_restarted_load_still_wakes_it() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    rig.w.pipeline = None;
    fake::last().send(ROOM);
    rig.pump();
    assert!(rig.w.wake_after_load);
    // What starting a load does first; the load itself needs the models.
    rig.w.note_wake_after_load();
    rig.w.on_loaded(Ok(loaded(&settings(USB))));
    rig.until(State::Listening);
}

#[test]
fn a_reload_waits_for_what_was_said_to_finish() {
    let mut rig = Rig::awake();
    // Only the microphone's event: not yet the pipeline's own answer to it.
    fake::last().lose();
    let e = rig.w.capture.as_ref().unwrap().events().recv_timeout(Duration::from_secs(5)).unwrap();
    rig.w.on_audio(e);
    assert!(rig.w.cleaning);
    rig.w.reload_when_idle = true;
    rig.w.on_pipeline(bd_pipeline::Event::Slept);
    assert!(rig.w.pipeline.is_some(), "still cleaning");
    rig.w.reload_when_idle = false;
    rig.settle();
    assert!(!rig.w.busy());
}

#[test]
fn the_hotkey_says_when_there_is_no_microphone() {
    let mut rig = Rig::awake();
    fake::devices(&[], None);
    rig.lose();
    rig.ticks(120);
    let before = rig.notices();
    rig.w.voice_toggle();
    assert_eq!(rig.notices(), before + 1);
    assert_eq!(rig.state(), State::Reconnecting);
}

#[test]
fn what_was_said_before_the_loss_is_typed() {
    let mut rig = Rig::awake();
    for _ in 0..10 {
        fake::last().send(SPEECH);
    }
    rig.lose();
    assert!(rig.typed().contains("It was late"));
    rig.settle();
    assert_eq!(rig.state(), State::Reconnecting);
}

#[test]
fn silent_chunks_are_a_microphone_that_is_back() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    for _ in 0..3 {
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
    // mic_silence.rs takes it from here.
    for _ in 0..4 {
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    assert_eq!(states("mic_silent").len(), 1);
    assert_eq!(states("mic_reconnecting").len(), 1, "not stalled");
}

#[test]
fn a_wake_from_before_the_loss_is_not_shown() {
    let mut rig = Rig::awake();
    rig.w.voice_toggle();
    rig.until(State::Asleep);
    // The hotkey wakes it, and the microphone goes before the pipeline
    // answers.
    rig.w.voice_toggle();
    let from = rig.published();
    fake::last().lose();
    // Only the microphone's event, not the pipeline's.
    let e = rig.w.capture.as_ref().unwrap().events().recv_timeout(Duration::from_secs(5)).unwrap();
    rig.w.on_audio(e);
    assert!(rig.w.recover.is_some());
    rig.settle();
    reconnecting_since(&rig, from);
}

#[test]
fn a_model_reload_meanwhile_does_not_wake_it_or_open_a_second_stream() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    let (opens, from) = (fake::opens().len(), rig.published());
    rig.w.pipeline = None;
    rig.w.on_loaded(Ok(loaded(&settings(USB))));
    rig.settle();
    reconnecting_since(&rig, from);
    assert_eq!(fake::opens().len(), opens);
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
}

#[test]
fn audio_during_a_model_reload_brings_it_back() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    rig.w.pipeline = None;
    fake::last().send(ROOM);
    rig.pump();
    assert_eq!(states("mic_back").len(), 1);
    rig.w.on_loaded(Ok(loaded(&settings(USB))));
    rig.until(State::Listening);
    assert_eq!(fake::opens().len(), 2);
}

#[test]
fn a_loss_during_a_model_reload_is_an_episode_too() {
    let mut rig = Rig::awake();
    rig.w.pipeline = None;
    rig.lose();
    assert_eq!(states("mic_reconnecting").len(), 1);
    rig.w.on_loaded(Ok(loaded(&settings(USB))));
    rig.settle();
    assert_eq!(rig.state(), State::Reconnecting);
    rig.tick();
    fake::last().send(ROOM);
    rig.until(State::Listening);
}

// ---- the chosen microphone before the default one ------------------------

#[test]
fn a_chosen_microphone_gone_for_a_moment_is_waited_for() {
    let mut rig = Rig::awake();
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    rig.ticks(4);
    fake::devices(&[USB], Some(BUILT_IN));
    rig.ticks(2);
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(devices_opened(), [USB, USB], "never the default");
}

#[test]
fn a_chosen_microphone_that_is_gone_ends_on_the_default() {
    let mut rig = Rig::awake();
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    rig.ticks(6);
    assert_eq!(devices_opened(), [USB], "not at once");
    rig.ticks(6);
    assert_eq!(devices_opened(), [USB, BUILT_IN]);
    assert!(fake::last().fell_back);
    fake::last().send(ROOM);
    rig.until(State::Listening);
}

#[test]
fn it_waits_again_when_the_chosen_microphone_goes_late_in_an_episode() {
    // Dead for minutes, then invalidated and missing for a moment, as it
    // comes back.
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(20 * 60);
    rig.tick_while(|w| w.capture.is_none());
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    // The next try is up to 15 s away; it's missing for 4 s from then.
    rig.ticks(18);
    fake::devices(&[USB], Some(BUILT_IN));
    rig.ticks(4);
    assert!(devices_opened().iter().all(|d| d == USB));
    fake::last().send(ROOM);
    rig.until(State::Asleep);
}

#[test]
fn a_silent_microphone_missing_at_a_reopen_is_waited_for() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.tick();
    for _ in 0..2 {
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    fake::devices(&[], Some(BUILT_IN));
    rig.tick_while(|w| {
        fake::last().send(0.0);
        w.capture.is_some() && states("mic_silent").is_empty()
    });
    // Reopening it is what finds it missing.
    rig.ticks(2);
    assert_eq!(states("mic_reconnecting").len(), 2, "the loss, and this");
    assert_eq!(states("mic_reconnecting")[1]["why"], "silent");
    fake::devices(&[USB], Some(BUILT_IN));
    rig.ticks(2);
    assert!(devices_opened().iter().all(|d| d == USB), "{:?}", devices_opened());
}

#[test]
fn the_default_input_is_reopened_at_once() {
    fake::devices(&[], Some(BUILT_IN));
    let mut rig = Rig::new("");
    fake::last().send(ROOM);
    rig.until(State::Listening);
    rig.lose();
    rig.tick();
    assert_eq!(devices_opened(), [BUILT_IN, BUILT_IN]);
    assert!(!fake::last().fell_back);
}

#[test]
fn at_first_start_a_missing_choice_is_the_default_at_once() {
    fake::devices(&[], Some(BUILT_IN));
    let mut rig = Rig::new(USB);
    assert_eq!(devices_opened(), [BUILT_IN]);
    fake::last().send(ROOM);
    rig.until(State::Listening);
}

#[test]
fn no_microphone_at_first_start_takes_the_first_that_comes() {
    fake::devices(&[], None);
    let mut rig = Rig::new(USB);
    rig.settle();
    assert_eq!(rig.state(), State::Reconnecting);
    fake::devices(&[], Some(BUILT_IN));
    rig.tick();
    assert_eq!(devices_opened(), [BUILT_IN]);
    fake::last().send(ROOM);
    rig.until(State::Listening);
}

#[test]
fn another_microphone_chosen_meanwhile_is_opened_at_once() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(30);
    fake::devices(&[USB, "Headset"], Some(BUILT_IN));
    rig.w.apply(settings("Headset"));
    assert_eq!(devices_opened().last().unwrap(), "Headset");
    fake::last().send(ROOM);
    rig.until(State::Listening);
    assert_eq!(states("mic_back").len(), 1);
}

#[test]
fn a_silent_fallback_is_reopened_on_the_default() {
    let mut rig = Rig::awake();
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    rig.tick_while(|w| w.capture.is_none());
    for _ in 0..12 {
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    assert!(devices_opened()[1..].iter().all(|d| d == BUILT_IN));
    assert!(devices_opened().len() >= 3, "reopened: {:?}", devices_opened());
    assert_eq!(states("mic_reconnecting").len(), 1, "not lost again");
}

#[test]
fn a_chosen_microphone_there_but_failing_is_waited_for_when_it_goes_again() {
    let mut rig = Rig::awake();
    fake::devices(&[], None);
    rig.lose();
    rig.ticks(8);
    // There again but not starting, long past the wait; then missing, with
    // a default to be had.
    fake::devices(&[USB], Some(BUILT_IN));
    fake::fail_starts(true);
    rig.ticks(40);
    fake::devices(&[], Some(BUILT_IN));
    fake::fail_starts(false);
    let opens = fake::opens().len();
    let missing = || states("mic_reopen").iter().filter(|t| t["code"] == "DeviceNotFound").count();
    let before = missing();
    rig.tick_while(|_| fake::opens().len() == opens);
    assert!(missing() >= before + 3, "looked for it first");
    assert!(fake::last().fell_back);
}

// ---- what telemetry says ------------------------------------------------

#[test]
fn telemetry_says_what_each_try_delivered() {
    let mut rig = Rig::awake();
    fake::last().send(ROOM);
    rig.pump();
    rig.lose();
    let gone = &states("mic_reconnecting")[0];
    assert_eq!((&gone["episode"], &gone["why"]), (&1.into(), &"lost".into()));
    assert_eq!((&gone["code"], &gone["chunks"]), (&"0x88890004".into(), &2.into()));
    assert_eq!((&gone["device"], &gone["fell_back"]), (&USB.into(), &false.into()));
    assert!(gone["first_chunk_ms"].is_u64(), "{gone}");

    // The first try delivers nothing, the second is lost, the third finds
    // no microphone, and the fourth brings it back.
    rig.tick();
    rig.ticks(8);
    rig.lose();
    fake::devices(&[], None);
    rig.ticks(16);
    fake::devices(&[USB], Some(BUILT_IN));
    rig.tick_while(|w| w.capture.is_none());
    fake::last().send(ROOM);
    rig.pump();
    let tries = states("mic_reopen");
    let results: Vec<_> = tries.iter().map(|t| t["result"].as_str().unwrap()).collect();
    assert_eq!(results[..3], ["stalled", "lost", "failed"]);
    assert_eq!(*results.last().unwrap(), "back");
    assert_eq!((&tries[0]["try"], &tries[0]["chunks"], &tries[0]["first_chunk_ms"]), (&1.into(), &0.into(), &().into()));
    assert!(tries[0]["stream_ms"].as_u64().unwrap() >= 6000, "{}", tries[0]);
    assert_eq!(tries[1]["code"], "0x88890004");
    assert_eq!(tries[2]["code"], "DeviceNotFound");
    assert!(tries.iter().all(|t| t["episode"] == 1));

    let back = &states("mic_back")[0];
    assert_eq!((&back["episode"], &back["device"], &back["fell_back"]), (&1.into(), &USB.into(), &false.into()));
    assert!(back["first_chunk_ms"].is_u64(), "{back}");
    // The next loss is another episode.
    rig.lose();
    assert_eq!(states("mic_reconnecting")[1]["episode"], 2);
}

#[test]
fn a_dead_microphone_sends_few_events() {
    let mut rig = Rig::awake();
    rig.lose();
    rig.ticks(3 * 3600);
    let opens = fake::opens().len();
    assert!(opens > 300, "{opens}");
    assert!(states("mic_reopen").len() < 20 + opens / 20 + 1);
}

#[test]
fn telemetry_says_a_fallback_and_an_ordinary_close() {
    let mut rig = Rig::awake();
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    rig.tick_while(|w| w.capture.is_none());
    fake::last().send(ROOM);
    rig.until(State::Listening);
    let back = &states("mic_back")[0];
    assert_eq!((&back["device"], &back["fell_back"]), (&BUILT_IN.into(), &true.into()));
    let closed = || events("mic").into_iter().filter(|e| e["event"] == "closed").collect::<Vec<_>>();
    assert!(closed().is_empty(), "an episode's own events say it");
    rig.w.apply(off(settings(USB)));
    assert_eq!(closed().len(), 1);
    assert_eq!(closed()[0]["detail"]["chunks"], 1);
    assert_eq!(closed()[0]["device"], BUILT_IN);
}

#[test]
fn a_stream_that_does_not_start_is_described() {
    let mut rig = Rig::awake();
    rig.lose();
    fake::fail_starts(true);
    rig.tick();
    let tried = &states("mic_reopen")[0];
    assert_eq!((&tried["result"], &tried["device"], &tried["code"]), (&"failed".into(), &USB.into(), &"0x8889000a".into()));
    assert_eq!(tried["chunks"], 0);

    // At first start too.
    fake::devices(&[USB], Some(BUILT_IN));
    let before = states("mic_reconnecting").len();
    let _other = Rig::new(USB);
    let gone = &states("mic_reconnecting")[before];
    assert_eq!((&gone["why"], &gone["device"], &gone["code"]), (&"open_failed".into(), &USB.into(), &"0x8889000a".into()));
}

#[test]
fn alternating_outcomes_are_not_each_sent() {
    let mut rig = Rig::awake();
    rig.lose();
    for n in 0..200 {
        rig.tick_while(|w| w.capture.is_none());
        if n % 2 == 0 {
            rig.lose();
        } else {
            rig.tick_while(|w| w.capture.is_some());
        }
    }
    assert!(states("mic_reopen").len() <= 20 + 200 / 20 + 2, "{}", states("mic_reopen").len());
}
