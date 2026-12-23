//! Where a piece goes on the page after what's been typed: the space before
//! it, the capital of its first word, and the mark a list item before it was
//! typed without.
//!
//! A list item is typed without the period the recognizer ends it with, and
//! without a space after it ([`super::list`]). Whether it needed either
//! shows only when more is said: a new line or a mark takes neither, and the
//! next sentence of the same item takes both ("call Bob", then "call Bob.
//! He knows"). Nothing typed is ever taken back for it.

use super::Finisher;
use super::list::MARKS_OFF;
use super::manner::Manner;
use crate::compose::{Held, join_bare, join_placed};
use crate::sentence::{lower_first_word, read_on};
use crate::{CaseMode, Event, Hands};

/// How an utterance's sentence was left when the recognizer reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    /// Finished on its own: a recognizer of whole segments, or a failure.
    Alone,
    /// The next utterance's words came into the same stream, so the
    /// recognizer punctuated it knowing what followed.
    WentOn,
    /// Nobody spoke again in time: the stream was finished and the sentence
    /// ended there, with a mark of the listener's where it had none.
    Closed,
}

/// Whether `text` goes on along the line: not a break, nor a mark said on
/// its own, which takes the place of the one left off.
pub(super) fn goes_on(text: &str) -> bool {
    let text = text.trim_start_matches([' ', '\t']);
    !text.is_empty() && !text.starts_with('\n') && !text.starts_with(MARKS_OFF)
}

/// Whether the list item before, which ended as `held` says, may be on
/// another line by now: there was time to press Enter, and no telling
/// whether they did.
fn maybe_on_another_line(held: &Held, hands: Hands) -> bool {
    held.closed && hands == Hands::Unknown
}

/// `text`, a list item's words ([`super::list::item`]), as it goes on after
/// `before`: its first word in lower case where it starts an item, and as
/// the sentence goes anywhere else, after the mark `held` back there.
pub(super) fn in_list(before: &str, held: Option<&Held>, text: &str, manner: Manner, names: &[String]) -> String {
    if !goes_on(text) {
        return text.to_string();
    }
    let line = before.trim_end_matches([' ', '\t']);
    let starts_item = manner.first || line.is_empty() || line.ends_with('\n') || held.is_some_and(|h| maybe_on_another_line(h, manner.hands));
    if starts_item {
        let mut text = text.to_string();
        if manner.case == CaseMode::Normal {
            lower_first_word(&mut text, names);
        }
        return text;
    }
    let marks = held.map_or("", |h| h.marks.as_str());
    let text = if manner.case == CaseMode::Normal { read_on(&format!("{line}{marks}"), text, names) } else { text.to_string() };
    if marks.is_empty() { text } else { format!("{marks} {}", text.trim_start_matches([' ', '\t'])) }
}

impl Finisher {
    /// `text` as it goes on after `before`, the list item there having ended
    /// as `held` says, with the special words' own spaces.
    pub(super) fn on_from(&self, before: &str, held: Option<&Held>, text: &str, manner: Manner) -> String {
        let names = self.vocabulary.spellings();
        let text = if manner.list {
            in_list(before, held, text, manner, &names)
        } else if manner.as_said() || held.is_some() {
            // After a list item, what isn't in the list is a new sentence.
            text.to_string()
        } else {
            read_on(before, text, &names)
        };
        self.vocabulary.space(&text)
    }

    /// What to type for `text` after `base`, the passage typed so far: how
    /// many characters to take back first, and the text.
    pub(super) fn place(&self, base: &str, text: &str, manner: Manner) -> (usize, String) {
        let text = self.on_from(base, self.composer.held(), text, manner);
        let join = if manner.bare() { join_bare } else { join_placed };
        let (take_back, mut text) = join(base, &text, self.style.punctuation);
        if base.is_empty() && self.composer.owes_space() && goes_on(&text) && !text.starts_with(' ') {
            text.insert(0, ' ');
        }
        (take_back, text)
    }

    /// Before typing `text`, which isn't in the list, after a list item on
    /// the same line: gives the item the mark it was typed without. It's
    /// part of the item from then on, so tidying `text` leaves it alone.
    pub(super) fn end_item(&mut self, id: u64, text: &str, manner: Manner) {
        if manner.list || !goes_on(text) {
            return;
        }
        let Some(held) = self.composer.held() else { return };
        if held.marks.is_empty() || maybe_on_another_line(held, manner.hands) {
            return;
        }
        let marks = held.marks.clone();
        self.composer.put(0, &marks);
        if let Some(item) = self.typed.last_mut() {
            item.text.push_str(&marks);
        }
        self.emit(Event::Text { id, take_back: 0, text: marks.clone(), commanded: marks, cleanup: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manner(hands: Hands) -> Manner {
        Manner { list: true, first: false, case: CaseMode::Normal, quote_open: false, hands }
    }

    fn after(before: &str, marks: &str, closed: bool, hands: Hands, text: &str) -> String {
        in_list(before, Some(&Held { marks: marks.into(), closed, lead: String::new() }), text, manner(hands), &["Ysolde".to_string()])
    }

    #[test]
    fn a_later_sentence_of_an_item_gets_its_capital_and_the_mark_before_it() {
        for closed in [false, true] {
            assert_eq!(after("call Bob", ".", closed, Hands::Still, "He knows"), ". He knows");
        }
        assert_eq!(after("is it done", "?", false, Hands::Still, "Call Bob"), "? Call Bob");
        assert_eq!(after("eggs", ".", true, Hands::Still, "\u{201C}Two\u{201D}"), ". \u{201C}Two\u{201D}");
    }

    #[test]
    fn the_rest_of_a_sentence_reads_on() {
        assert_eq!(after("a tin of", "", false, Hands::Still, "Red tomatoes"), "red tomatoes");
        assert_eq!(after("eggs", ",", false, Hands::Still, "Milk"), ", milk");
        assert_eq!(after("ask for", "", false, Hands::Still, "Ysolde"), "Ysolde");
    }

    #[test]
    fn a_line_starts_an_item() {
        assert_eq!(after("", "", true, Hands::Still, "Milk"), "milk");
        assert_eq!(after("eggs\n", "", true, Hands::Still, "Milk"), "milk");
        assert_eq!(after("eggs\n", "", true, Hands::Still, "Ysolde's book"), "Ysolde's book");
    }

    #[test]
    fn a_break_or_a_mark_takes_the_mark_left_offs_place() {
        assert_eq!(after("eggs", ".", true, Hands::Still, "\nmilk"), "\nmilk");
        assert_eq!(after("eggs", ".", true, Hands::Still, "?"), "?");
    }

    #[test]
    fn with_no_telling_what_the_hands_did_a_long_pause_starts_an_item() {
        assert_eq!(after("eggs", ".", true, Hands::Unknown, "Milk"), "milk");
        // Not a short one, over which nobody presses Enter.
        assert_eq!(after("call Bob", ".", false, Hands::Unknown, "He knows"), ". He knows");
    }
}
