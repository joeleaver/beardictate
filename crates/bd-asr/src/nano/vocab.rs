//! Nano's SentencePiece vocabulary (`vocab.txt`: an id and a piece per
//! line): token ids to text, and special words to token ids.
//!
//! Nano's tokenizer is a SentencePiece BPE model with byte fallback, behind
//! NFKC and a "▁" for each space and before the text. Encoding a word merges
//! its pieces pairwise, always the adjacent pair whose joined piece has the
//! lowest id (SentencePiece numbers its pieces in merge order), the leftmost
//! of equals. On 20,021 words (a dictionary's sample, accented names,
//! emoji, "C++", "x86_64") that gave exactly the ids Hugging Face
//! `tokenizers` gives with the model's own `tokenizer.json`, which this
//! saves a dependency on (2026-12-11).

use std::collections::HashMap;
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use crate::AsrError;

/// SentencePiece's space, which starts each word's first piece.
const SPACE: char = '\u{2581}';

/// Nano's pieces, by id.
pub(crate) struct Vocab {
    pieces: Vec<String>,
    ids: HashMap<String, u32>,
}

impl Vocab {
    /// Reads `vocab.txt`: line `i` is `i<TAB>piece`.
    pub(crate) fn load(path: &Path) -> Result<Self, AsrError> {
        let text = std::fs::read_to_string(path)
            .map_err(|source| AsrError::Io { context: format!("reading {}", path.display()), source })?;
        Self::parse(&text).map_err(|why| AsrError::InvalidConfig(format!("{}: {why}", path.display())))
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut pieces = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let (id, piece) = line.split_once('\t').ok_or_else(|| format!("line {}: no tab", i + 1))?;
            if id.parse::<usize>().ok() != Some(i) {
                return Err(format!("line {}: id {id:?} out of order", i + 1));
            }
            pieces.push(piece.to_string());
        }
        let ids = pieces.iter().enumerate().map(|(i, p)| (p.clone(), i as u32)).collect();
        Ok(Self { pieces, ids })
    }

    pub(crate) fn len(&self) -> usize {
        self.pieces.len()
    }

    /// The id of a piece the decoder needs (`<|endoftext|>`, `.`), or why
    /// the vocabulary isn't Nano's.
    pub(crate) fn id(&self, piece: &str) -> Result<u32, AsrError> {
        self.ids.get(piece).copied().ok_or_else(|| AsrError::InvalidConfig(format!("Nano's vocabulary has no {piece:?}")))
    }

    /// Control tokens (`<|en|>`, `<pad>`), which are never text.
    fn is_control(&self, t: u32) -> bool {
        let p = &self.pieces[t as usize];
        (p.starts_with("<|") && p.ends_with("|>")) || p == "<unk>" || p == "<pad>"
    }

    /// Whether token `t` joins on to the word before it, with no space or
    /// mark between: a piece that doesn't start a word and starts with a
    /// letter or digit ("iroth", "aude"); not "▁is", ",", "'s", a byte piece
    /// or a control token.
    pub(crate) fn joins_on(&self, t: u32) -> bool {
        self.pieces.get(t as usize).is_some_and(|p| {
            !self.is_control(t) && byte_piece(p).is_none() && p.chars().next().is_some_and(char::is_alphanumeric)
        })
    }

    /// Whether every word of `text` (its marks at either end aside) is one
    /// token of Nano's own, as written or in another case: a word it
    /// writes unaided when it's said, such as "can", "OK", "America", or
    /// "Mid" (a made-up special word: "▁mid" is a token, though "▁Mid"
    /// isn't, and the vocabulary puts the case right after). "Ysolde" and
    /// "Port Varrow" aren't.
    pub(crate) fn has_whole(&self, text: &str) -> bool {
        text.split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .all(|w| cases(w).iter().any(|c| self.encode(c).len() == 1))
    }

    /// The text of `tokens`: pieces joined, "▁" as spaces, byte pieces
    /// (`<0xE2>`) put back together as UTF-8, trimmed.
    pub(crate) fn text(&self, tokens: &[u32]) -> String {
        let mut bytes = Vec::new();
        for &t in tokens {
            if t as usize >= self.pieces.len() || self.is_control(t) {
                continue;
            }
            let p = &self.pieces[t as usize];
            match byte_piece(p) {
                Some(b) => bytes.push(b),
                None => bytes.extend_from_slice(p.replace(SPACE, " ").as_bytes()),
            }
        }
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    /// The token ids of `text` as Nano's tokenizer gives them, with no
    /// control tokens.
    pub(crate) fn encode(&self, text: &str) -> Vec<u32> {
        let normal: String = std::iter::once(SPACE).chain(text.nfkc().map(|c| if c == ' ' { SPACE } else { c })).collect();
        let mut symbols: Vec<String> = Vec::new();
        for c in normal.chars() {
            let s = c.to_string();
            if self.ids.contains_key(&s) {
                symbols.push(s);
            } else {
                let mut buf = [0; 4];
                symbols.extend(c.encode_utf8(&mut buf).bytes().map(|b| format!("<0x{b:02X}>")));
            }
        }
        loop {
            let best = symbols
                .windows(2)
                .enumerate()
                .filter_map(|(i, pair)| self.ids.get(&format!("{}{}", pair[0], pair[1])).map(|&id| (id, i)))
                .min();
            let Some((_, i)) = best else { break };
            let joined = format!("{}{}", symbols[i], symbols[i + 1]);
            symbols.splice(i..i + 2, [joined]);
        }
        symbols.iter().map(|s| self.ids.get(s).copied().unwrap_or(0)).collect()
    }
}

/// The spelling of a special word to bias Nano towards: as listed, but
/// with each word written in capitals ("FENN", made up; "LEFT OFF" as
/// "Left Off") capitalized instead. Biased in capitals, such a word pushed
/// the decoder into writing capitals, and it went on in them, misspelling
/// every word after it: "He parked PARRO HALDER MAVIN THE OLD FENN MORNA."
/// for "He parked the car behind the old barn." at boost 3, with 20 made-up
/// names in capitals (2026-12-16; a tester's clip and list did the same).
/// The vocabulary's own replacement matches the special word in any case,
/// so the listed capitals are still what's typed. A single capital ("A",
/// "I") and a word with any small letter ("iPhone") are kept as written.
pub(crate) fn biased_form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let letters = word.chars().filter(|c| c.is_alphabetic()).count();
        if letters > 1 && !word.chars().any(char::is_lowercase) {
            // Up to and with the first letter as written, the rest in small
            // letters as one string, as the vocabulary lowercases it (a
            // Greek final sigma comes out as "ς").
            let first = word.char_indices().find(|(_, c)| c.is_alphabetic()).map_or(0, |(i, c)| i + c.len_utf8());
            out.push_str(&word[..first]);
            out.push_str(&word[first..].to_lowercase());
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `word` as written, in lower case, capitalized and in capitals.
fn cases(word: &str) -> [String; 4] {
    let lower = word.to_lowercase();
    let mut chars = lower.chars();
    let capital = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    [word.to_string(), lower, capital, word.to_uppercase()]
}

/// The byte a fallback piece (`<0xE2>`) stands for.
fn byte_piece(p: &str) -> Option<u8> {
    let hex = p.strip_prefix("<0x")?.strip_suffix('>')?;
    (hex.len() == 2).then(|| u8::from_str_radix(hex, 16).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vocabulary in SentencePiece's order: controls, bytes, merged
    /// pieces by merge order, then the single characters.
    fn vocab() -> Vocab {
        let mut pieces: Vec<String> = ["<unk>", "<|endoftext|>", "<pad>"].map(String::from).to_vec();
        pieces.extend((0..=255u8).map(|b| format!("<0x{b:02X}>")));
        pieces.extend(["▁t", "he", "▁the", "▁c", "▁ca", "▁cat", "at", "é"].map(String::from));
        pieces.extend(["▁", "t", "h", "e", "c", "a", "s", "f"].map(String::from));
        let text: String = pieces.iter().enumerate().map(|(i, p)| format!("{i}\t{p}\n")).collect();
        Vocab::parse(&text).unwrap()
    }

    fn pieces(v: &Vocab, ids: &[u32]) -> Vec<String> {
        ids.iter().map(|&i| v.pieces[i as usize].clone()).collect()
    }

    #[test]
    fn merges_the_lowest_id_pair_first() {
        let v = vocab();
        assert_eq!(pieces(&v, &v.encode("the")), ["▁the"]);
        // "▁c"+"a" (▁ca) comes before "a"+"t" (at): ▁ca, t, then ▁cat.
        assert_eq!(pieces(&v, &v.encode("cat")), ["▁cat"]);
        assert_eq!(pieces(&v, &v.encode("the cats")), ["▁the", "▁cat", "s"]);
        assert_eq!(pieces(&v, &v.encode("hat")), ["▁", "h", "at"]);
    }

    #[test]
    fn falls_back_to_bytes_and_normalizes() {
        let v = vocab();
        // "ñ" isn't a piece: its two UTF-8 bytes are.
        assert_eq!(pieces(&v, &v.encode("ñ")), ["▁", "<0xC3>", "<0xB1>"]);
        // NFKC joins "e" and a combining acute into "é", which is a piece.
        assert_eq!(pieces(&v, &v.encode("cafe\u{301}")), ["▁ca", "f", "é"]);
        // A ligature comes apart: "ﬁ" is "f" "i", and "i" falls back to a byte.
        assert_eq!(pieces(&v, &v.encode("ﬁ")), ["▁", "f", "<0x69>"]);
    }

    #[test]
    fn text_skips_controls_and_joins_bytes() {
        let v = vocab();
        let mut ids = vec![v.id("<|endoftext|>").unwrap()];
        ids.extend(v.encode("the cat ñ"));
        assert_eq!(v.text(&ids), "the cat ñ");
    }

    #[test]
    fn a_piece_joins_on_only_if_it_goes_on_with_letters() {
        let v = vocab();
        assert!(v.joins_on(v.id("he").unwrap()) && v.joins_on(v.id("at").unwrap()));
        assert!(!v.joins_on(v.id("▁the").unwrap()) && !v.joins_on(v.id("▁").unwrap()));
        assert!(!v.joins_on(v.id("<0xC3>").unwrap()) && !v.joins_on(v.id("<|endoftext|>").unwrap()));
    }

    #[test]
    fn whole_words_are_one_token_each() {
        let v = vocab();
        assert!(v.has_whole("the"));
        assert!(v.has_whole("the cat"));
        // Marks at a word's ends aside.
        assert!(v.has_whole("(the) cat!"));
        // "hat" is three tokens: "▁", "h", "at".
        assert!(!v.has_whole("hat"));
        assert!(!v.has_whole("the hat"));
        // In any case: Nano writes "the" for a "The" or "THE" it hears, and
        // "cat" for a "CAt" listed.
        assert!(v.has_whole("The") && v.has_whole("THE") && v.has_whole("CAt"));
        assert!(!v.has_whole("Hat"));
    }

    #[test]
    fn words_in_capitals_are_biased_capitalized() {
        assert_eq!(biased_form("FENN"), "Fenn");
        assert_eq!(biased_form("LEFT OFF HERE"), "Left Off Here");
        assert_eq!(biased_form("--KEPT"), "--Kept");
        assert_eq!(biased_form("R2D2"), "R2d2");
        // Kept as written: one capital, a word with a small letter, no letters.
        assert_eq!(biased_form("A"), "A");
        assert_eq!(biased_form("Plan B"), "Plan B");
        assert_eq!(biased_form("iPhone"), "iPhone");
        assert_eq!(biased_form("Ysolde"), "Ysolde");
        assert_eq!(biased_form("====="), "=====");
        assert_eq!(biased_form("ÉCOLE"), "École");
        assert_eq!(biased_form("ΟΔΟΣ"), "Οδος");
    }

    #[test]
    fn rejects_a_vocabulary_out_of_order() {
        assert!(Vocab::parse("0\t<unk>\n2\ta\n").is_err());
        assert!(Vocab::parse("0 <unk>\n").is_err());
        assert!(vocab().id("<|en|>").is_err());
    }
}
