//! Telling a quoted fragment (she called it “the end”) from dialog. Only
//! the words right before it count as a sign; without one it's dialog.

use super::marks::{Glyph, Role, ends_in_abbreviation};

/// A fragment is short.
const MAX_WORDS: usize = 8;

/// Right before a quotation, these make it part of the sentence.
const LEAD_INS: &[&str] = &[
    "the", "a", "an", "these", "those", "his", "my", "your", "our", "their", "its", "of", "as", "word", "phrase", "term", "so-called", "name",
    "title", "nickname", "expression",
];

/// So do these, which name something.
const NAMING: &[&str] = &[
    "named", "titled", "entitled", "labelled", "labeled", "termed", "dubbed", "nicknamed", "christened", "mean", "means", "meant", "spelled",
    "spelt",
];

/// These only with what's named in between ("called it"), or in the passive:
/// "he called “come back”" is speech.
const CALLING: &[&str] = &["call", "calls", "called", "calling"];
const PASSIVE: &[&str] = &["is", "are", "was", "were", "be", "been", "being", "so"];

/// What's named, between the verb and the quotation. Only these: any other
/// word there may be a verb of speech or say how something was called out.
const NAMED: &[&str] = &[
    "it", "him", "her", "me", "us", "them", "you", "this", "that", "himself", "herself", "itself", "themselves", "myself", "yourself",
];

/// A comma before these is the sentence's own. Before anything else a dialog
/// tag may follow (“sir,” he noted), whatever its verb.
const GOES_ON: &[&str] = &[
    "and", "but", "or", "nor", "yet", "not", "which", "who", "whose", "when", "while", "where", "because", "though", "although", "until", "before",
    "after", "if", "to",
];

/// Whether the quotation opened at `open`, whose last comma or period is at
/// `stop`, is plainly a fragment that mark doesn't belong to.
pub(super) fn is_fragment(glyphs: &[Glyph], open: usize, stop: usize) -> bool {
    let content = &glyphs[open + 1..stop];
    let Some(last) = content.last() else { return false };
    let abbreviation = |end: usize| ends_in_abbreviation(&glyphs[..end]);
    // The period is the abbreviation's: “at 5 a.m.”
    if glyphs[stop].c == '.' && abbreviation(stop + 1) {
        return false;
    }
    let ends_in_word = last.c.is_alphanumeric()
        || last.is_close()
        || matches!(last.c, ')' | '\'' | '\u{2019}' | '%')
        || (last.c == '.' && glyphs[stop].c == ',' && abbreviation(stop));
    let sentences = content.windows(2).any(|w| ".?!\u{2026};:\n".contains(w[0].c) && !w[0].own && !w[1].c.is_alphanumeric());
    let count = words(content).len();
    if !ends_in_word || sentences || count == 0 || count > MAX_WORDS {
        return false;
    }
    if glyphs[stop].c == ',' && !goes_on(&glyphs[stop + 2..]) {
        return false;
    }
    led_into(&glyphs[..open])
}

/// Whether the sentence plainly goes on after a quotation's comma.
fn goes_on(after: &[Glyph]) -> bool {
    let end = after.iter().position(ends_clause).unwrap_or(after.len());
    words(&after[..end]).first().is_some_and(|w| GOES_ON.contains(&w.as_str()))
}

/// Whether the clause before a quotation makes it part of the sentence.
fn led_into(before: &[Glyph]) -> bool {
    if !before.last().is_some_and(|g| g.c == ' ') {
        return false;
    }
    let from = before.iter().rposition(ends_clause).map_or(0, |p| p + 1);
    let lead = words(&before[from..]);
    let is = |back: usize, list: &[&str]| lead.len().checked_sub(back).is_some_and(|at| list.contains(&lead[at].as_str()));
    is(1, LEAD_INS)
        || is(1, NAMING)
        || (is(1, CALLING) && is(2, PASSIVE))
        || (is(1, NAMED) && (is(2, NAMING) || is(2, CALLING)))
}

fn ends_clause(g: &Glyph) -> bool {
    g.role != Role::Plain || (!g.own && ",.;:?!\u{2026}\u{2014}\u{2013}()\n".contains(g.c))
}

/// The words in `glyphs`, in lower case, without the marks around them.
fn words(glyphs: &[Glyph]) -> Vec<String> {
    let text: String = glyphs.iter().map(|g| g.c).collect();
    text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect()
}
