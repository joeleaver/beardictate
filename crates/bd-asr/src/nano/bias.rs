//! Special words for Nano: a prefix trie over each word's tokens, which the
//! beam search scores against (decoder report,
//! docs/research/2026-12-nano-decoder.md).
//!
//! A token that goes on along a word's path earns a share of the word's
//! bonus (the bonus over the tokens of the shortest word through it). A
//! path left before its word is complete gives back what it earned; a word
//! completed keeps it. A word just completed earns nothing if it starts
//! again as the very next word, so a bonus can't make "Claude Claude
//! Claude" out of one "Claude".

use std::collections::HashMap;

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

    /// The score change, and the state after, when `token` follows `s`;
    /// `starts_word` says whether `token` begins a new word.
    pub(crate) fn advance(&self, s: &State, token: u32, starts_word: bool) -> (f32, State) {
        let mut delta = 0.0;
        let mut guard = s.guard;
        let mut from = s.node;
        if from != 0 && !self.nodes[from].children.contains_key(&token) {
            // The path is left unfinished: what it earned goes back.
            delta -= s.earned;
            from = 0;
        }
        let earned = if from == s.node { s.earned } else { 0.0 };
        let Some(&next) = self.nodes[from].children.get(&token) else {
            if starts_word {
                guard = None;
            }
            return (delta, State { node: 0, earned: 0.0, guard });
        };
        if from == 0 && guard.is_some_and(|g| self.nodes[next].reach.binary_search(&g).is_err()) {
            // Another word starts: the guard was only against its own.
            guard = None;
        }
        let bonus = if self.earns(next, guard) { self.nodes[next].share } else { 0.0 };
        delta += bonus;
        let node = &self.nodes[next];
        match node.word {
            // Complete: it keeps its bonus, and goes on only if a longer word does.
            Some(w) => (delta, State { node: if node.children.is_empty() { 0 } else { next }, earned: 0.0, guard: Some(w) }),
            None => (delta, State { node: next, earned: earned + bonus, guard }),
        }
    }

    /// What a hypothesis has earned on a path still unfinished, which it
    /// gives back if it ends there.
    pub(crate) fn pending(s: &State) -> f32 {
        s.earned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Follows `tokens` from the root (every token starts a word unless
    /// listed in `inside`), summing the score.
    fn walk(trie: &Trie, tokens: &[u32], inside: &[u32]) -> (f32, State) {
        tokens.iter().fold((0.0, State::default()), |(score, s), &t| {
            let (d, next) = trie.advance(&s, t, !inside.contains(&t));
            (score + d, next)
        })
    }

    #[test]
    fn a_word_earns_its_bonus_shared_over_its_tokens() {
        let trie = Trie::new(&[vec![1, 2, 3]], 9.0);
        let (score, s) = walk(&trie, &[1, 2, 3], &[2, 3]);
        assert!((score - 9.0).abs() < 1e-5 && Trie::pending(&s) == 0.0);
        let (score, s) = walk(&trie, &[1, 2], &[2]);
        assert!((score - 6.0).abs() < 1e-5 && (Trie::pending(&s) - 6.0).abs() < 1e-5);
        // Left before its end: all of it goes back.
        let (score, _) = walk(&trie, &[1, 2, 7], &[2]);
        assert!(score.abs() < 1e-5);
    }

    #[test]
    fn the_word_just_said_earns_nothing_again() {
        let trie = Trie::new(&[vec![5]], 4.0);
        let (score, _) = walk(&trie, &[5, 5, 5], &[]);
        assert!((score - 4.0).abs() < 1e-5, "{score}");
        // After another word, it earns again.
        let (score, _) = walk(&trie, &[5, 9, 5], &[]);
        assert!((score - 8.0).abs() < 1e-5, "{score}");
    }

    #[test]
    fn a_prefix_word_and_a_longer_one_both_earn() {
        let trie = Trie::new(&[vec![1], vec![1, 2], vec![1]], 4.0);
        // "1" completes the short word (4) and goes on into the long one,
        // whose second token earns its half of 4.
        let (score, s) = walk(&trie, &[1, 2], &[2]);
        assert!((score - 6.0).abs() < 1e-5 && s.node == 0, "{score}");
        assert_eq!(trie.candidates(&walk(&trie, &[1], &[]).1).len(), 2);
    }

    #[test]
    fn many_words_fit() {
        // More words than a 64-bit mask could hold.
        let words: Vec<Vec<u32>> = (0..200).map(|w| vec![1000 + w, 7]).collect();
        let trie = Trie::new(&words, 2.0);
        let (score, _) = walk(&trie, &[1150, 7], &[7]);
        assert!((score - 2.0).abs() < 1e-5);
        assert_eq!(trie.candidates(&State::default()).len(), 200);
    }
}
