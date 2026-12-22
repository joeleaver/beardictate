//! Telling a quoted fragment (she called it “the end”) from dialog. Only
//! the words that lead up to it count as a sign; without one it's dialog.

use super::marks::{Glyph, Role, ends_in_abbreviation};

/// A fragment is short.
const MAX_WORDS: usize = 8;

/// Right before a quotation, these make it part of the sentence.
const LEAD_INS: &[&str] = &[
    "the", "a", "an", "these", "those", "his", "my", "your", "our", "their", "its", "of", "as", "word", "phrase", "term", "so-called", "name",
    "title", "nickname", "expression",
];

/// Verbs that name something, up to [`REACH`] words before the quotation.
const NAMING: &[&str] = &[
    "named", "titled", "entitled", "labelled", "labeled", "termed", "dubbed", "nicknamed", "christened", "mean", "means", "meant", "spelled",
    "spelt",
];

/// These name something only with what's named in between ("called it"), or
/// in the passive: "he called “come back”" is speech.
const CALLING: &[&str] = &["call", "calls", "called", "calling"];
const PASSIVE: &[&str] = &["is", "are", "was", "were", "be", "been", "being", "so"];

const REACH: usize = 4;

/// Between the verb and the quotation, these make it another verb ("called
/// out") or start another clause.
const BREAKS_NAMING: &[&str] = &[
    "out", "to", "back", "over", "after", "from", "down", "up", "across", "at", "for", "and", "but", "or", "then", "that", "who", "when", "while",
];

const SPEECH: &[&str] = &[
    "say", "says", "said", "saying", "ask", "asks", "asked", "asking", "tell", "tells", "told", "telling", "reply", "replies", "replied", "answer",
    "answers", "answered", "whisper", "whispers", "whispered", "shout", "shouts", "shouted", "yell", "yells", "yelled", "cry", "cries", "cried",
    "mutter", "mutters", "muttered", "murmur", "murmurs", "murmured", "add", "adds", "added", "hissed", "growled", "snapped", "sighed", "screamed",
    "snarled", "laughed", "continued", "began", "repeated", "agreed", "explained", "demanded", "insisted", "announced", "begged", "breathed",
    "thought", "thinks", "wondered", "wrote", "writes", "called", "calls",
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
    if glyphs[stop].c == ',' && has_tag(&glyphs[stop + 2..]) {
        return false;
    }
    led_into(&glyphs[..open])
}

/// Whether a dialog tag follows: “…,” he said.
fn has_tag(after: &[Glyph]) -> bool {
    let end = after.iter().position(ends_clause).unwrap_or(after.len());
    words(&after[..end]).iter().take(4).any(|w| SPEECH.contains(&w.as_str()))
}

/// Whether the clause before a quotation makes it part of the sentence.
fn led_into(before: &[Glyph]) -> bool {
    if !before.last().is_some_and(|g| g.c == ' ') {
        return false;
    }
    let from = before.iter().rposition(ends_clause).map_or(0, |p| p + 1);
    let lead = words(&before[from..]);
    let Some(last) = lead.last() else { return false };
    if LEAD_INS.contains(&last.as_str()) {
        return true;
    }
    let Some(at) = lead.iter().rposition(|w| NAMING.contains(&w.as_str()) || CALLING.contains(&w.as_str())) else { return false };
    let between = &lead[at + 1..];
    if between.len() > REACH || between.iter().any(|w| BREAKS_NAMING.contains(&w.as_str()) || SPEECH.contains(&w.as_str())) {
        return false;
    }
    let passive = at > 0 && PASSIVE.contains(&lead[at - 1].as_str());
    NAMING.contains(&lead[at].as_str()) || !between.is_empty() || passive
}

fn ends_clause(g: &Glyph) -> bool {
    g.role != Role::Plain || (!g.own && ",.;:?!\u{2026}\u{2014}\u{2013}()\n".contains(g.c))
}

/// The words in `glyphs`, in lower case, without the marks around them.
fn words(glyphs: &[Glyph]) -> Vec<String> {
    let text: String = glyphs.iter().map(|g| g.c).collect();
    text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect()
}
