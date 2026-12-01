//! Everything a user and a microphone can do, in seeded random orders: the
//! state shown and the microphone agree whenever nothing is left to answer, and
//! nothing said asleep or in a test is typed.

use super::State;
use super::inject::TypeJob;
use super::mic_rig::{ASLEEP, BUILT_IN, PAUSE, ROOM, Rig, SPEECH, TEST, USB, hotkey, settings};
use crate::mic::fake;

const SEEDS: u64 = 24;
const STEPS: usize = 60;
const HEADSET: &str = "Headset";

/// Xorshift.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn act(rig: &mut Rig, random: &mut Random) -> &'static str {
    let mut s = rig.w.settings.clone();
    match random.below(21) {
        0..=2 => {
            if rig.w.standby && !rig.w.is_awake() && rig.w.capture.is_some() {
                // An utterance under way as it's woken is typed whole.
                rig.say(PAUSE);
            }
            rig.w.toggle();
            "toggle"
        }
        3 => {
            s.voice_wake = !s.voice_wake;
            rig.w.apply(s);
            "mode"
        }
        4 => {
            s.microphone_on = !s.microphone_on;
            rig.w.apply(s);
            "on or off"
        }
        5 => {
            s.keep_mic_open = !s.keep_mic_open;
            rig.w.apply(s);
            "keep open"
        }
        6 => {
            s.microphone = if s.microphone == USB { HEADSET } else { USB }.into();
            rig.w.apply(s);
            "microphone"
        }
        7 => {
            s.microphone = if s.microphone == USB { HEADSET } else { USB }.into();
            s.voice_wake = !s.voice_wake;
            rig.w.apply(s);
            "microphone and mode"
        }
        8 => {
            if rig.w.capture.is_some() {
                fake::last().lose();
            }
            "lose"
        }
        9 => {
            rig.w.request_reload();
            "reload"
        }
        10 => {
            if rig.w.loading.is_some() {
                rig.fail_load();
            }
            "fail"
        }
        11 | 12 => {
            if rig.w.loading.is_some() {
                rig.finish_load();
            }
            "finish"
        }
        13 => {
            let on = !rig.w.testing;
            rig.w.mic_test(on);
            "test"
        }
        14 | 17..=20 => {
            if rig.w.capture.is_some() {
                // What's said asleep, or in a test: read now, so that it's
                // certain that it is.
                if rig.w.testing {
                    if rig.w.test_dictation {
                        fake::last().tail(TEST);
                    }
                    rig.say(TEST);
                } else if rig.w.standby && !rig.w.is_awake() {
                    rig.say(ASLEEP);
                } else {
                    fake::last().send(SPEECH);
                    fake::last().tail(SPEECH);
                }
            }
            "speak"
        }
        15 => {
            fake::busy(random.below(2) == 0);
            "busy or free"
        }
        _ => {
            rig.tick();
            if rig.w.capture.is_some() {
                fake::last().send(ROOM);
            }
            "tick"
        }
    }
}

/// How many pieces were typed since last asked, none of them unasked.
fn typed(rig: &Rig, why: &str) -> usize {
    let mut pieces = 0;
    for job in rig.jobs() {
        if let TypeJob::Type(text, _) = job {
            assert!(!text.contains("phone") && !text.contains("three"), "typed {text:?}: {why}");
            pieces += 1;
        }
    }
    pieces
}

fn check(rig: &Rig, why: &str) {
    let (w, state) = (&rig.w, rig.state());
    assert_eq!(rig.shows_test(), w.testing, "the page and the test: {why}");
    assert!(!w.testing || w.test_hears(), "a test that hears nothing, and won't: {why}");
    if w.recover.is_none() && w.loading.is_none() && w.load_error.is_none() {
        assert!(state != State::Listening || rig.hears(), "shown listening, deaf: {why}");
        assert!(!w.standby || rig.hears(), "always listening, deaf: {why}");
        assert!(state != State::MicOff || w.capture.is_none(), "off, and open: {why}");
        if rig.hears() && fake::last().device != BUILT_IN && w.settings.voice_wake {
            assert_eq!(fake::last().device, w.settings.microphone, "{why}");
        }
    }
    if w.loading.is_some() {
        assert!(w.listening_since.is_none() && w.pipeline.is_none(), "{why}");
    }
    if state == State::Idle {
        assert!(!fake::opens().last().is_some_and(fake::Opened::running), "idle, and running: {why}");
    }
}

#[test]
fn a_random_walk() {
    let mut pieces = 0;
    for seed in 1..=SEEDS {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        fake::devices(&[USB, HEADSET], Some(BUILT_IN));
        fake::busy(false);
        let mut rig = Rig::with(if random.below(2) == 0 { settings(USB) } else { hotkey(USB) });
        let mut trail = Vec::new();
        for _ in 0..STEPS {
            trail.push(act(&mut rig, &mut random));
            // Half the time the next thing happens before all is answered.
            if random.below(2) == 0 {
                continue;
            }
            rig.answered();
            let w = &rig.w;
            let (standby, listening, recover) = (w.standby, w.listening_since.is_some(), w.recover.is_some());
            check(&rig, &format!("seed {seed}, {trail:?}: {:?}, standby {standby}, listening {listening}, reconnecting {recover}", rig.state()));
            pieces += typed(&rig, &format!("seed {seed}, {trail:?}"));
        }
    }
    assert!(pieces > 0, "nothing was typed");
}
