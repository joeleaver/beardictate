//! How much a decode's words go round: what tells a loop the special words
//! made from words said.
//!
//! The special words' bonus is bounded (each word earns once per decode,
//! [`super::bias`]), but a decode the bonus once pushed off course can go
//! round on the model's own likelihood ("Gud morning Gud morning …", a
//! made-up word over "Good") and end before the length limit, so it's
//! typed. [`super::NanoAsr`] checks a decode with special words: when a
//! short unit of its new words goes round [`ROUNDS`] times or more over at
//! least half of them, it decodes the same audio again without them, and
//! keeps that if it goes round fewer times. A speaker who did say "no no no"
//! gets the same from both, and keeps the special words.

/// The most words in a unit that goes round.
const UNIT: usize = 8;

/// A decode whose words go round this many times or more, over at least
/// half of them, is checked against one without the special words.
pub(crate) const ROUNDS: usize = 3;

/// The longest stretch of a text's words that repeats one unit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Repeat {
    /// Words in the unit.
    pub unit: usize,
    /// Times round it goes, the last one perhaps in part: "a b a b a" is
    /// two and a half, counted as 2.
    pub rounds: usize,
    /// Words in the stretch.
    pub covered: usize,
    /// Words in the text.
    pub words: usize,
}

impl Repeat {
    /// `text`'s repeating stretch that covers the most words (its rounds
    /// are counted on that one, not on the one that repeats most often),
    /// by its words: lower case, marks
    /// dropped, so "Gud morning, Gud morning. Gud" is one unit going round.
    pub(crate) fn of(text: &str) -> Self {
        let words: Vec<String> = text
            .split_whitespace()
            .map(|w| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>())
            .filter(|w| !w.is_empty())
            .collect();
        let mut best = Self { unit: 0, rounds: usize::from(!words.is_empty()), covered: words.len().min(1), words: words.len() };
        for unit in 1..=UNIT.min(words.len() / 2) {
            // The longest run of words each equal to the one `unit` back.
            let mut run = 0;
            for i in unit..words.len() {
                run = if words[i] == words[i - unit] { run + 1 } else { 0 };
                let covered = run + unit;
                if run > 0 && covered / unit >= 2 && covered > best.covered {
                    best = Self { unit, rounds: covered / unit, covered, words: words.len() };
                }
            }
        }
        best
    }

    /// Whether it looks like a loop: [`ROUNDS`] or more over at least half
    /// the words.
    pub(crate) fn looks_looped(&self) -> bool {
        self.rounds >= ROUNDS && 2 * self.covered >= self.words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_going_round_is_found_through_its_marks() {
        let r = Repeat::of("Gud morning, Gud morning. Gud morning Gud morning Gud.");
        assert_eq!((r.unit, r.rounds, r.covered, r.words), (2, 4, 9, 9));
        assert!(r.looks_looped());
        // One word over and over.
        let r = Repeat::of("no, no, no, no");
        assert_eq!((r.unit, r.rounds), (1, 4));
        assert!(r.looks_looped());
    }

    #[test]
    fn what_was_said_twice_isnt_a_loop() {
        let r = Repeat::of("Good morning, good morning.");
        assert_eq!((r.unit, r.rounds), (2, 2));
        assert!(!r.looks_looped());
        // Nothing repeats.
        let r = Repeat::of("Ysolde handed the wyrmstone to Captain Thrane.");
        assert_eq!(r.rounds, 1);
        assert!(!r.looks_looped());
        assert_eq!(Repeat::of(""), Repeat::default());
    }

    #[test]
    fn a_loop_must_be_most_of_the_text() {
        // Three rounds at the end of a long sentence: a speaker's.
        let r = Repeat::of("We walked for hours up the hill and across the moor until at last we said go go go");
        assert_eq!((r.unit, r.rounds), (1, 3));
        assert!(!r.looks_looped());
        // A long unit, going round: "Gud morning to you" four times.
        let r = Repeat::of(&"Gud morning to you. ".repeat(4));
        assert_eq!((r.unit, r.rounds), (4, 4));
        assert!(r.looks_looped());
    }
}
