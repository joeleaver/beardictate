//! Cohere Transcribe 2 Nano: an offline recognizer behind the app's
//! [`StreamingAsr`], so the listener (`bd-pipeline`'s `stages/listen.rs`)
//! runs it as it runs Nemotron, in either mode.
//!
//! Nano isn't streaming: an utterance is decoded when the VAD ends it
//! ([`hold`](StreamingAsr::hold)), and nothing shows while it's spoken. A
//! held stream goes on with the next utterance
//! ([`resume`](StreamingAsr::resume)): its audio is the stream so far, with
//! the pauses in it, decoded with the words already held forced as a
//! prefix. So words never change once shown, but the last one's mark can
//! ("river" becomes "river," once Nano hears the sentence go on).
//!
//! - **The gate.** Each utterance first goes through an AudioSet tagger
//!   ([`gate`]); below [`NanoConfig::speech_threshold`] it's dropped, as
//!   though nothing was said. There's no gate for other people's voices:
//!   telling the user's voice from a room's isn't the recognizer's job.
//! - **Sentence ends.** `hold` gives the text without the mark that ends
//!   its last sentence, as Nemotron's does, so the listener's sentence wait
//!   applies. Nano's p(`.` `?` `!`) after the last word only lengthens it:
//!   below [`NanoConfig::doubt_below`], [`Held::goes_on`] asks the listener
//!   for the longer wait. Closing sooner on a high p(end) was wrong at 172 of
//!   462 thinking pauses (docs/research/2026-12-sentence-end-cues.md).
//! - **A bounded window.** Each utterance decodes the stream's audio again.
//!   Past [`NanoConfig::max_window`] of it, at a sentence end Nano was sure
//!   of, the text so far is kept as it is and the next utterance starts a
//!   new window: unbounded, a long passage reached 66 s of audio and 2.9 s
//!   per decode on a laptop. Mid-sentence the window grows on, since a new
//!   one would freeze the full stop Nano put at the pause, until
//!   [`NanoConfig::longest_window`]: there the words are kept without that
//!   mark, and the next window may begin with a capital.
//! - **Special words** bias the beam search through a prefix trie
//!   ([`bias`]), tokenized with Nano's own vocabulary ([`vocab`]).

mod bias;
mod decode;
mod gate;
mod model;
mod repeat;
mod runtime;
mod vocab;

use std::path::Path;
use std::time::{Duration, Instant};

use bd_core::{BoxError, Held, SAMPLE_RATE, StreamingAsr};

use crate::AsrError;
use bias::Trie;
use decode::{Decoded, Tokens};
use repeat::Repeat;
use vocab::Vocab;

/// Runtime options for [`NanoAsr`].
#[derive(Debug, Clone)]
pub struct NanoConfig {
    /// Threads for Nano's encoder and decoder (the tagger takes at most 2).
    pub threads: usize,
    /// Hypotheses kept by the beam search.
    pub beam: usize,
    /// A special word's bonus, in log-probability, per token of it and per
    /// unit of the special words slider: at 2.5, a two-token name gets 10
    /// and a word of four tokens or more 20 (0.1.29 gave every word 17.5).
    /// Measured in docs/research/2026-12-nano-dots.md ("0.1.30").
    pub bonus_per_token: f32,
    /// The most tokens of a word that count towards its bonus.
    pub bonus_tokens: usize,
    /// An utterance whose likeliest speech class is below this is dropped:
    /// 0.086 lost 3 of 1,182 real-speech clips on the gate report's bench.
    pub speech_threshold: f32,
    /// Below this p(sentence end), the listener waits longer: on testers'
    /// labelled pauses, 0.5 cut sentences wrongly ended at a thinking pause
    /// from 24 to 17 of 462.
    pub doubt_below: f32,
    /// The most of a pause put into a held stream.
    pub max_gap: Duration,
    /// Past this much audio, a held stream starts a new window at its next
    /// sure sentence end.
    pub max_window: Duration,
    /// Past this much, it starts one even mid-sentence.
    pub longest_window: Duration,
}

impl NanoConfig {
    /// A special word's bonus by its length in tokens, at the slider's
    /// `boost`.
    fn bonus(&self, boost: f32) -> impl Fn(usize) -> f32 + use<> {
        let (per_token, most) = (boost * self.bonus_per_token, self.bonus_tokens);
        move |n| per_token * n.min(most) as f32
    }
}

impl Default for NanoConfig {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Self {
            threads: cores.clamp(1, 4),
            beam: 4,
            bonus_per_token: 2.0,
            bonus_tokens: 4,
            speech_threshold: 0.086,
            doubt_below: 0.5,
            max_gap: Duration::from_secs(1),
            max_window: Duration::from_secs(12),
            longest_window: Duration::from_secs(20),
        }
    }
}

/// What [`NanoAsr`] runs: the model and the gate, apart so the stream's
/// logic can be tested without them.
trait Engine: Send {
    /// Decodes `audio` after `prefix`.
    fn decode(&mut self, tokens: &Tokens, audio: &[f32], prefix: &[u32], trie: Option<&Trie>) -> Result<Decoded, AsrError>;

    /// How likely `audio` is someone speaking.
    fn speech(&mut self, audio: &[f32]) -> f32;

    /// The mean magnitude of the encoder's cross-attention keys and values
    /// for `audio`: a fingerprint of how this machine runs the encoder.
    fn heard(&mut self, audio: &[f32]) -> Result<(f32, f32), AsrError>;
}

struct Onnx {
    model: model::Model,
    tagger: gate::Tagger,
    beam: usize,
}

impl Engine for Onnx {
    fn decode(&mut self, tokens: &Tokens, audio: &[f32], prefix: &[u32], trie: Option<&Trie>) -> Result<Decoded, AsrError> {
        let heard = self.model.encode(audio)?;
        decode::decode(&mut self.model.decoder(&heard), tokens, prefix, self.beam, trie)
    }

    fn speech(&mut self, audio: &[f32]) -> f32 {
        self.tagger.speech(audio)
    }

    fn heard(&mut self, audio: &[f32]) -> Result<(f32, f32), AsrError> {
        self.model.encode(audio)?.mean_abs()
    }
}

/// Nano as a [`StreamingAsr`].
pub struct NanoAsr {
    engine: Box<dyn Engine>,
    vocab: Vocab,
    tokens: Tokens,
    config: NanoConfig,
    trie: Option<Trie>,
    /// The window's audio: utterances heard, and the pauses between them.
    audio: Vec<f32>,
    /// Silence at the end of `audio`, put in for pauses.
    silence: usize,
    /// The utterance being spoken.
    utterance: Vec<f32>,
    /// The text of the stream's earlier windows, no longer decoded.
    committed: String,
    /// The window's tokens as held: its words, without the marks after the
    /// last, which the next decode chooses again.
    prefix: Vec<u32>,
    /// The stream's text at the last decode, marks included.
    text: String,
    /// p(sentence end) after the last word, at the last decode.
    p_end: f32,
}

impl NanoAsr {
    /// Loads Nano from `model_dir` (`encoder.int8.onnx`,
    /// `decoder.int8.onnx`, `vocab.txt`) and the tagger from `tagger_dir`
    /// (`model.int8.onnx`, `class_labels_indices.csv`), and decodes a second
    /// of quiet so the first utterance doesn't pay for setting up.
    pub fn new(model_dir: &Path, tagger_dir: &Path, config: &NanoConfig) -> Result<Self, AsrError> {
        let vocab = Vocab::load(&model_dir.join("vocab.txt"))?;
        let model = model::Model::load(model_dir, config.threads.max(1), vocab.len())?;
        let tagger = gate::Tagger::load(tagger_dir, config.threads.clamp(1, 2))?;
        let mut asr = Self::with_engine(Box::new(Onnx { model, tagger, beam: config.beam }), vocab, config)?;
        asr.warm_up()?;
        Ok(asr)
    }

    fn with_engine(engine: Box<dyn Engine>, vocab: Vocab, config: &NanoConfig) -> Result<Self, AsrError> {
        let tokens = Tokens::new(&vocab)?;
        Ok(Self {
            engine,
            vocab,
            tokens,
            config: config.clone(),
            trie: None,
            audio: Vec::new(),
            silence: 0,
            utterance: Vec::new(),
            committed: String::new(),
            prefix: Vec::new(),
            text: String::new(),
            p_end: 1.0,
        })
    }

    /// Decodes a second of a quiet tone. Every machine that runs Nano right
    /// decodes it to the same one token, and hears it nearly the same (the
    /// runtime's build shifts the magnitudes a little), so the numbers it
    /// logs tell one that doesn't (docs/telemetry.md, `Nano warmed up`).
    /// `heard` runs the encoder once more than the decode needs: a second of
    /// audio, once per load, for a fingerprint taken before anyone speaks.
    fn warm_up(&mut self) -> Result<(), AsrError> {
        let started = Instant::now();
        let quiet: Vec<f32> = (0..SAMPLE_RATE).map(|k| 0.01 * (k as f32 * 0.05).sin()).collect();
        let speech = self.engine.speech(&quiet);
        let heard = self.engine.heard(&quiet)?;
        let decoded = self.engine.decode(&self.tokens, &quiet, &[], None)?;
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            speech,
            heard_k = heard.0,
            heard_v = heard.1,
            tokens = decoded.tokens.len(),
            first = decoded.tokens.first().copied(),
            "Nano warmed up"
        );
        Ok(())
    }

    fn reset(&mut self) {
        self.audio.clear();
        self.silence = 0;
        self.utterance.clear();
        self.committed.clear();
        self.prefix.clear();
        self.text.clear();
        self.p_end = 1.0;
    }

    /// Puts up to `samples` of silence into the window, never more than
    /// [`NanoConfig::max_gap`] in a row, and none before its first words.
    fn pause(&mut self, samples: usize) {
        let max = samples_in(self.config.max_gap);
        let n = samples.min(max.saturating_sub(self.silence));
        if !self.audio.is_empty() && n > 0 {
            self.audio.resize(self.audio.len() + n, 0.0);
            self.silence += n;
        }
    }

    /// The utterance ended: gates it, and decodes the window with it.
    /// Whether it was heard as speech.
    fn take_utterance(&mut self) -> Result<bool, BoxError> {
        if self.utterance.is_empty() {
            return Ok(false);
        }
        let utterance = std::mem::take(&mut self.utterance);
        let started = Instant::now();
        let speech = self.engine.speech(&utterance);
        let passed = speech >= self.config.speech_threshold;
        tracing::info!(
            speech,
            passed,
            audio_s = utterance.len() as f32 / SAMPLE_RATE as f32,
            ms = started.elapsed().as_millis() as u64,
            "Nano's gate"
        );
        if !passed {
            // Heard as a pause.
            self.pause(utterance.len());
            return Ok(false);
        }
        let mut audio = self.audio.clone();
        audio.extend_from_slice(&utterance);
        let started = Instant::now();
        let decoded = self.decode_unlooped(&audio)?;
        tracing::info!(
            audio_s = audio.len() as f32 / SAMPLE_RATE as f32,
            prefix = self.prefix.len(),
            p_end = decoded.p_end,
            ms = started.elapsed().as_millis() as u64,
            "Nano decoded"
        );
        if let Some(cut) = decoded.cut_off {
            // Numbers only: the token's id, never its text (telemetry).
            let new = decoded.tokens.len() - self.prefix.len();
            if cut.degenerate() {
                // The same few tokens to the length limit (". . . ." on a
                // tester's PC in 0.1.26), even without the special words:
                // no transcript, so nothing is typed, and the stream goes
                // on as though it was a pause.
                tracing::warn!(
                    audio_s = audio.len() as f32 / SAMPLE_RATE as f32,
                    prefix = self.prefix.len(),
                    new,
                    period = cut.period,
                    token = cut.last,
                    "Nano's decode ran away, so nothing is typed"
                );
                self.pause(utterance.len());
                return Ok(false);
            }
            tracing::warn!(audio_s = audio.len() as f32 / SAMPLE_RATE as f32, prefix = self.prefix.len(), new, "Nano's decode reached its length limit");
        }
        (self.audio, self.silence) = (audio, 0);
        let words = decoded.tokens.iter().rposition(|&t| !self.tokens.is_mark(t)).map_or(0, |j| j + 1);
        self.prefix = decoded.tokens[..words].to_vec();
        self.p_end = decoded.p_end;
        self.text = join(&self.committed, &self.vocab.text(&decoded.tokens));
        Ok(true)
    }
}

impl NanoAsr {
    /// Decodes `audio` after the prefix. With special words, a decode that
    /// went round in a loop ([`Repeat::looks_looped`], or cut off at the
    /// limit on a few tokens) is decoded again without them, and that's
    /// kept if it goes round less: the bonus can push the decode off course
    /// once, and the model's own likelihood can then keep it going.
    fn decode_unlooped(&mut self, audio: &[f32]) -> Result<Decoded, AsrError> {
        let decoded = self.engine.decode(&self.tokens, audio, &self.prefix, self.trie.as_ref())?;
        if self.trie.is_none() {
            return Ok(decoded);
        }
        let new = |d: &Decoded| self.vocab.text(&d.tokens[self.prefix.len()..]);
        let repeat = Repeat::of(&new(&decoded));
        let ran_away = decoded.cut_off.is_some_and(|c| c.degenerate());
        if !ran_away && !repeat.looks_looped() {
            return Ok(decoded);
        }
        let plain = self.engine.decode(&self.tokens, audio, &self.prefix, None)?;
        let plain_repeat = Repeat::of(&new(&plain));
        let plain_ran_away = plain.cut_off.is_some_and(|c| c.degenerate());
        let kept_plain = ran_away || (!plain_ran_away && plain_repeat.rounds < repeat.rounds);
        // Numbers only (telemetry).
        tracing::warn!(
            audio_s = audio.len() as f32 / SAMPLE_RATE as f32,
            prefix = self.prefix.len(),
            new = decoded.tokens.len() - self.prefix.len(),
            ran_away,
            unit = repeat.unit,
            rounds = repeat.rounds,
            words = repeat.words,
            plain_rounds = plain_repeat.rounds,
            plain_words = plain_repeat.words,
            kept_plain,
            "Nano's decode went round in a loop with the special words, so it was decoded without them"
        );
        Ok(if kept_plain { plain } else { decoded })
    }
}

/// `a` and then `b`, with a space between when both have words.
fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a} {b}"),
    }
}

fn samples_in(d: Duration) -> usize {
    (d.as_secs_f64() * f64::from(SAMPLE_RATE)) as usize
}

impl StreamingAsr for NanoAsr {
    fn start(&mut self) -> Result<(), BoxError> {
        self.reset();
        Ok(())
    }

    /// Nothing until the utterance ends: Nano decodes whole utterances.
    fn feed(&mut self, samples: &[f32]) -> Result<Option<String>, BoxError> {
        self.utterance.extend_from_slice(samples);
        Ok(None)
    }

    fn finish(&mut self) -> Result<String, BoxError> {
        self.take_utterance()?;
        let text = std::mem::take(&mut self.text);
        self.reset();
        Ok(text)
    }

    fn hold(&mut self) -> Result<Option<Held>, BoxError> {
        self.take_utterance()?;
        let text = self.text.trim_end_matches(['.', '?', '!']).to_string();
        let goes_on = !text.is_empty() && self.p_end < self.config.doubt_below;
        Ok(Some(Held { text, goes_on }))
    }

    fn resume(&mut self, gap: Duration) -> Result<(), BoxError> {
        let len = self.audio.len();
        let ended = self.p_end >= self.config.doubt_below && self.text.ends_with(['.', '?', '!']);
        let new_window = (ended && len > samples_in(self.config.max_window)) || len > samples_in(self.config.longest_window);
        if new_window {
            // What's held so far stays as it was decoded; mid-sentence,
            // without the mark Nano put at the pause.
            tracing::info!(audio_s = len as f32 / SAMPLE_RATE as f32, ended, "Nano starts a new window");
            self.committed = if ended { self.text.clone() } else { join(&self.committed, &self.vocab.text(&self.prefix)) };
            self.audio.clear();
            self.silence = 0;
            self.prefix.clear();
            return Ok(());
        }
        self.pause(samples_in(gap));
        Ok(())
    }

    /// Biases the decode towards the special words that need it: those
    /// with a letter or digit ([`crate::hotwords::worth_biasing`]), and
    /// not made only of words Nano has as tokens of their own, in any case
    /// ([`Vocab::has_whole`]). A whole word's token is something the model
    /// writes unaided when it's said, and the bonus, on that one token, is
    /// enough to put it between the words said: "can", "the" or "-" all
    /// through a sentence at the slider's default, and "OK" or "AI" at 2.5
    /// (2026-12-15, the JFK clip). The same goes for a word whose token is
    /// in another case: "Mid" (made up) isn't a token, but "▁mid" is, and
    /// biased, "▁M" "id" was put over a "Good"; the vocabulary's own
    /// replacement gives "mid" the listed case. The words biased are names
    /// the model can't spell, of several tokens, which none of 500
    /// LibriSpeech clips had put into them (decoder report). A word in
    /// capitals is biased capitalized ([`vocab::biased_form`]), so the
    /// decoder isn't pushed into writing capitals.
    fn set_hotwords(&mut self, words: &[String], boost: f32) -> Result<(), BoxError> {
        let listed = words.len();
        let words: Vec<Vec<u32>> = words
            .iter()
            .map(|w| w.trim())
            .filter(|w| crate::hotwords::worth_biasing(w) && !self.vocab.has_whole(w))
            .map(|w| self.vocab.encode(&vocab::biased_form(w)))
            .collect();
        tracing::info!(listed, biased = words.len(), "Nano's special words");
        self.trie = (!words.is_empty() && boost.is_finite() && boost > 0.0).then(|| Trie::new(&words, self.config.bonus(boost)));
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod model_tests;
