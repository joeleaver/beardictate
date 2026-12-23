//! List mode ("bear, start a list" … "bear, end the list"): items for the
//! editor's bullets. The first word of a line has no capital unless it's a
//! name, the period the recognizer ends an utterance with is left off, and
//! nothing is tidied (the model would put both back). A mark said out loud
//! stays, and so do the capitals and marks of the sentences inside an item.
//!
//! It never starts a line itself (a tester, 2026-12: "No new lines of any
//! kind in list mode"): the speaker does, saying "new line" or by hand.

use bd_commands::{Action, ActionKind};

use super::Finisher;
use crate::Event;

/// The marks an item ends without, unless they were said.
pub(super) const MARKS_OFF: &[char] = &['.', '!', '?', '\u{2026}', ',', ';', ':'];

impl Finisher {
    /// List mode on or off, by voice ("bear, start a list").
    pub(super) fn set_list(&mut self, on: bool) {
        if self.switch_list(on) {
            tracing::info!(on, "list mode");
            self.emit(Event::ListMode(on));
        }
    }

    /// List mode on or off, for the utterances begun from here on. Says
    /// whether it changed.
    pub(super) fn switch_list(&mut self, on: bool) -> bool {
        let changed = self.list_mode != on;
        if changed {
            self.list_mode = on;
            self.list_starts = on;
        }
        changed
    }

    /// The utterance `id` was scratched: if it was the first thing said in
    /// the list, the next is, also one begun before the list was ended.
    pub(super) fn item_dropped(&mut self, id: u64) {
        if self.first_item == Some(id) {
            self.first_item = None;
            self.list_starts = true;
        }
    }

    /// A case mode, by voice ("bear, all caps") or reconfigured.
    pub(super) fn set_case(&mut self, mode: crate::CaseMode) {
        if self.case_mode != mode {
            tracing::info!(?mode, "case mode");
            self.case_mode = mode;
            self.emit(Event::CaseMode(mode));
        }
    }

    /// One segment's commanded text in the case mode.
    pub(super) fn in_case(&self, text: &str, mode: crate::CaseMode, actions: &[Action]) -> String {
        let said_last = said_last_mark(text, actions);
        crate::case::apply(text, mode, &self.vocabulary.spellings(), said_last)
    }
}

/// Whether the speaker said the mark at the end ("…, question mark").
fn said_last_mark(text: &str, actions: &[Action]) -> bool {
    said_mark_at(text.trim_end_matches([' ', '\t']).len(), actions)
}

/// Whether the speaker said the mark that ends at byte `end`.
fn said_mark_at(end: usize, actions: &[Action]) -> bool {
    actions.iter().any(|a| matches!(&a.kind, ActionKind::Punctuation(mark) if a.offset < end && a.offset + mark.len() >= end))
}

/// `text`, one utterance's commanded text, as items: each line without the
/// recognizer's mark at its end, and, but for the first, whose place on the
/// page isn't known here ([`super::placing`]), its first word in lower case
/// ([`crate::sentence::lower_first_word`]; not when `cased`, which says how
/// words are written). With it, the mark left off the last line.
pub(super) fn item(text: &str, actions: &[Action], cased: bool, names: &[String]) -> (String, String) {
    let mut out = String::with_capacity(text.len());
    let mut off = String::new();
    let mut start = 0;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let body = line.trim_matches([' ', '\t']);
        let end = start + line.trim_end_matches([' ', '\t']).len();
        let kept = if said_mark_at(end, actions) || dotted(body) { body } else { body.trim_end_matches(MARKS_OFF) };
        // Only a mark, or nothing: not an item.
        let kept = if kept.is_empty() { body } else { kept };
        off = body[kept.len()..].to_string();
        let mut kept = kept.to_string();
        if n > 0 && !cased {
            crate::sentence::lower_first_word(&mut kept, names);
        }
        out.push_str(&kept);
        start += line.len() + 1;
    }
    (out, off)
}

/// Whether `text` ends in an abbreviation whose last period is its own
/// ("5 p.m.", "the U.S.").
fn dotted(text: &str) -> bool {
    let last = text.split_whitespace().next_back().unwrap_or("");
    let Some(word) = last.strip_suffix('.') else { return false };
    word.contains('.') && word.split('.').all(|part| part.chars().count() == 1 && part.chars().all(char::is_alphabetic))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(text: &str) -> (String, String) {
        item(text, &[], false, &["Ysolde".to_string()])
    }

    fn both(text: &str, off: &str) -> (String, String) {
        (text.to_string(), off.to_string())
    }

    #[test]
    fn an_item_ends_without_the_recognizers_mark() {
        assert_eq!(i("Eggs."), both("Eggs", "."));
        assert_eq!(i("Milk and bread"), both("Milk and bread", ""));
        assert_eq!(i("Eggs, "), both("Eggs", ","));
        assert_eq!(i("Call Bob. He knows."), both("Call Bob. He knows", "."));
        assert_eq!(i("Lunch at 1 p.m."), both("Lunch at 1 p.m.", ""));
        assert_eq!(i("Version 2.5."), both("Version 2.5", "."));
        assert_eq!(i("?"), both("?", ""));
    }

    #[test]
    fn a_line_said_out_loud_starts_an_item() {
        assert_eq!(i("\nOpen the door."), both("\nopen the door", "."));
        assert_eq!(i("Eggs.\nMilk.\nYsolde's book."), both("Eggs\nmilk\nYsolde's book", "."));
        assert_eq!(i("\nI need stamps."), both("\nI need stamps", "."));
        assert_eq!(i("\nNASA forms."), both("\nNASA forms", "."));
        assert_eq!(i("Eggs.\n"), both("Eggs\n", ""));
    }

    #[test]
    fn a_mark_said_out_loud_stays() {
        let actions = [Action { kind: ActionKind::Punctuation("?"), offset: 12 }];
        assert_eq!(item("Call the vet?", &actions, false, &[]), both("Call the vet?", ""));
        assert_eq!(item("Call the vet?\nEggs.", &actions, false, &[]), both("Call the vet?\neggs", "."));
    }
}
