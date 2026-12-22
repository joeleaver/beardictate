//! The mark a piece ends with, when a closing quotation mark comes after it
//! (“the end.”), and what a mark said next does to it: it takes that one's
//! place, as it does without the quotation mark.

use bd_cleanup::{comma_goes_inside, ends_in_abbreviation};
use bd_core::PunctuationPlacement;

/// The marks a spoken punctuation command makes, or the recognizer puts
/// at a word's end.
pub(crate) const MARKS: &[char] = &[',', '.', ';', ':', '!', '?', '\u{2026}'];

/// Closing quotation marks, straight ones too: right after a word or a mark
/// they can't be opening.
const CLOSING: &[char] = &['\u{201D}', '\u{2019}', '\u{00BB}', '"', '\''];

/// `text` up to the comma or period inside the quotation it ends with, and
/// the closing marks after it: `“the end`, `”`. An abbreviation keeps its
/// period: `“the U.S.`, `”`. `None` when it doesn't end so, or the period is
/// an ellipsis's ("...").
pub(crate) fn split_closed(text: &str) -> Option<(&str, &str)> {
    let quoted = text.trim_end_matches(CLOSING);
    let closing = &text[quoted.len()..];
    if closing.is_empty() {
        return None;
    }
    if ends_in_abbreviation(quoted) {
        return Some((quoted, closing));
    }
    let words = quoted.strip_suffix([',', '.'])?;
    let ends_in_words = words.ends_with(|c: char| c.is_alphanumeric() || ")%\u{201D}\u{2019}\u{00BB}'".contains(c)) || ends_in_abbreviation(words);
    ends_in_words.then_some((words, closing))
}

/// `text` without the marks it ends in, which `mark` takes the place of. An
/// abbreviation's period stays, unless `mark` is a period (or an ellipsis)
/// itself.
pub(crate) fn before_mark<'a>(text: &'a str, mark: &str) -> &'a str {
    let bare = text.trim_end_matches(MARKS);
    let run = &text[bare.len()..];
    let kept = &text[..bare.len() + usize::from(run.starts_with('.'))];
    if !run.starts_with("..") && !mark.starts_with('.') && ends_in_abbreviation(kept) { kept } else { bare }
}

/// Whether `text` ends in a quotation, whatever mark is around its close.
pub(crate) fn ends_quoted(text: &str) -> bool {
    text.trim_end_matches(' ').trim_end_matches(MARKS).ends_with(CLOSING)
}

/// A mark said after a quotation that ends in a comma or period.
pub(crate) struct Replacing {
    /// Characters of the text before to take back: the old mark, the
    /// closing marks and the spaces after them.
    pub take_back: usize,
    /// What starts the segment instead of its first `said` bytes: the new
    /// mark and the closing marks.
    pub lead: String,
    pub said: usize,
}

/// How `segment` goes on after `before`, when it starts with a mark and
/// `before` ends in a quotation with one inside. A comma or period goes
/// where the old one was, which is where the setting put it; any other mark
/// goes after the quotation (“the end”?), as it may not be part of it.
///
/// An abbreviation's period isn't replaced: a comma goes where `placement`
/// has it, and a period adds nothing. Nor does a `?` or `!` the quotation
/// already ends with.
pub(crate) fn replacing(before: &str, segment: &str, placement: PunctuationPlacement) -> Option<Replacing> {
    let rest = segment.trim_start_matches(MARKS);
    let said = segment.len() - rest.len();
    if said == 0 || rest.starts_with(char::is_alphanumeric) {
        return None;
    }
    let mark = &segment[..said];
    let ending = before.trim_end_matches(' ');
    let quoted = ending.trim_end_matches(CLOSING);
    let (words, closing) = if matches!(mark, "?" | "!") && quoted.len() < ending.len() && quoted.ends_with(mark) {
        (quoted, &ending[quoted.len()..])
    } else {
        split_closed(ending)?
    };
    let lead = match mark {
        "?" | "!" if words.ends_with(mark) => closing.to_string(),
        "." if words.ends_with('.') => closing.to_string(),
        "," if words == quoted && !comma_goes_inside(words, closing, rest, placement) => format!("{closing}{mark}"),
        "," | "." => format!("{mark}{closing}"),
        _ => format!("{closing}{mark}"),
    };
    Some(Replacing { take_back: before[words.len()..].chars().count(), lead, said })
}

/// The closing marks among the last `take_back` characters of `before`,
/// which then start the piece that took them back.
pub(crate) fn closing_taken(before: &str, take_back: usize) -> String {
    let taken: Vec<char> = before.chars().rev().take(take_back).filter(|c| CLOSING.contains(c)).collect();
    taken.into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quotation_is_split_before_its_last_mark() {
        assert_eq!(split_closed("called it “the end.”"), Some(("called it “the end", "”")));
        assert_eq!(split_closed("“he said ‘go,’”"), Some(("“he said ‘go", "’”")));
        assert_eq!(split_closed("called it \"version 2.5.\""), Some(("called it \"version 2.5", "\"")));
        // An abbreviation's period isn't the sentence's.
        assert_eq!(split_closed("at “5 a.m.”"), Some(("at “5 a.m.", "”")));
        assert_eq!(split_closed("“the ‘U.S.,’”"), Some(("“the ‘U.S.", "’”")));
        for whole in ["", "the end.", "“the end”", "“the end”.", "“Who?”", "“I thought...”", "the “.”", "”"] {
            assert_eq!(split_closed(whole), None, "{whole}");
        }
    }

    #[test]
    fn a_mark_takes_the_place_of_the_sentences_only() {
        for (text, before) in [("So.", "So"), ("So", "So"), ("the U.S.", "the U.S."), ("the U.S.,", "the U.S."), ("etc.", "etc."), ("etc...", "etc")] {
            assert_eq!(before_mark(text, "?"), before, "{text}");
        }
        assert_eq!(before_mark("the U.S.", "."), "the U.S");
    }

    #[test]
    fn closing_marks_taken_back() {
        assert_eq!(closing_taken("“he said ‘go.’” ", 4), "’”");
        assert_eq!(closing_taken("“Go” he said. ", 2), "");
    }
}
