//! Special words for Nano: a prefix trie over each word's tokens, which the
//! beam search scores against (decoder report,
//! docs/research/2026-12-nano-decoder.md).
//!
//! A token that goes on along a word's path earns a share of the word's
//! bonus (the bonus over the tokens of the shortest word through it). A
//! path left before its word is complete gives back what it earned; a word
//! completed keeps it.
//!
//! Two rules keep a bonus from sustaining a run of words that weren't said:
//! - **The same word straight after itself earns nothing**, so a bonus
//!   can't make "Claude Claude Claude" out of one "Claude".
//! - **At most [`RUN`] special words in a row earn**, with no other word
//!   said between them. A word said is one with a letter or digit, so a
//!   mark between two special words, or a bare "▁", doesn't end the run;
//!   the first letter of a word that starts "▁" "K" … does. Before, two
//!   words that share a token ("-" and "------", "." and ".com") took
//!   turns: each, started straight after the other, earned again, and
//!   every decode ran to its length limit on that token
//!   (docs/research/2026-12-nano-dots.md). Any two words could do it
//!   ("Ysolde Thrane Ysolde Thrane"). Two in a row still lets a first name
//!   and a surname each earn.
//!
//! What goes into the trie is chosen before it ([`super::NanoAsr`]'s
//! `set_hotwords`): no word that is only marks, and no word Nano already
//! writes as one token of its own. A bonus on one cheap token is enough to
//! put it between the words said ("- Ask - not - what"), and neither rule
//! here can tell that from a word said.

use std::collections::HashMap;

/// The most special words in a row that earn, with no other word said between
/// them.
pub(crate) const RUN: u8 = 2;

#[derive(Default)]
struct Node {
    children: HashMap<u32, usize>,
    /// The word that ends here.
    word: Option<usize>,
    /// The words whose path passes through here or ends here, ascending.
    reach: Vec<usize>,
    /// Bonus for the token that reaches this node.
    share: f32,
}

/// The special words' tokens, merged into one trie.
pub(crate) struct Trie {
    nodes: Vec<Node>,
}

/// Where one hypothesis is in the trie.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct State {
    node: usize,
    /// What the path being followed has earned, given back if it's left.
    earned: f32,
    /// The word just completed, which earns nothing again straight after.
    guard: Option<usize>,
    /// How many special words have started back to back, with no other
    /// word between them, this one included.
    run: u8,
    /// The path being followed started past [`RUN`]: it earns nothing.
    capped: bool,
    /// The guard and run from before the path being followed started (or
    /// from its last word completed), for a path left with nothing said.
    before: (Option<usize>, u8),
    /// The word being written, from the last token that started one, has a
    /// letter or digit.
    letters: bool,
}

/// What a token is, for telling a word said from a mark between words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Piece {
    /// It starts a word: "▁the", "▁-", a bare "▁".
    pub(crate) starts_word: bool,
    /// It has a letter or digit: "▁the", "aude"; not "▁-", "▁" or ".".
    pub(crate) letters: bool,
}

impl Trie {
    /// The trie for `words` (each a word's tokens; repeats and empty ones
    /// are dropped), each worth `bonus` in log-probability.
    pub(crate) fn new(words: &[Vec<u32>], bonus: f32) -> Self {
        let mut unique: Vec<&Vec<u32>> = Vec::new();
        for w in words {
            if !w.is_empty() && !unique.contains(&w) {
                unique.push(w);
            }
        }
        let mut nodes = vec![Node::default()];
        let mut shortest = vec![usize::MAX];
        for (w, tokens) in unique.iter().enumerate() {
            let mut n = 0;
            nodes[0].reach.push(w);
            for &t in tokens.iter() {
                n = match nodes[n].children.get(&t) {
                    Some(&c) => c,
                    None => {
                        nodes.push(Node::default());
                        shortest.push(usize::MAX);
                        let c = nodes.len() - 1;
                        nodes[n].children.insert(t, c);
                        c
                    }
                };
                nodes[n].reach.push(w);
                shortest[n] = shortest[n].min(tokens.len());
            }
            nodes[n].word = Some(w);
        }
        for (node, shortest) in nodes.iter_mut().zip(shortest) {
            node.share = if shortest == usize::MAX { 0.0 } else { bonus / shortest as f32 };
        }
        Self { nodes }
    }

    /// Whether reaching `node` earns: some word other than the guarded one
    /// goes through it.
    fn earns(&self, node: usize, guard: Option<usize>) -> bool {
        self.nodes[node].reach.iter().any(|&w| Some(w) != guard)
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

    /// The score change, and the state after, when `token` (a `piece` of
    /// that kind) follows `s`.
    pub(crate) fn advance(&self, s: &State, token: u32, piece: Piece) -> (f32, State) {
        // Whether the word being written has a letter or digit with this token.
        let letters = piece.letters || (!piece.starts_word && s.letters);
        let mut delta = 0.0;
        let (mut guard, mut run) = (s.guard, s.run);
        let mut from = s.node;
        if from != 0 && !self.nodes[from].children.contains_key(&token) {
            // The path is left unfinished: what it earned goes back.
            delta -= s.earned;
            if self.nodes[from].word.is_none() && !s.letters {
                // Nothing said on it ("▁" then "-"): as if it never started.
                // One left with letters still counts in the run: the bonus
                // put it there, so it mustn't end the run.
                (guard, run) = s.before;
            }
            from = 0;
        }
        let Some(&next) = self.nodes[from].children.get(&token) else {
            // An ordinary token. The one that gives a word its first letter
            // or digit ends the run of special words; a mark, a bare "▁" or
            // a word's later pieces don't.
            let had = !piece.starts_word && s.letters;
            if letters && !had {
                (guard, run) = (None, 0);
            }
            return (delta, State { guard, run, letters, ..State::default() });
        };
        let (earned, before, capped) = if from != 0 {
            // Going on along the same path.
            (s.earned, s.before, s.capped)
        } else {
            // A special word starts.
            let before = (guard, run);
            run = run.saturating_add(1);
            (0.0, before, run > RUN)
        };
        if from == 0 && guard.is_some_and(|g| self.nodes[next].reach.binary_search(&g).is_err()) {
            // Another word starts: the guard was only against its own.
            guard = None;
        }
        let bonus = if !capped && self.earns(next, guard) { self.nodes[next].share } else { 0.0 };
        delta += bonus;
        let node = &self.nodes[next];
        let s = State { node: next, earned: earned + bonus, guard, run, capped, before, letters };
        match node.word {
            // Complete: it keeps its bonus, and goes on only if a longer
            // word does; leaving that longer one leaves this one said.
            Some(w) => {
                let node = if node.children.is_empty() { 0 } else { next };
                (delta, State { node, earned: 0.0, guard: Some(w), before: (Some(w), run), ..s })
            }
            None => (delta, s),
        }
    }

    /// What a hypothesis has earned on a path still unfinished, which it
    /// gives back if it ends there.
    pub(crate) fn pending(s: &State) -> f32 {
        s.earned
    }
}

#[cfg(test)]
#[path = "bias_tests.rs"]
mod tests;
