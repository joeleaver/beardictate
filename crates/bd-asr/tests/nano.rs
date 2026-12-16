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

/// Special words that are only marks, two of each pair sharing a token: in
/// 0.1.26 and 0.1.27 every decode with them ran to its length limit on
/// that token ("- - - -", ". . . ."), and one alone was typed between the
/// words. Invented, as a tester's list might hold them.
const MARKS: &str = "-: list fail\n------: rule line\n.: dot mark\n.com: dot com\n=====: double rule\n>>>: quote mark\n<<<: unquote mark\n!: bang mark\n";

#[test]
fn special_words_of_marks_alone_change_nothing_said() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let en = read_wav_16k(&test_wav(&models));
    let plain = transcribe_nano(&mut asr, &en);
    assert!(plain.to_lowercase().contains(JFK), "{plain:?}");
    // The app's path: the words, as a vocabulary, give the hotwords.
    let vocabulary = bd_vocab::Vocabulary::parse(MARKS).unwrap();
    let hotwords = vocabulary.hotwords();
    assert_eq!(hotwords, [".com"], "marks alone aren't listened for");
    // A raw list (the CLI's --hotwords file) is filtered the same way.
    let raw = vocabulary.spellings();
    for (words, boost) in [(&hotwords, 2.0), (&hotwords, 2.5), (&raw, 2.5), (&raw, 4.0)] {
        asr.set_hotwords(words, boost).unwrap();
        assert_eq!(transcribe_nano(&mut asr, &en), plain, "{words:?} at {boost}");
    }
}

#[test]
fn special_words_nano_writes_unaided_change_nothing_said() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let en = read_wav_16k(&test_wav(&models));
    let plain = transcribe_nano(&mut asr, &en);
    // Each a token of Nano's own: biased, each was typed between the words
    // said, or over them ("AISK not what"), at the slider's default or 2.5.
    for list in [&["can"][..], &["the"], &["you"], &["OK"], &["AI"], &["ask", "ask not", "not"], &["country", "country can", "can"]] {
        let words: Vec<String> = list.iter().map(|w| w.to_string()).collect();
        for boost in [2.0, 2.5] {
            asr.set_hotwords(&words, boost).unwrap();
            assert_eq!(transcribe_nano(&mut asr, &en), plain, "{list:?} at {boost}");
        }
    }
}

/// Common words as special words, over "Good morning, good morning,
/// everyone." (`tests/data/good-morning.wav`, made up). In 0.1.28 each
/// typed "Mid morning, Mid morning, Mid morning …" (or "Gud", "Mud", "Dun")
/// dozens of times: an ordinary word between two of them let the special
/// word earn again on every round. Each now earns once per decode, and
/// words Nano has as one token in another case ("▁mid", "▁mud") aren't
/// biased at all.
const COMMON: &[(&str, &[f32])] =
    &[("Mid: mid", &[2.0, 2.5, 4.0]), ("Mud: mud", &[2.0, 2.5, 4.0]), ("Gud: good", &[2.0, 2.5, 4.0]), ("Dun: done", &[2.0, 2.5, 4.0])];

#[test]
fn a_common_word_as_a_special_word_never_loops() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let audio = read_wav_16k(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/good-morning.wav"));
    let plain = transcribe_nano(&mut asr, &audio);
    assert_eq!(plain, "Good morning, good morning, everyone.");
    for &(list, boosts) in COMMON {
        let vocabulary = bd_vocab::Vocabulary::parse(list).unwrap();
        let word = vocabulary.spellings().remove(0);
        for &boost in boosts {
            asr.set_hotwords(&vocabulary.hotwords(), boost).unwrap();
            let text = transcribe_nano(&mut asr, &audio);
            let lower = text.to_lowercase();
            // At most one word put over a "good", and nothing more.
            assert_eq!(lower.matches("morning").count(), 2, "{list} at {boost}: {text:?}");
            assert!(text.matches(word.as_str()).count() <= 1 && lower.ends_with("everyone."), "{list} at {boost}: {text:?}");
            if word == "Mid" || word == "Mud" {
                assert_eq!(text, plain, "{list} at {boost}: not biased");
            }
        }
    }
}

/// A made-up list of names, each with a short one that starts it, and a
/// common word. In 0.1.28, over "I need a minute to think about it." held
/// at a pause and then "Then we can talk it over at lunch.", "Mid" was
/// completed as "Midnight", round and round: "Midnight a Midnight to
/// Midnight …", typed because it stopped short of the length limit. A
/// special word now earns only where it ends as written, once a decode.
const NAMES: &str = "Thalindra\nMid: mid\nKor\nKortheval\nVes\nVesperine\nTal\nTalwyn\nSom\nBef";

#[test]
fn special_words_said_nowhere_stay_out_of_a_held_sentence() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let (first, second) = (read_wav_16k(&data.join("a-minute.wav")), read_wav_16k(&data.join("talk-it-over.wav")));
    let held = |asr: &mut bd_asr::NanoAsr| {
        asr.start().unwrap();
        asr.feed(&first).unwrap();
        let held = asr.hold().unwrap().expect("Nano holds").text;
        asr.resume(Duration::from_millis(1500)).unwrap();
        asr.feed(&second).unwrap();
        (held, asr.finish().unwrap())
    };
    let plain = held(&mut asr);
    assert_eq!(plain.1, "I need a minute to think about it. Then we can talk it over at lunch.", "{plain:?}");
    let vocabulary = bd_vocab::Vocabulary::parse(NAMES).unwrap();
    for boost in [2.0, 2.5] {
        asr.set_hotwords(&vocabulary.hotwords(), boost).unwrap();
        assert_eq!(held(&mut asr), plain, "at {boost}");
    }
}

/// Short made-up names, two to four tokens each, some sounding like
/// ordinary words (`eval/insertions/names.words`). Up to 0.1.29 every
/// special word earned the same bonus whatever its length, so at 2.5 "Fenn"
/// (two tokens) was typed over "fan", and at 3 these sentences came out
/// mostly as names. A word's bonus now grows with its tokens.
const SHORT_NAMES: &str = "Chanley\nMorna\nTarnis\nFenn\nLeffy\nBrane\nDessa\nKiplin\nWendle\nSharna\nTollan\nGelda\nParro\nNelling\nRusk\nMavin\nHalder\nCorrin\nJessop\nBekka";

#[test]
fn a_short_name_doesnt_replace_an_ordinary_word() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let vocabulary = bd_vocab::Vocabulary::parse(SHORT_NAMES).unwrap();
    for (clip, said) in [
        ("fan-off", "Could you turn the fan off before you leave?"),
        ("train-late", "The train was late again, so I missed the meeting."),
        ("parked-car", "He parked the car behind the old barn."),
    ] {
        let audio = read_wav_16k(&data.join(format!("{clip}.wav")));
        asr.set_hotwords(&[], 0.0).unwrap();
        assert_eq!(transcribe_nano(&mut asr, &audio), said);
        for boost in [2.5, 3.0] {
            asr.set_hotwords(&vocabulary.hotwords(), boost).unwrap();
            assert_eq!(transcribe_nano(&mut asr, &audio), said, "{clip} at {boost}");
        }
    }
}

/// The same names listed in capitals ("FENN", "PARRO"). Biased as
/// written, a word in capitals pushed the decoder into capitals, and it
/// went on in them, misspelling what came after: "He parked PARRO HALDER
/// MAVIN THE OLD FENN MORNA." at 3 on 0.1.30. Nano biases them capitalized
/// (`biased_form`), as it does a name listed that way.
#[test]
fn a_name_in_capitals_doesnt_turn_a_sentence_into_capitals() {
    let Some(models) = models_dir() else { return };
    let Some(mut asr) = nano(&models) else { return };
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let vocabulary = bd_vocab::Vocabulary::parse(&SHORT_NAMES.to_uppercase()).unwrap();
    for (clip, said) in [
        ("fan-off", "Could you turn the fan off before you leave?"),
        ("parked-car", "He parked the car behind the old barn."),
    ] {
        let audio = read_wav_16k(&data.join(format!("{clip}.wav")));
        for boost in [2.5, 3.0] {
            asr.set_hotwords(&vocabulary.hotwords(), boost).unwrap();
            assert_eq!(transcribe_nano(&mut asr, &audio), said, "{clip} at {boost}");
        }
    }
}

fn transcribe_nano(asr: &mut bd_asr::NanoAsr, samples: &[f32]) -> String {
    asr.start().unwrap();
    asr.feed(samples).unwrap();
    asr.finish().unwrap()
}
