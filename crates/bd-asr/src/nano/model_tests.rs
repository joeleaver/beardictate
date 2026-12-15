//! The special words' trie against the real model, with words the
//! hotword filter ([`crate::hotwords::worth_biasing`]) would never let
//! through: the trie alone must keep a bonus from running a decode away.
//! Skips unless `BD_MODELS_DIR` holds Nano, its tagger and
//! `test_wavs/en.wav` (as `tests/common` says).

use std::path::{Path, PathBuf};

use bd_core::StreamingAsr;

use super::*;

const JFK: &str = "ask not what your country can do for you";

fn models() -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("BD_MODELS_DIR").map(PathBuf::from) else {
        eprintln!("skipping: BD_MODELS_DIR is not set");
        return None;
    };
    let ok = ["asr-cohere-transcribe-2-nano-uint8", "tagger-zipformer-small-audioset-int8"].iter().all(|m| dir.join(m).is_dir());
    if !ok {
        eprintln!("skipping: Nano or its tagger isn't in {}", dir.display());
    }
    ok.then_some(dir)
}

fn jfk(models: &Path) -> Vec<f32> {
    let mut r = hound::WavReader::open(models.join("test_wavs/en.wav")).unwrap();
    let spec = r.spec();
    let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
    let x: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(Result::unwrap).collect(),
        hound::SampleFormat::Int => r.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect(),
    };
    let mut mono = Vec::new();
    bd_audio::downmix_into(&x, usize::from(spec.channels), &mut mono);
    bd_audio::resample_to_16k(&mono, spec.sample_rate).unwrap()
}

/// What Nano hears in `audio` with the trie built straight from `words`,
/// at the special words slider's `boost`.
fn heard_with(asr: &mut NanoAsr, words: &[&str], boost: f32, audio: &[f32]) -> String {
    let tokens: Vec<Vec<u32>> = words.iter().map(|w| asr.vocab.encode(w)).collect();
    asr.trie = Some(Trie::new(&tokens, boost * asr.config.bonus_per_boost));
    asr.start().unwrap();
    asr.feed(audio).unwrap();
    asr.finish().unwrap()
}

fn load(models: &Path) -> NanoAsr {
    let (nano, tagger) = (models.join("asr-cohere-transcribe-2-nano-uint8"), models.join("tagger-zipformer-small-audioset-int8"));
    NanoAsr::new(&nano, &tagger, &NanoConfig::default()).unwrap()
}

/// The words of `text`, lowercased, marks dropped.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// How many of `text`'s words `heard` has, in order (the longest common
/// subsequence).
fn in_order(heard: &[String], text: &str) -> usize {
    let said: Vec<&str> = text.split(' ').collect();
    let mut row = vec![0; said.len() + 1];
    for h in heard {
        let mut diagonal = 0;
        for (j, s) in said.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if h == s { diagonal + 1 } else { up.max(row[j]) };
            diagonal = up;
        }
    }
    row[said.len()]
}

#[test]
fn the_trie_alone_keeps_marks_that_share_a_token_from_running_away() {
    let Some(models) = models() else { return };
    let mut asr = load(&models);
    let audio = jfk(&models);
    // Each list ran every decode to the length limit before the run cap
    // (2026-12): ". . . ." or "- - - -", which the runaway guard typed as
    // nothing. Given to the trie directly, marks are still put between the
    // words (which is why they're never given to it: the next test), but
    // the decode ends, with most of the words said. Which words the marks
    // garble is the model's, and moves with any change to the scores
    // ("- not - not - your", 2026-12-15), so only how many is checked.
    for words_ in [&["-", "------"][..], &[".", ".com"], &["=====", "==", ">>>", "<<<", "!"]] {
        for boost in [2.0, 2.5] {
            let text = heard_with(&mut asr, words_, boost, &audio);
            let heard = words(&text);
            assert!(heard.len() >= 6 && in_order(&heard, JFK) > JFK.split(' ').count() / 2, "{words_:?} at {boost}: {text:?}");
        }
    }
}

#[test]
fn names_that_share_a_path_change_nothing_said() {
    let Some(models) = models() else { return };
    let mut asr = load(&models);
    let audio = jfk(&models);
    let plain = heard_with(&mut asr, &[], 2.0, &audio);
    assert!(plain.to_lowercase().contains(JFK), "{plain:?}");
    // A name, a longer one through it, and two names back to back.
    for words_ in [&["Claude", "Claude Code"][..], &["Kennedy", "Kennedy Hall"], &["Ysolde", "Thrane", "Ysolde Thrane"]] {
        for boost in [2.0, 2.5] {
            assert_eq!(heard_with(&mut asr, words_, boost, &audio), plain, "{words_:?} at {boost}");
        }
    }
}

