//! Cohere Transcribe 2 Nano against the real models. Skips unless
//! `BD_MODELS_DIR` holds Nano and its tagger.

mod common;

use std::time::Duration;

use bd_core::StreamingAsr;
use common::*;

const JFK: &str = "ask not what your country can do for you";

#[test]
fn an_utterance_is_written_whole_when_it_ends() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let en = read_wav_16k(&test_wav(&models));
    asr.start().unwrap();
    // Words appear at a pause, not while speaking.
    assert_eq!(asr.feed(&en).unwrap(), None);
    let text = asr.finish().unwrap();
    assert!(text.to_lowercase().contains(JFK), "{text:?}");
    assert!(text.ends_with(['.', '?', '!']), "{text:?}");
}

#[test]
fn held_over_a_pause_the_sentence_goes_on_where_it_stopped() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let en = read_wav_16k(&test_wav(&models));
    asr.start().unwrap();
    asr.feed(&en).unwrap();
    let held = asr.hold().unwrap().expect("Nano holds");
    assert!(held.text.to_lowercase().contains(JFK), "{held:?}");
    // The listener decides where the sentence ends: no mark yet.
    assert!(!held.text.ends_with(['.', '?', '!']), "{held:?}");
    asr.resume(Duration::from_millis(800)).unwrap();
    asr.feed(&en).unwrap();
    let text = asr.finish().unwrap();
    // The first time is kept as it was heard, and the second follows it.
    let lower = text.to_lowercase();
    assert!(lower.starts_with(&held.text.to_lowercase()), "{text:?} after {held:?}");
    assert_eq!(lower.matches(JFK).count(), 2, "{text:?}");
}

#[test]
fn noise_that_isnt_speech_writes_nothing() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    // Two seconds of hiss, from a fixed seed.
    let mut x: u32 = 12345;
    let hiss: Vec<f32> = (0..32_000)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 8) as f32 / (1u32 << 24) as f32 * 0.2 - 0.1
        })
        .collect();
    asr.start().unwrap();
    asr.feed(&hiss).unwrap();
    assert_eq!(asr.finish().unwrap(), "");
    // Silence too.
    asr.start().unwrap();
    asr.feed(&silence(2.0)).unwrap();
    assert_eq!(asr.finish().unwrap(), "");
}

#[test]
fn a_special_word_is_listened_for() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let en = read_wav_16k(&test_wav(&models));
    // A word that isn't said changes nothing that is.
    asr.set_hotwords(&["Wyrmstone".to_string()], 2.0).unwrap();
    assert!(transcribe_nano(&mut asr, &en).to_lowercase().contains(JFK));
    asr.set_hotwords(&[], 2.0).unwrap();
    assert!(transcribe_nano(&mut asr, &en).to_lowercase().contains(JFK));
}

fn transcribe_nano(asr: &mut bd_asr::NanoAsr, samples: &[f32]) -> String {
    asr.start().unwrap();
    asr.feed(samples).unwrap();
    asr.finish().unwrap()
}
