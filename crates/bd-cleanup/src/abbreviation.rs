//! Whether a period belongs to the word before it ("Inc.", "U.S.") rather
//! than to the sentence. The one definition of it: for placing commas and
//! periods at a closing quotation mark (`placement`), and for the pipeline,
//! where a mark said after a quotation takes the place of the one inside it.
//! Without a quotation the pipeline doesn't ask: the period always goes.
//!
//! A period that could be either's is the sentence's: "no." and "sat." are
//! words, and a lone letter is an initial only after a name or another
//! initial (Harry S., J. K., but plan B.).

/// Abbreviations, beside those with a period inside, whichever case.
const ABBREVIATIONS: &[&str] = &["jr", "sr", "inc", "ltd", "co", "corp", "vs", "etc", "esq", "ave", "blvd", "dept", "approx"];

/// Titles, only with their capital: "gen", "rev" and "ms" are words too.
const TITLES: &[&str] = &["Mr", "Mrs", "Ms", "Dr", "St", "Prof", "Gen", "Capt", "Sgt", "Lt", "Col", "Rev"];

/// Whether `text` ends in an abbreviation's own period, whatever opening
/// marks are attached to the word ("“U.S.", "(‘Inc.").
pub fn ends_in_abbreviation(text: &str) -> bool {
    let Some(body) = text.strip_suffix('.') else { return false };
    let letters = |part: &str| part.chars().all(char::is_alphabetic);
    let word = &body[body.trim_end_matches(|c: char| c.is_alphanumeric() || c == '.').len()..];
    if word.contains('.') {
        return word.split('.').all(|part| (1..=2).contains(&part.chars().count()) && letters(part));
    }
    let before = &body[..body.len() - word.len()];
    // The end of a longer word: that's, next-gen, Q&A.
    let mut attached = before.chars().rev();
    if attached.next().is_some_and(|c| "'\u{2019}-&/@_".contains(c)) && attached.next().is_some_and(char::is_alphanumeric) {
        return false;
    }
    ABBREVIATIONS.contains(&word.to_lowercase().as_str())
        || TITLES.iter().any(|t| *t == word || (word.len() > 1 && t.to_uppercase() == word))
        || (is_initial(word) && !matches!(word, "I" | "A") && follows_a_name(before))
}

fn is_initial(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(char::is_uppercase) && chars.next().is_none()
}

/// Whether the word before is a name (Harry) or an initial (J.).
fn follows_a_name(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or(before);
    if !line.ends_with(' ') {
        return false;
    }
    let word = line.split_whitespace().next_back().unwrap_or("").trim_start_matches(|c: char| !c.is_alphanumeric());
    let possessive = word.ends_with("'s") || word.ends_with("\u{2019}s");
    match word.strip_suffix('.') {
        Some(initials) => initials.split('.').all(is_initial),
        None => !possessive && bd_vocab::is_name(word),
    }
}

#[cfg(test)]
mod tests {
    use super::ends_in_abbreviation;

    #[test]
    fn abbreviations_own_their_period() {
        for text in ["the U.S.", "at 5 a.m.", "a Ph.D.", "Acme Inc.", "and so on, etc.", "ask the Dr.", "DR.", "Harry S.", "J. K.", "J.K. R."] {
            assert!(ends_in_abbreviation(text), "{text}");
            let (rest, word) = text.rsplit_once(' ').unwrap_or(("", text));
            for open in ["“", "‘", "\"", "'", "“‘", "\"'", "(", "(“", "[", "—"] {
                assert!(ends_in_abbreviation(&format!("{open}{text}")), "{open}{text}");
                if !["S.", "K.", "R."].contains(&word) {
                    assert!(ends_in_abbreviation(&format!("{rest} {open}{word}")), "{rest} {open}{word}");
                }
            }
        }
    }

    #[test]
    fn a_sentences_period_is_its_own() {
        let ends = [
            "", ".", "“.", "the end.", "He said no.", "“No.", "It was I.", "“I.", "an A.", "plan B.", "“Plan B.", "vitamin C.", "Mark's B.", "Q&A.",
            "That's.", "the next gen.", "the next-gen.", "200 ms.", "version 2.5.", "I thought...", "etc...", "U.S", "the U.S.,", "Harry\nB.",
        ];
        for text in ends {
            assert!(!ends_in_abbreviation(text), "{text}");
        }
    }
}
