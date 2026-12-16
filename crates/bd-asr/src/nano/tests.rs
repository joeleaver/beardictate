//! The stream's logic, with a scripted engine in place of the model.

use std::sync::{Arc, Mutex};

use super::*;

const PIECES: &[&str] = &[
    "<unk>", "<|endoftext|>", "<|startofcontext|>", "<|startoftranscript|>", "<|pnc|>", "<|verbatim|>", "<|en|>",
    "\u{2581}", ".", "?", "!", ",", "\u{2581}to", "\u{2581}the", "\u{2581}river", "\u{2581}we", "\u{2581}went",
];

fn id(piece: &str) -> u32 {
    PIECES.iter().position(|p| *p == piece).unwrap() as u32
}

fn words(text: &str) -> Vec<u32> {
    text.split(' ').map(|w| if [".", ",", "?", "!"].contains(&w) { id(w) } else { id(&format!("\u{2581}{w}")) }).collect()
}

/// A reply that's a degenerate decode: the same token to the length limit.
const RUNAWAY: &str = "<runaway>";

/// What the engine was asked to decode: the audio's length and the prefix.
type Calls = Arc<Mutex<Vec<(usize, Vec<u32>)>>>;

/// Whether each decode had the special words.
type Biased = Arc<Mutex<Vec<bool>>>;

/// Decodes to each of `replies` in turn (all of the text, prefix included);
/// audio whose first sample is 0.9 is speech, any other isn't.
struct Script {
    replies: Vec<(&'static str, f32)>,
    calls: Calls,
    biased: Biased,
}

impl Engine for Script {
    fn decode(&mut self, _tokens: &Tokens, audio: &[f32], prefix: &[u32], trie: Option<&Trie>) -> Result<Decoded, AsrError> {
        self.calls.lock().unwrap().push((audio.len(), prefix.to_vec()));
        self.biased.lock().unwrap().push(trie.is_some());
        let (text, p_end) = self.replies.remove(0);
        if text == RUNAWAY {
            // ". . . ." to the length limit, after the prefix.
            let new = vec![id("."); decode::MAX_NEW];
            let cut_off = Some(decode::CutOff::of(&new));
            return Ok(Decoded { tokens: [prefix, &new].concat(), p_end, cut_off });
        }
        let tokens = words(text);
        assert!(tokens.starts_with(prefix), "{text:?} goes on from the prefix");
        Ok(Decoded { tokens, p_end, cut_off: None })
    }

    fn speech(&mut self, audio: &[f32]) -> f32 {
        if audio[0] == 0.9 { 0.95 } else { 0.01 }
    }

    fn heard(&mut self, _audio: &[f32]) -> Result<(f32, f32), AsrError> {
        Ok((0.0, 0.0))
    }
}

fn nano(replies: Vec<(&'static str, f32)>) -> (NanoAsr, Calls) {
    let (asr, calls, _) = nano_biased(replies);
    (asr, calls)
}

fn nano_biased(replies: Vec<(&'static str, f32)>) -> (NanoAsr, Calls, Biased) {
    let vocab = Vocab::parse(&PIECES.iter().enumerate().map(|(i, p)| format!("{i}\t{p}\n")).collect::<String>()).unwrap();
    let (calls, biased) = (Calls::default(), Biased::default());
    let engine = Script { replies, calls: calls.clone(), biased: biased.clone() };
    let config = NanoConfig { max_gap: Duration::from_secs(1), max_window: Duration::from_secs(12), longest_window: Duration::from_secs(20), ..NanoConfig::default() };
    (NanoAsr::with_engine(Box::new(engine), vocab, &config).unwrap(), calls, biased)
}

/// `secs` of speech (or of noise).
fn speech(secs: f32) -> Vec<f32> {
    vec![0.9; (secs * SAMPLE_RATE as f32) as usize]
}

fn noise(secs: f32) -> Vec<f32> {
    vec![0.2; (secs * SAMPLE_RATE as f32) as usize]
}

const SEC: usize = SAMPLE_RATE as usize;

#[test]
fn an_utterance_shows_when_it_ends_without_its_full_stop() {
    let (mut asr, calls) = nano(vec![("we went to the river .", 0.97)]);
    asr.start().unwrap();
    assert_eq!(asr.feed(&speech(1.0)).unwrap(), None, "nothing while it's spoken");
    assert_eq!(asr.feed(&speech(1.0)).unwrap(), None);
    let held = asr.hold().unwrap().unwrap();
    assert_eq!(held, Held { text: "we went to the river".into(), goes_on: false });
    assert_eq!(calls.lock().unwrap()[0], (2 * SEC, vec![]));
    // Finished, Nano's own mark stays.
    assert_eq!(asr.finish().unwrap(), "we went to the river.");
}

#[test]
fn a_doubtful_end_asks_for_the_longer_wait() {
    let (mut asr, _) = nano(vec![("we went to the river .", 0.3)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    assert!(asr.hold().unwrap().unwrap().goes_on);
}

#[test]
fn the_next_utterance_goes_on_from_the_words_held() {
    let (mut asr, calls) = nano(vec![("we went .", 0.9), ("we went , to the river .", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    assert_eq!(asr.hold().unwrap().unwrap().text, "we went");
    // A 3 s pause is heard as 1 s.
    asr.resume(Duration::from_secs(3)).unwrap();
    asr.feed(&speech(0.5)).unwrap();
    assert_eq!(asr.hold().unwrap().unwrap().text, "we went, to the river");
    // The whole stream again, the words held forced, their mark chosen anew.
    assert_eq!(calls.lock().unwrap()[1], (SEC + SEC + SEC / 2, words("we went")));
}

#[test]
fn a_sound_that_isnt_speech_is_a_pause() {
    let (mut asr, calls) = nano(vec![("we went", 0.2), ("we went to the river", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    asr.hold().unwrap();
    asr.resume(Duration::from_millis(400)).unwrap();
    asr.feed(&noise(2.0)).unwrap();
    // Not decoded: the same text, and the same doubt about its end.
    assert_eq!(asr.hold().unwrap().unwrap(), Held { text: "we went".into(), goes_on: true });
    assert_eq!(calls.lock().unwrap().len(), 1);
    asr.resume(Duration::from_millis(300)).unwrap();
    asr.feed(&speech(1.0)).unwrap();
    asr.hold().unwrap();
    // 0.4 s, then the noise's 2 s, then 0.3 s: a pause capped at 1 s in all.
    assert_eq!(calls.lock().unwrap()[1].0, SEC + SEC + SEC);
}

#[test]
fn noise_alone_types_nothing() {
    let (mut asr, calls) = nano(vec![]);
    asr.start().unwrap();
    asr.feed(&noise(1.0)).unwrap();
    assert_eq!(asr.hold().unwrap().unwrap(), Held::default());
    asr.resume(Duration::from_secs(1)).unwrap();
    assert_eq!(asr.finish().unwrap(), "");
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn a_long_stream_goes_on_in_a_new_window_at_a_sure_sentence_end() {
    let (mut asr, calls) = nano(vec![("we went to the river .", 0.9), ("to the river .", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(13.0)).unwrap();
    asr.hold().unwrap();
    asr.resume(Duration::from_millis(500)).unwrap();
    asr.feed(&speech(2.0)).unwrap();
    assert_eq!(asr.hold().unwrap().unwrap().text, "we went to the river. to the river");
    // Only the new utterance, with nothing forced.
    assert_eq!(calls.lock().unwrap()[1], (2 * SEC, vec![]));
    assert_eq!(asr.finish().unwrap(), "we went to the river. to the river.");
}

#[test]
fn a_doubtful_end_keeps_the_window_and_its_mark_open() {
    // Nano put a full stop at the thinking pause, but doubted it.
    let (mut asr, calls) = nano(vec![("we went .", 0.2), ("we went to the river .", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(13.0)).unwrap();
    asr.hold().unwrap();
    asr.resume(Duration::from_millis(500)).unwrap();
    asr.feed(&speech(2.0)).unwrap();
    assert_eq!(asr.finish().unwrap(), "we went to the river.");
    // The same window, the words held forced and their mark chosen anew.
    assert_eq!(calls.lock().unwrap()[1], (13 * SEC + SEC / 2 + 2 * SEC, words("we went")));
}

#[test]
fn past_the_longest_window_the_words_are_kept_without_their_mark() {
    let (mut asr, calls) = nano(vec![("we went .", 0.2), ("to the river .", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(21.0)).unwrap();
    asr.hold().unwrap();
    asr.resume(Duration::from_millis(500)).unwrap();
    asr.feed(&speech(2.0)).unwrap();
    assert_eq!(asr.finish().unwrap(), "we went to the river.");
    assert_eq!(calls.lock().unwrap()[1], (2 * SEC, vec![]));
}

#[test]
fn start_drops_what_was_held() {
    let (mut asr, calls) = nano(vec![("we went", 0.9), ("the river", 0.9)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    asr.hold().unwrap();
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    assert_eq!(asr.hold().unwrap().unwrap().text, "the river");
    assert_eq!(calls.lock().unwrap()[1], (SEC, vec![]));
}

#[test]
fn a_runaway_decode_types_nothing_and_the_stream_goes_on() {
    let (mut asr, calls) = nano(vec![("we went", 0.2), (RUNAWAY, 0.0), ("we went to the river", 0.99)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    asr.hold().unwrap();
    asr.resume(Duration::from_millis(300)).unwrap();
    asr.feed(&speech(2.0)).unwrap();
    // Nothing of it typed: the same text as before, still in doubt.
    assert_eq!(asr.hold().unwrap().unwrap(), Held { text: "we went".into(), goes_on: true });
    asr.resume(Duration::from_millis(300)).unwrap();
    asr.feed(&speech(1.0)).unwrap();
    assert_eq!(asr.finish().unwrap(), "we went to the river");
    // Heard as a pause: 0.3 s, the 2 s, 0.3 s, capped at 1 s; and the
    // runaway's tokens were never forced as a prefix.
    assert_eq!(calls.lock().unwrap()[2], (SEC + SEC + SEC, words("we went")));
}

#[test]
fn special_words_need_words_and_a_boost() {
    let (mut asr, _) = nano(vec![]);
    asr.set_hotwords(&["river".into()], 2.0).unwrap();
    assert!(asr.trie.is_some());
    asr.set_hotwords(&["river".into()], 0.0).unwrap();
    assert!(asr.trie.is_none());
    asr.set_hotwords(&[" ".into()], 2.0).unwrap();
    assert!(asr.trie.is_none());
    // Marks alone are reached through the fix-up list, never biased.
    asr.set_hotwords(&["-".into(), "------".into(), "...".into()], 2.0).unwrap();
    assert!(asr.trie.is_none());
}

/// Decodes `secs` of speech with "river" as a special word, then finishes.
fn finish_biased(replies: Vec<(&'static str, f32)>, secs: f32) -> (String, Vec<bool>) {
    let (mut asr, _, biased) = nano_biased(replies);
    asr.set_hotwords(&["river".into()], 2.0).unwrap();
    asr.start().unwrap();
    asr.feed(&speech(secs)).unwrap();
    let text = asr.finish().unwrap();
    let biased = biased.lock().unwrap().clone();
    (text, biased)
}

#[test]
fn a_loop_with_special_words_is_typed_as_decoded_without_them() {
    let looped = "we went to the river , to the river . to the river to the river to the river .";
    let (text, biased) = finish_biased(vec![(looped, 0.9), ("we went to the river .", 0.9)], 2.0);
    assert_eq!((text.as_str(), biased.as_slice()), ("we went to the river.", &[true, false][..]));
    // Cut off at the limit with them, the same.
    let (text, biased) = finish_biased(vec![(RUNAWAY, 0.0), ("we went to the river .", 0.9)], 2.0);
    assert_eq!((text.as_str(), biased.as_slice()), ("we went to the river.", &[true, false][..]));
}

#[test]
fn repetition_the_model_hears_alone_too_keeps_the_special_words() {
    // Said three times: both decodes go round as often, so the one with
    // the special words stands.
    let (text, biased) = finish_biased(vec![("river , river , river .", 0.9), ("the river , the river , the river .", 0.9)], 2.0);
    assert_eq!((text.as_str(), biased.as_slice()), ("river, river, river.", &[true, false][..]));
    // Without special words, nothing is decoded twice.
    let (mut asr, calls) = nano(vec![("river river river river .", 0.9)]);
    asr.start().unwrap();
    asr.feed(&speech(1.0)).unwrap();
    assert_eq!(asr.finish().unwrap(), "river river river river.");
    assert_eq!(calls.lock().unwrap().len(), 1);
    // Nor is a decode with them that doesn't go round.
    let (text, biased) = finish_biased(vec![("we went to the river , to the river .", 0.9)], 2.0);
    assert_eq!((text.as_str(), biased.as_slice()), ("we went to the river, to the river.", &[true][..]));
}

#[test]
fn a_special_words_bonus_is_per_token_up_to_a_cap() {
    let config = NanoConfig::default();
    let (per_token, most) = (config.bonus_per_token, config.bonus_tokens);
    let bonus = config.bonus(2.5);
    for n in 1..=most {
        assert!((bonus(n) - 2.5 * per_token * n as f32).abs() < 1e-4, "{n} tokens: {}", bonus(n));
    }
    assert_eq!(bonus(most + 3), bonus(most));
}
