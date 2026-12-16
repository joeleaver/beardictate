//! Beam search over Nano's decoder, with the special words' trie and a
//! forced prefix: the words a stream already holds are fed as given, and
//! the search goes on after them having heard the whole stream's audio.
//! Also Nano's own belief that the sentence ends after the last word: the
//! probability of `.`, `?` or `!` there.

use super::bias::{State, Trie};
use super::vocab::Vocab;
use crate::AsrError;

/// The most tokens one decode adds.
pub(crate) const MAX_NEW: usize = 256;

/// A decode that reached [`MAX_NEW`] is a runaway when its last
/// `LOOP_SPAN` tokens repeat with a period of at most `LOOP_PERIOD`.
const LOOP_SPAN: usize = 64;
const LOOP_PERIOD: usize = 8;

/// Runs the decoder: what [`decode`] needs of the model.
pub(crate) trait Decoder {
    /// Its cache of what's been fed, a row per hypothesis.
    type Cache;

    /// Feeds `tokens` as one row from the start; the log-probabilities of
    /// the next token.
    fn start(&mut self, tokens: &[u32]) -> Result<(Vec<f32>, Self::Cache), AsrError>;

    /// Keeps rows `rows` of `cache` (in that order, repeats allowed) and
    /// feeds row `i` the token `tokens[i]`; the next token's
    /// log-probabilities, a vocabulary's worth per row.
    fn step(&mut self, cache: Self::Cache, rows: &[usize], tokens: &[u32]) -> Result<(Vec<f32>, Self::Cache), AsrError>;
}

/// The tokens decoding treats specially, from Nano's vocabulary.
pub(crate) struct Tokens {
    /// What every decode starts with: `▁ <|startofcontext|>
    /// <|startoftranscript|> <|pnc|> <|verbatim|> <|en|>` (English, with
    /// punctuation and casing, as spoken).
    prompt: Vec<u32>,
    end_of_text: u32,
    /// `.`, `?`, `!`: a sentence's end.
    ends: [u32; 3],
    comma: u32,
    /// Per token: whether it joins on to the word before it.
    joins: Vec<bool>,
    vocab: usize,
}

impl Tokens {
    pub(crate) fn new(vocab: &Vocab) -> Result<Self, AsrError> {
        let prompt = ["\u{2581}", "<|startofcontext|>", "<|startoftranscript|>", "<|pnc|>", "<|verbatim|>", "<|en|>"]
            .into_iter()
            .map(|p| vocab.id(p))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            prompt,
            end_of_text: vocab.id("<|endoftext|>")?,
            ends: [vocab.id(".")?, vocab.id("?")?, vocab.id("!")?],
            comma: vocab.id(",")?,
            joins: (0..vocab.len() as u32).map(|t| vocab.joins_on(t)).collect(),
            vocab: vocab.len(),
        })
    }

    /// A mark after a word, or the end of the text: what the held text
    /// drops so the next decode can choose it again.
    pub(crate) fn is_mark(&self, t: u32) -> bool {
        t == self.end_of_text || t == self.comma || self.ends.contains(&t)
    }

    fn p_end(&self, lp: &[f32]) -> f32 {
        self.ends.iter().map(|&t| lp[t as usize].exp()).sum()
    }
}

/// A decode's best hypothesis.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Decoded {
    /// The prefix and the new tokens, without the end of text.
    pub tokens: Vec<u32>,
    /// p(`.` `?` `!`) right after the last word (before any mark):
    /// Nano's belief that the sentence ends there.
    pub p_end: f32,
    /// Set when the decode never ended: it reached the most tokens a
    /// decode adds.
    pub cut_off: Option<CutOff>,
}

/// A decode that never ended: how its last tokens look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CutOff {
    /// The shortest period, in tokens, its last [`LOOP_SPAN`] tokens repeat
    /// with, if it's at most [`LOOP_PERIOD`]: a degenerate decode, such as
    /// one token said over and over.
    pub period: Option<usize>,
    /// Its last token.
    pub last: u32,
}

impl CutOff {
    /// `new`, a decode's tokens, ended by the length limit.
    pub(crate) fn of(new: &[u32]) -> Self {
        let tail = &new[new.len().saturating_sub(LOOP_SPAN)..];
        let period = (1..=LOOP_PERIOD).find(|&p| tail.len() >= LOOP_SPAN && tail.iter().skip(p).zip(tail).all(|(a, b)| a == b));
        Self { period, last: new.last().copied().unwrap_or(0) }
    }

    /// The decode went round in a loop: what it gives is no transcript.
    pub(crate) fn degenerate(&self) -> bool {
        self.period.is_some()
    }
}

#[derive(Clone)]
struct Hyp {
    tokens: Vec<u32>,
    /// p(sentence end) before each new token.
    p_end: Vec<f32>,
    score: f32,
    bias: State,
}

impl Hyp {
    /// Its score per new token, which hypotheses of different lengths are
    /// compared by.
    fn normal(&self, prefix: usize) -> f32 {
        self.score / (self.tokens.len() - prefix).max(1) as f32
    }
}

/// The `k` likeliest tokens of `lp`.
fn top_k(lp: &[f32], k: usize) -> Vec<u32> {
    let mut idx: Vec<u32> = (0..lp.len() as u32).collect();
    let k = k.clamp(1, idx.len());
    idx.select_nth_unstable_by(k - 1, |a, b| lp[*b as usize].total_cmp(&lp[*a as usize]));
    idx.truncate(k);
    idx
}

fn log_softmax(x: &[f32]) -> Vec<f32> {
    let max = x.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let log_sum = max + x.iter().map(|v| (v - max).exp()).sum::<f32>().ln();
    x.iter().map(|v| v - log_sum).collect()
}

/// Decodes with `beam` hypotheses after `prefix`, scoring the special
/// words in `trie`.
pub(crate) fn decode<D: Decoder>(dec: &mut D, tokens: &Tokens, prefix: &[u32], beam: usize, trie: Option<&Trie>) -> Result<Decoded, AsrError> {
    let beam = beam.max(1);
    let n = tokens.vocab;
    let mut first = tokens.prompt.clone();
    first.extend_from_slice(prefix);
    let (logits, mut cache) = dec.start(&first)?;
    let mut lps = vec![log_softmax(&logits[..n])];
    // The bias goes on from the prefix: the special words it holds are
    // said, and earn nothing again.
    let bias = trie.map(|t| t.after(prefix, |p| tokens.joins.get(p as usize).copied().unwrap_or(false))).unwrap_or_default();
    let mut live = vec![Hyp { tokens: prefix.to_vec(), p_end: vec![], score: 0.0, bias }];
    let mut finished: Vec<Hyp> = Vec::new();
    loop {
        let mut candidates: Vec<(f32, usize, u32, State)> = Vec::new();
        for (h, hyp) in live.iter().enumerate() {
            let lp = &lps[h];
            let mut options = top_k(lp, beam.max(2));
            if let Some(trie) = trie {
                for c in trie.candidates(&hyp.bias) {
                    if (c as usize) < n && !options.contains(&c) {
                        options.push(c);
                    }
                }
            }
            for t in options {
                let (bonus, bias) = match trie {
                    // Ending gives back what an unfinished word earned.
                    Some(trie) if t == tokens.end_of_text => (-trie.pending(&hyp.bias), State::default()),
                    Some(trie) => trie.advance(&hyp.bias, t, tokens.joins[t as usize]),
                    None => (0.0, hyp.bias.clone()),
                };
                candidates.push((hyp.score + lp[t as usize] + bonus, h, t, bias));
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut next: Vec<Hyp> = Vec::new();
        let mut rows = Vec::new();
        for (score, h, t, bias) in candidates {
            let mut hyp = live[h].clone();
            hyp.p_end.push(tokens.p_end(&lps[h]));
            (hyp.score, hyp.bias) = (score, bias);
            if t == tokens.end_of_text || hyp.tokens.len() - prefix.len() >= MAX_NEW {
                // Cut off by the limit, it gives back what an unfinished
                // word earned, as an end does. Its score and bias are for
                // one more token (`t`) than it holds.
                if let Some(trie) = trie.filter(|_| t != tokens.end_of_text) {
                    hyp.score -= trie.pending(&hyp.bias);
                }
                finished.push(hyp);
                if beam == 1 {
                    break;
                }
            } else {
                hyp.tokens.push(t);
                next.push(hyp);
                rows.push(h);
            }
            if next.len() >= beam {
                break;
            }
        }
        // The best `beam` finished are kept: an unlikely one that ended
        // early doesn't take the place of a likelier one still going.
        finished.sort_by(|a, b| b.normal(prefix.len()).total_cmp(&a.normal(prefix.len())));
        finished.truncate(beam);
        if next.is_empty() || (beam == 1 && !finished.is_empty()) {
            break;
        }
        let normals: Vec<f32> = next.iter().map(|h| h.normal(prefix.len())).collect();
        let best_live = normals.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        // Done: nothing still going can beat the best finished one, or all
        // `beam` kept beat the best still going.
        let (best, worst) = (finished.first().map(|h| h.normal(prefix.len())), finished.last().map(|h| h.normal(prefix.len())));
        if best.is_some_and(|b| best_live < b) || (finished.len() >= beam && worst.is_some_and(|w| best_live <= w)) {
            break;
        }
        let last: Vec<u32> = next.iter().map(|h| *h.tokens.last().expect("a new token was pushed")).collect();
        let (logits, c) = dec.step(cache, &rows, &last)?;
        cache = c;
        lps = (0..next.len()).map(|i| log_softmax(&logits[i * n..(i + 1) * n])).collect();
        live = next;
    }
    let Some(best) = finished.into_iter().next() else {
        return Ok(Decoded { tokens: prefix.to_vec(), p_end: 0.0, cut_off: None });
    };
    // p_end[i] came before new token i; the sentence's end would follow the
    // last word, before any trailing marks.
    let new = &best.tokens[prefix.len()..];
    let after_words = new.iter().rposition(|&t| !tokens.is_mark(t)).map_or(0, |j| j + 1);
    let p_end = best.p_end.get(after_words).or(best.p_end.last()).copied().unwrap_or(0.0);
    let cut_off = (new.len() >= MAX_NEW).then(|| CutOff::of(new));
    Ok(Decoded { tokens: best.tokens, p_end, cut_off })
}

#[cfg(test)]
#[path = "decode_tests.rs"]
mod tests;
