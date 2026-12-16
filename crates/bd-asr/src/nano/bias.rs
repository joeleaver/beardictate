//! Special words for Nano: a prefix trie over each word's tokens, which the
//! beam search scores against (decoder report,
//! docs/research/2026-12-nano-decoder.md).
//!
//! A token that goes on along a word's path earns a share of the word's
//! bonus (the bonus over the tokens of the shortest word through it). A
//! path left before its word is complete gives back what it earned; a word
//! completed keeps it.
//!
//! **A word's bonus grows with its tokens**, up to a cap ([`Trie::new`]
//! takes it as a function of the word's length; [`super::NanoConfig`] sets
//! it). Each token is one step where the model is pushed off what it
//! heard, so each step's push is bounded: a short name can't take the
//! whole bonus on a token or two and beat an ordinary word the model was
//! sure of. Up to 0.1.29 every word earned the same (boost × 7), so at the
//! top of the slider's band a two-token name typed over a word that sounded
//! nothing like it (made up: "Fenn" for "fan" in "turn the fan off").
//!
//! **Each special word earns once per decode.** A word completed is said,
//! and a word said earns nothing again in that decode, the words already
//! held in the decode's prefix counted too ([`Trie::after`]). So the most a
//! decode can earn is each listed word's bonus once, however its tokens
//! are repeated, alternated or mixed with other words: no repetition of any
//! shape pays. A longer word through a said one still earns its own share
//! ("Port" said, "Port Varrow" earns as itself), and the said one's tokens
//! on its way earn only on the longer word's behalf, given back unless it's
//! completed.
//!
//! **A word is complete only where it ends.** Its last token earns, but the
//! word is said, and keeps its bonus, only if the token after it doesn't
//! join on to it: a new word, a mark, or the end of the text. A short
//! special word that's the start of a longer word ("Gor" listed, and
//! "▁G" "or" "don" written: made-up) was paid for its tokens, and the
//! model's own prior then finished it as the longer word, which wasn't
//! listed or said; now that bonus goes back.
//!
//! Before (0.1.28), a word earned again whenever some other word came
//! between, so "Mid morning, Mid morning …" (a made-up common word put
//! over "Good") earned on every round and was typed dozens of times
//! (docs/research/2026-12-nano-dots.md). A name said twice in one decode
//! now gets help only the first time; the second has the first in the
//! decoder's own context, which is what spells it.
//!
//! What goes into the trie is chosen before it ([`super::NanoAsr`]'s
//! `set_hotwords`): no word that is only marks, and no word Nano already
//! writes as one token of its own, in any case. A bonus on one cheap token
//! is enough to put it between the words said ("- Ask - not - what").

use std::collections::HashMap;

#[derive(Default)]
struct Node {
    children: HashMap<u32, usize>,
    /// The word that ends here.
    word: Option<usize>,
    /// The words whose path passes through here or ends here, shortest
    /// first.
    through: Vec<usize>,
}

/// The special words' tokens, merged into one trie.
pub(crate) struct Trie {
    nodes: Vec<Node>,
    /// Each word's bonus per token: its bonus over its length.
    per_token: Vec<f32>,
    /// Each word's bonus: the most it banks when completed.
    bonus: Vec<f32>,
}

/// Where one hypothesis is in the trie, and which words it has said.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    node: usize,
    /// What the path being followed has earned, given back if it's left.
    earned: f32,
    /// The words said in this decode, prefix included, ascending: none
    /// earns again.
    said: Vec<usize>,
    /// The word completed at the last token: said, and its bonus banked,
    /// only if the next token doesn't join on to it.
    done: Option<usize>,
}

impl State {
    fn has_said(&self, w: usize) -> bool {
        self.said.binary_search(&w).is_ok()
    }
}

impl Trie {
    /// The trie for `words` (each a word's tokens; repeats and empty ones
    /// are dropped), a word of `n` tokens worth `bonus(n)` in
    /// log-probability.
    pub(crate) fn new(words: &[Vec<u32>], bonus: impl Fn(usize) -> f32) -> Self {
        let mut unique: Vec<&Vec<u32>> = Vec::new();
        for w in words {
            if !w.is_empty() && !unique.contains(&w) {
                unique.push(w);
            }
        }
        let mut nodes = vec![Node::default()];
        for (w, tokens) in unique.iter().enumerate() {
            let mut n = 0;
            for &t in tokens.iter() {
                n = match nodes[n].children.get(&t) {
                    Some(&c) => c,
                    None => {
                        nodes.push(Node::default());
                        let c = nodes.len() - 1;
                        nodes[n].children.insert(t, c);
                        c
                    }
                };
                nodes[n].through.push(w);
            }
            nodes[n].word = Some(w);
        }
        for node in &mut nodes {
            node.through.sort_by_key(|&w| (unique[w].len(), w));
        }
        let bonus: Vec<f32> = unique.iter().map(|w| bonus(w.len())).collect();
        Self { nodes, per_token: unique.iter().zip(&bonus).map(|(w, b)| b / w.len() as f32).collect(), bonus }
    }

    /// What reaching `node` earns for `s`: the share of the shortest word
    /// through it that `s` hasn't said, or nothing if it has said them all.
    fn share(&self, node: usize, s: &State) -> f32 {
        self.nodes[node].through.iter().find(|&&w| !s.has_said(w)).map_or(0.0, |&w| self.per_token[w])
    }

    /// The state after the forced `prefix` (`joins` says which tokens
    /// join on to the word before them): where it is, and the words it
    /// said, which earn nothing more in this decode. Its tokens weren't
    /// scored, so nothing is pending.
    pub(crate) fn after(&self, prefix: &[u32], joins: impl Fn(u32) -> bool) -> State {
        let s = prefix.iter().fold(State::default(), |s, &t| self.advance(&s, t, joins(t)).1);
        State { earned: 0.0, ..s }
    }

    /// Tokens worth scoring besides the model's own best: each that goes on
    /// from where `s` is, and each that starts a word.
    pub(crate) fn candidates(&self, s: &State) -> Vec<u32> {
        let mut v: Vec<u32> = self.nodes[s.node].children.keys().copied().collect();
        if s.node != 0 {
            v.extend(self.nodes[0].children.keys().copied());
        }
        v
    }

    /// The score change, and the state after, when `token` follows `s`.
    /// `joins`: the token goes on with the word before it, with no space
    /// or mark between ("theval" after "Kor"), so that word wasn't said as
    /// listed.
    pub(crate) fn advance(&self, s: &State, token: u32, joins: bool) -> (f32, State) {
        let mut delta = 0.0;
        let (mut from, mut earned, mut said) = (s.node, s.earned, s.said.clone());
        if let Some(w) = s.done.filter(|_| !joins) {
            // The word completed is followed by a new word, a mark or a
            // space: said, it banks its bonus, never more (its first tokens
            // may have earned at a shorter word's rate).
            if earned > self.bonus[w] {
                delta -= earned - self.bonus[w];
            }
            said.insert(said.binary_search(&w).unwrap_err(), w);
            earned = 0.0;
        }
        if from != 0 && !self.nodes[from].children.contains_key(&token) {
            // The path is left unfinished, or a word completed went on as
            // another ("Kor" into "Kortheval"): what it earned goes back.
            delta -= earned;
            (from, earned) = (0, 0.0);
        }
        let Some(&next) = self.nodes[from].children.get(&token) else {
            return (delta, State { node: 0, earned: 0.0, said, done: None });
        };
        let mut s = State { node: next, earned, said, done: None };
        let bonus = self.share(next, &s);
        delta += bonus;
        s.earned += bonus;
        match self.nodes[next].word {
            // A word said before: what it earned is a longer word's, given
            // back unless that's completed. With none, it goes back now.
            Some(w) if s.has_said(w) => {
                if self.nodes[next].children.is_empty() {
                    delta -= s.earned;
                    (s.node, s.earned) = (0, 0.0);
                }
            }
            // Complete, if the next token doesn't join on to it.
            Some(w) => s.done = Some(w),
            None => {}
        }
        (delta, s)
    }

    /// What a hypothesis gives back if it ends here: what it earned on a
    /// path still unfinished. A word just completed is said at the end, so
    /// it keeps its bonus.
    pub(crate) fn pending(&self, s: &State) -> f32 {
        match s.done {
            Some(w) => (s.earned - self.bonus[w]).max(0.0),
            None => s.earned,
        }
    }
}

#[cfg(test)]
#[path = "bias_tests.rs"]
mod tests;
