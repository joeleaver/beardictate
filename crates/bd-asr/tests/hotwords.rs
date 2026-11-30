//! Hotwords in Nemotron's beam search (our sherpa-onnx build), against the
//! real model and a synthetic voice. Skips unless `BD_MODELS_DIR` is set.

#![cfg(feature = "nemotron-hotwords")]

mod common;

use std::path::Path;

use bd_asr::{NemotronAsr, NemotronConfig};
use bd_core::StreamingAsr;
use common::*;

/// How many times `name` is heard in `wav` (from `tests/data`) with it as the
/// only hotword, for each boost. Also that the text ends with `last`, so no
/// piece of the name is left at the end.
fn heard(wav: &str, name: &str, last: &str, boosts: &[f32]) -> Option<Vec<usize>> {
    let models = models_dir()?;
    let audio = read_wav_16k(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(wav));
    let config = NemotronConfig { hotword_boost: Some(boosts[0]), ..NemotronConfig::default() };
    let mut asr = NemotronAsr::new(&nemotron_dir(&models), &config).unwrap();
    let mut counts = Vec::new();
    for &boost in boosts {
        asr.set_hotwords(&[name.to_string()], boost).unwrap();
        let text = transcribe(&mut asr, &audio);
        let words = normalize(&text);
        eprintln!("{boost}: {text}");
        counts.push(words.iter().filter(|w| *w == &name.to_lowercase()).count());
        assert_eq!(words.last().map(String::as_str), Some(last), "boost {boost}: {text:?}");
    }
    Some(counts)
}

// Before scripts/sherpa-onnx-hotword-starts.patch, 2.75 gave "…ignore Claude
// Claude for a minute. Claude".
#[test]
fn a_name_said_once_is_heard_once() {
    if let Some(n) = heard("ignore-claude.wav", "Claude", "minute", &[2.0, 2.5, 2.75, 3.0]) {
        assert_eq!(n, [1, 1, 1, 1]);
    }
}

// A name really said twice stays: nothing drops repeated words. Before the
// patch, 2.75 gave thirteen.
#[test]
fn a_name_said_twice_is_heard_twice() {
    if let Some(n) = heard("claude-claude.wav", "Claude", "there", &[2.0, 2.5, 2.75, 3.0]) {
        assert_eq!(n, [2, 2, 2, 2]);
    }
}
