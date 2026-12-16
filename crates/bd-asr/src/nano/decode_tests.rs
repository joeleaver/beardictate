use super::*;
use crate::nano::vocab::Vocab;

/// Pieces: the prompt's and the marks, then words.
const PIECES: &[&str] = &[
    "<unk>", "<|endoftext|>", "<|startofcontext|>", "<|startoftranscript|>", "<|pnc|>", "<|verbatim|>", "<|en|>",
    "\u{2581}", ".", "?", "!", ",", "\u{2581}hello", "\u{2581}world", "\u{2581}clod", "\u{2581}Cl", "aude", "\u{2581}there",
];

fn vocab() -> Vocab {
    Vocab::parse(&PIECES.iter().enumerate().map(|(i, p)| format!("{i}\t{p}\n")).collect::<String>()).unwrap()
}

fn id(piece: &str) -> u32 {
    PIECES.iter().position(|p| *p == piece).unwrap() as u32
}

/// A bigram model: the next token's probabilities depend on the last
/// token fed (`table`), else end the text.
struct Bigram {
    table: Vec<(u32, Vec<(u32, f32)>)>,
}

impl Bigram {
    fn logits(&self, last: u32) -> Vec<f32> {
        let mut out = vec![-30.0; PIECES.len()];
        match self.table.iter().find(|(t, _)| *t == last) {
            Some((_, next)) => next.iter().for_each(|&(t, p)| out[t as usize] = p.ln()),
            None => out[id("<|endoftext|>") as usize] = 0.0,
        }
        out
    }
}

impl Decoder for Bigram {
    type Cache = Vec<Vec<u32>>;

    fn start(&mut self, tokens: &[u32]) -> Result<(Vec<f32>, Self::Cache), AsrError> {
        Ok((self.logits(*tokens.last().unwrap()), vec![tokens.to_vec()]))
    }

    fn step(&mut self, cache: Self::Cache, rows: &[usize], tokens: &[u32]) -> Result<(Vec<f32>, Self::Cache), AsrError> {
        let cache: Vec<Vec<u32>> = rows.iter().zip(tokens).map(|(&r, &t)| [cache[r].clone(), vec![t]].concat()).collect();
        Ok((tokens.iter().flat_map(|&t| self.logits(t)).collect(), cache))
    }
}

/// After the prompt: "hello" (or "there"), "world", then "." or the end.
fn model() -> Bigram {
    Bigram {
        table: vec![
            (id("<|en|>"), vec![(id("\u{2581}hello"), 0.7), (id("\u{2581}clod"), 0.3)]),
            (id("\u{2581}hello"), vec![(id("\u{2581}world"), 0.9), (id("\u{2581}there"), 0.1)]),
            (id("\u{2581}world"), vec![(id("."), 0.8), (id("<|endoftext|>"), 0.2)]),
            (id("."), vec![(id("<|endoftext|>"), 1.0)]),
            (id("\u{2581}clod"), vec![(id("<|endoftext|>"), 1.0)]),
            (id("\u{2581}Cl"), vec![(id("aude"), 0.9), (id("<|endoftext|>"), 0.1)]),
        ],
    }
}

#[test]
fn finds_the_likeliest_text_and_its_end() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    for beam in [1, 4] {
        let d = decode(&mut model(), &tokens, &[], beam, None).unwrap();
        assert_eq!(v.text(&d.tokens), "hello world.", "beam {beam}");
        // Before the ".", after "world": p(. ? !) = 0.8.
        assert!((d.p_end - 0.8).abs() < 1e-3, "{}", d.p_end);
        assert!(tokens.is_mark(*d.tokens.last().unwrap()));
    }
}

#[test]
fn goes_on_after_a_forced_prefix() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    let d = decode(&mut model(), &tokens, &[id("\u{2581}hello")], 4, None).unwrap();
    assert_eq!(d.tokens[0], id("\u{2581}hello"));
    assert_eq!(v.text(&d.tokens), "hello world.");
    // Nothing new after the prefix: its own last word's p(end).
    let d = decode(&mut model(), &tokens, &[id("\u{2581}clod")], 4, None).unwrap();
    assert_eq!(d.tokens, [id("\u{2581}clod")]);
    assert!(d.p_end < 1e-3);
}

#[test]
fn a_special_word_wins_over_a_likelier_lookalike() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    let words = vec![vec![id("\u{2581}Cl"), id("aude")]];
    let mut m = model();
    m.table[0].1 = vec![(id("\u{2581}clod"), 0.7), (id("\u{2581}Cl"), 0.3)];
    assert_eq!(v.text(&decode(&mut m, &tokens, &[], 4, None).unwrap().tokens), "clod");
    let trie = Trie::new(&words, |_| 4.0);
    assert_eq!(v.text(&decode(&mut m, &tokens, &[], 4, Some(&trie)).unwrap().tokens), "Claude");
}

#[test]
fn a_decode_that_never_ends_is_cut_off() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    // "." after "." for ever: ". . . ." on a tester's PC.
    let mut m = model();
    m.table.retain(|(t, _)| *t != id("."));
    m.table.push((id("."), vec![(id("."), 0.99), (id("<|endoftext|>"), 0.01)]));
    m.table[0].1 = vec![(id("."), 1.0)];
    for beam in [1, 4] {
        let d = decode(&mut m, &tokens, &[], beam, None).unwrap();
        assert_eq!(d.tokens.len(), MAX_NEW, "beam {beam}");
        let cut = d.cut_off.expect("cut off");
        assert!(cut.degenerate() && cut.period == Some(1) && cut.last == id("."), "{cut:?}");
    }
    // One that ends isn't.
    assert_eq!(decode(&mut model(), &tokens, &[], 4, None).unwrap().cut_off, None);
}

#[test]
fn a_loop_is_a_short_period_over_the_last_tokens() {
    let (a, b, c) = (id("\u{2581}hello"), id("\u{2581}world"), id("."));
    let looped: Vec<u32> = [a, b, c].iter().copied().cycle().take(MAX_NEW).collect();
    assert_eq!(CutOff::of(&looped).period, Some(3));
    // Varied text cut off at the limit isn't a loop.
    let varied: Vec<u32> = (0..MAX_NEW as u32).map(|i| 7 + (i * i) % 11).collect();
    assert!(!CutOff::of(&varied).degenerate());
}

/// "Claude", then "hello" or the end; after "hello", the end, or
/// (unlikely) "Claude" again: biased as 0.1.28 was, "Claude hello Claude
/// hello …" to the limit, a special word and an ordinary one taking turns.
fn turns() -> Bigram {
    Bigram {
        table: vec![
            (id("<|en|>"), vec![(id("\u{2581}Cl"), 1.0)]),
            (id("\u{2581}Cl"), vec![(id("aude"), 0.95), (id("<|endoftext|>"), 0.05)]),
            (id("aude"), vec![(id("\u{2581}hello"), 0.6), (id("<|endoftext|>"), 0.4)]),
            (id("\u{2581}hello"), vec![(id("<|endoftext|>"), 0.95), (id("\u{2581}Cl"), 0.05)]),
        ],
    }
}

#[test]
fn a_special_word_taking_turns_with_an_ordinary_one_is_said_once() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    let trie = Trie::new(&[vec![id("\u{2581}Cl"), id("aude")]], |_| 8.0);
    let d = decode(&mut turns(), &tokens, &[], 1, Some(&trie)).unwrap();
    assert_eq!((v.text(&d.tokens).as_str(), d.cut_off), ("Claude hello", None));
    // The beam, scoring per token, ends sooner, but no more Claudes.
    let d = decode(&mut turns(), &tokens, &[], 4, Some(&trie)).unwrap();
    assert_eq!((v.text(&d.tokens).matches("Claude").count(), d.cut_off), (1, None), "{:?}", v.text(&d.tokens));
}

#[test]
fn a_special_word_in_the_prefix_earns_nothing_after_it() {
    let v = vocab();
    let tokens = Tokens::new(&v).unwrap();
    let trie = Trie::new(&[vec![id("\u{2581}Cl"), id("aude")]], |_| 8.0);
    // The stream so far holds "Claude hello": the decode after it isn't
    // pushed to say it again.
    let prefix = [id("\u{2581}Cl"), id("aude"), id("\u{2581}hello")];
    for beam in [1, 4] {
        let d = decode(&mut turns(), &tokens, &prefix, beam, Some(&trie)).unwrap();
        assert_eq!((d.tokens.as_slice(), d.cut_off), (&prefix[..], None), "beam {beam}");
    }
}
