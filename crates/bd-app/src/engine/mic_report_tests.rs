//! What the log and telemetry say about the microphone going and coming
//! back.

use super::State;
use super::mic_rig::{BUILT_IN, Log, ROOM, Rig, SPEECH, USB, off, settings};
use crate::mic::fake;
use crate::telemetry::testing::{events, states};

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

#[test]
fn a_device_that_does_not_open_is_described() {
    let mut rig = Rig::awake();
    rig.lose();
    fake::busy(true);
    rig.tick();
    let tried = &states("mic_reopen")[0];
    assert_eq!((&tried["result"], &tried["device"], &tried["fell_back"]), (&"failed".into(), &USB.into(), &false.into()), "{tried}");
    assert_eq!((&tried["code"], &tried["chunks"], &tried["first_chunk_ms"]), (&"0x8889000a".into(), &0.into(), &().into()));
    assert!(tried["stream_ms"].is_u64(), "{tried}");
    assert!(tried["error"].as_str().unwrap().contains("busy"), "{tried}");

    // The default input instead of the chosen one, at first start.
    fake::devices(&[], Some(BUILT_IN));
    let before = states("mic_reconnecting").len();
    let _other = Rig::new(USB);
    let gone = &states("mic_reconnecting")[before];
    assert_eq!((&gone["why"], &gone["device"], &gone["fell_back"]), (&"open_failed".into(), &BUILT_IN.into(), &true.into()), "{gone}");
    assert_eq!((&gone["code"], &gone["chunks"]), (&"0x8889000a".into(), &0.into()));
}

#[test]
fn a_microphone_that_is_missing_has_no_stream_to_describe() {
    let mut rig = Rig::awake();
    fake::devices(&[], None);
    rig.lose();
    rig.tick();
    let tried = &states("mic_reopen")[0];
    assert_eq!((&tried["result"], &tried["code"]), (&"failed".into(), &"DeviceNotFound".into()));
    assert!(tried.get("device").is_none(), "nothing was opened: {tried}");
}

#[test]
fn a_silent_microphone_that_does_not_reopen_is_described() {
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::new(USB);
    fake::busy(true);
    rig.tick_while(|w| {
        fake::last().send(0.0);
        w.recover.is_none()
    });
    let gone = &states("mic_reconnecting")[0];
    assert_eq!((&gone["why"], &gone["device"], &gone["fell_back"]), (&"silent".into(), &USB.into(), &false.into()), "{gone}");
    assert!(gone["chunks"].as_u64().unwrap() >= 4, "the stream that went: {gone}");
    assert!(gone["stream_ms"].as_u64().unwrap() >= 8000, "{gone}");
    assert_eq!(gone["code"], "0x8889000a", "why it didn't open again");
}

#[test]
fn the_log_says_which_device_was_opened() {
    let log = Log::capture();
    let mut rig = Rig::awake();
    fake::devices(&[], Some(BUILT_IN));
    rig.lose();
    rig.tick_while(|w| w.capture.is_none());
    fake::last().send(ROOM);
    rig.until(State::Listening);
    let device = format!("device={BUILT_IN:?}");
    for line in [log.with("result=\"back\""), log.with("microphone back")] {
        assert_eq!(line.len(), 1, "{line:?}");
        assert!(line[0].contains(&device) && line[0].contains("fell_back=true"), "{line:?}");
    }
    // One that doesn't open, too.
    fake::busy(true);
    rig.lose();
    rig.tick_while(|w| w.recover.as_ref().is_some_and(|r| r.tried() < 4));
    let failed = log.with("result=\"failed\"");
    assert!(failed.last().unwrap().contains(&device), "{failed:?}");
}

#[test]
fn a_silent_microphone_does_not_fill_the_log() {
    let log = Log::capture();
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::new(USB);
    for _ in 0..(3600 / 2) {
        fake::last().send(0.0);
        rig.pump();
        rig.tick();
    }
    assert!(fake::opens().len() > 50, "reopened: {}", fake::opens().len());
    let lines = log.with("microphone");
    assert!(lines.len() < 10, "{} lines, such as {:?}", lines.len(), lines.last());
    // Sound: the log says so, and that it was silent.
    fake::last().send(SPEECH);
    rig.settle();
    assert_eq!(log.with("sends only silence").len(), 1);
    assert_eq!(log.with("sends sound again").len(), 1);
}

#[test]
fn a_hotkey_dictation_on_a_silent_microphone_is_logged() {
    let log = Log::capture();
    fake::devices(&[USB], Some(BUILT_IN));
    let mut rig = Rig::with(super::mic_rig::hotkey(USB));
    rig.tick_while(|w| {
        fake::last().send(0.0);
        !w.silence.showing()
    });
    rig.w.toggle();
    rig.w.toggle();
    assert_eq!(log.with("microphone open").len(), 2, "each dictation's, as ever");
}
