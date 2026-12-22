//! Joining cleaned segments into one running text.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bd_core::PunctuationPlacement;

use crate::end_mark::{MARKS, before_mark, replacing};

/// Marks after which the next segment follows without a space. Not the
/// straight `"`, which opens and closes alike.
pub(crate) const OPENERS: &[char] = &['\u{201C}', '\u{2018}', '\u{00AB}', '(', '['];

/// Marks a segment can start with that attach to the text before them: a
/// closing quote that continues an open quotation, or punctuation the ASR
/// put at the start of a segment.
const ATTACHED: &[char] = &[
    '\u{201D}', '\u{2019}', '\u{00BB}', ')', ']', ',', '.', ';', ':', '!', '?', '\u{2026}',
];

/// Our own output for the current passage: what has been delivered, kept to
/// a bounded tail for the cleanup model's context. Never read back from the
/// target application.
#[derive(Debug, Clone)]
pub struct Composer {
    tail: String,
    max_chars: usize,
    /// When each delivered piece was appended, and the byte in `tail` it
    /// starts at, oldest first.
    stamps: VecDeque<(Instant, usize)>,
}

impl Composer {
    /// Keeps at most `max_chars` characters of context. The cleanup prompt
    /// trims further; this only bounds memory.
    pub fn new(max_chars: usize) -> Self {
        Self { tail: String::new(), max_chars, stamps: VecDeque::new() }
    }

    /// The delivered text of this passage, most recent last (bounded).
    pub fn context(&self) -> &str {
        &self.tail
    }

    /// The cleanup model's context: what was delivered in the last
    /// `window`, at most `max_chars` of it, starting at a sentence or
    /// paragraph where it's cut.
    pub fn recent(&self, window: Duration, max_chars: usize) -> &str {
        self.recent_at(Instant::now(), window, max_chars)
    }

    /// [`Composer::recent`] for the text before byte `end` of the context:
    /// the context of a piece already delivered, when it's cleaned later.
    pub(crate) fn recent_before(&self, end: usize, window: Duration, max_chars: usize) -> &str {
        self.recent_until(Instant::now(), end, window, max_chars)
    }

    fn recent_at(&self, now: Instant, window: Duration, max_chars: usize) -> &str {
        self.recent_until(now, self.tail.len(), window, max_chars)
    }

    fn recent_until(&self, now: Instant, end: usize, window: Duration, max_chars: usize) -> &str {
        let start = self
            .stamps
            .iter()
            .filter(|&&(_, at)| at < end)
            .find(|(t, _)| now.saturating_duration_since(*t) <= window)
            .map_or(end, |&(_, at)| at);
        bd_cleanup::prompt::trim_context(&self.tail[start..end], max_chars)
    }

    /// Replaces the delivered text from byte `from` on with `text`, as one
    /// piece from when the first piece it replaces was delivered: a
    /// sentence tidied in place, and what was typed after it.
    pub(crate) fn replace_from(&mut self, from: usize, text: &str) {
        let at = self.stamps.iter().find(|&&(_, start)| start >= from).map_or_else(Instant::now, |&(t, _)| t);
        self.tail.truncate(from);
        self.drop_stamps_after(from);
        if !text.is_empty() {
            self.stamps.push_back((at, from));
        }
        self.tail.push_str(text);
        self.trim();
    }

    /// Starts a new passage: no context, nothing to join onto.
    pub fn clear(&mut self) {
        self.tail.clear();
        self.stamps.clear();
    }

    /// Appends one cleaned segment and returns exactly what to deliver: how
    /// many characters to take back first (the trailing space before a break
    /// or a closing mark), then the segment with the space it needs after it.
    /// Empty when the segment has nothing in it.
    pub fn append(&mut self, segment: &str) -> (usize, String) {
        self.append_placed(segment, PunctuationPlacement::default())
    }

    /// [`Composer::append`] with the punctuation setting (see [`join_placed`]).
    pub(crate) fn append_placed(&mut self, segment: &str, placement: PunctuationPlacement) -> (usize, String) {
        self.append_at(Instant::now(), segment, placement)
    }

    fn append_at(&mut self, now: Instant, segment: &str, placement: PunctuationPlacement) -> (usize, String) {
        let (take_back, delta) = join_placed(&self.tail, segment, placement);
        for _ in 0..take_back {
            self.tail.pop();
        }
        self.drop_stamps_after(self.tail.len());
        if !delta.is_empty() {
            self.stamps.push_back((now, self.tail.len()));
        }
        self.tail.push_str(&delta);
        self.trim();
        (take_back, delta)
    }

    /// Takes back `delivered`, the most recent [`Composer::append`]'s
    /// result, after it was erased. If it is no longer all in the context
    /// (trimmed away), the context is dropped rather than left wrong.
    pub fn retract(&mut self, delivered: &str) {
        if self.tail.ends_with(delivered) {
            self.tail.truncate(self.tail.len() - delivered.len());
            self.drop_stamps_after(self.tail.len());
        } else {
            self.clear();
        }
    }

    /// Forgets the pieces that started at or after byte `len` (taken back).
    fn drop_stamps_after(&mut self, len: usize) {
        while self.stamps.back().is_some_and(|&(_, at)| at >= len) {
            self.stamps.pop_back();
        }
    }

    fn trim(&mut self) {
        let len = self.tail.chars().count();
        if len <= self.max_chars {
            return;
        }
        let cut = self.tail.char_indices().nth(len - self.max_chars).map_or(0, |(i, _)| i);
        self.tail.drain(..cut);
        // A piece cut into keeps its time, from the new start.
        for stamp in &mut self.stamps {
            stamp.1 = stamp.1.saturating_sub(cut);
        }
        while self.stamps.len() > 1 && self.stamps[1].1 == 0 {
            self.stamps.pop_front();
        }
    }
}

/// `text` with each paragraph break (a run of two or more newlines) made a
/// single newline.
pub fn single_return_paragraphs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' && out.ends_with('\n') {
            continue;
        }
        out.push(c);
    }
    out
}

/// What to add after `before` so that `segment` reads on from it: how many
/// characters to take back first, and the text.
///
/// Each segment ends with a space rather than starting with one, so a
/// paragraph the user starts by pressing Enter themselves begins cleanly; a
/// trailing space is invisible. Before a break or a mark that attaches to
/// the word before it (a closing quote, a comma), that space is taken back.
///
/// A special word's own spaces at the segment's start or end, written
/// [`bd_vocab::SPACE`], are typed whatever comes before or after, the space
/// joining puts there counting as one of them.
pub fn join(before: &str, segment: &str) -> (usize, String) {
    join_placed(before, segment, PunctuationPlacement::default())
}

/// [`join`] with the punctuation setting, for a comma said after a quotation
/// that ends in an abbreviation (“the U.S.”).
pub(crate) fn join_placed(before: &str, segment: &str, placement: PunctuationPlacement) -> (usize, String) {
    let segment = segment.trim_start_matches([' ', '\t']).trim_end_matches([' ', '\t']);
    let own_lead = segment.len() - segment.trim_start_matches(bd_vocab::SPACE).len();
    if own_lead == segment.len() && own_lead > 0 {
        return (0, String::new());
    }
    let own_trail = segment.len() - segment.trim_end_matches(bd_vocab::SPACE).len();
    if own_lead + own_trail > 0 {
        let width = bd_vocab::SPACE.len_utf8();
        let (take_back, mut text) = join_placed(before, &segment[own_lead..segment.len() - own_trail], placement);
        if own_lead > 0 {
            let have = before.len() - before.trim_end_matches(' ').len();
            let lead = text.len() - text.trim_start_matches(' ').len();
            text.replace_range(..lead, &" ".repeat((own_lead / width).saturating_sub(have)));
        }
        if own_trail > 0 {
            let trail = text.len() - text.trim_end_matches(' ').len();
            text.truncate(text.len() - trail);
            text.push_str(&" ".repeat(own_trail / width));
        }
        return (take_back, text);
    }
    // A break the model starts with after a dictated one ("new paragraph",
    // then a model that also opens the next speaker's paragraph) is the same
    // break: never more than one blank line.
    let ending = before.trim_end_matches([' ', '\t']);
    let have = ending.len() - ending.trim_end_matches('\n').len();
    let lead = segment.len() - segment.trim_start_matches('\n').len();
    let segment = if have > 0 && lead > 0 && have + lead > 2 { &segment[lead.min(lead + have - 2)..] } else { segment };
    if segment.trim().is_empty() && !segment.contains('\n') {
        return (0, String::new());
    }
    let ends_open = segment.ends_with('\n') || segment.ends_with(OPENERS);
    let trail = if ends_open { "" } else { " " };
    let first = segment.chars().next().unwrap_or(' ');
    // A mark said on its own ("…so necessary" and then "exclamation
    // point"): it takes the place of the one the recognizer put there.
    if let Some(r) = replacing(before, segment, placement) {
        return (r.take_back, format!("{}{}{trail}", r.lead, &segment[r.said..]));
    }
    if MARKS.contains(&first) {
        let ending = before.trim_end_matches(' ');
        if ending.ends_with(MARKS) {
            let mark = &segment[..segment.len() - segment.trim_start_matches(MARKS).len()];
            let kept = before_mark(ending, mark);
            let gone = before[kept.len()..].chars().count();
            // An abbreviation's period stays, with the mark after it.
            let (more, text) = if kept.ends_with('.') { (0, format!("{segment}{trail}")) } else { join_placed(kept, segment, placement) };
            return (gone + more, text);
        }
    }
    let attaches = first == '\n' || ATTACHED.contains(&first);
    let (take_back, lead) = match before.chars().last() {
        None => (0, ""),
        Some(' ') if attaches => (1, ""),
        Some(c) if attaches || c.is_whitespace() || OPENERS.contains(&c) => (0, ""),
        // Text that doesn't end in our space (it was taken back, or erased).
        Some(_) => (0, " "),
    };
    (take_back, format!("{lead}{segment}{trail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_end_with_a_space() {
        assert_eq!(join("It rained. ", "We stayed in."), (0, "We stayed in. ".into()));
        assert_eq!(join("", "We stayed in."), (0, "We stayed in. ".into()));
        // A context that lost its trailing space gets one in front instead.
        assert_eq!(join("It rained.", "We stayed in."), (0, " We stayed in. ".into()));
    }

    #[test]
    fn a_mark_said_alone_replaces_the_one_before_it() {
        assert_eq!(join("So necessary. ", "!"), (2, "! ".into()));
        assert_eq!(join("Is it working. ", "?"), (2, "? ".into()));
        assert_eq!(join("Wait, ", "\u{2026}"), (2, "\u{2026} ".into()));
        assert_eq!(join("So necessary ", ","), (1, ", ".into()));
    }

    #[test]
    fn a_mark_said_after_a_quotation_replaces_the_one_inside_it() {
        assert_eq!(join("“the end.” ", "?"), (3, "”? ".into()));
        assert_eq!(join("“the end,” ", "!"), (3, "”! ".into()));
        assert_eq!(join("\"the end.\" ", "\u{2026}"), (3, "\"\u{2026} ".into()));
        // A comma or period goes where the old one was, inside or not.
        assert_eq!(join("“he said ‘go.’” ", ", and left."), (4, ",’” and left. ".into()));
        assert_eq!(join("“the end”. ", ", and left."), (2, ", and left. ".into()));
        // What the quotation says itself stays.
        assert_eq!(join("“Who?” ", ","), (1, ", ".into()));
        assert_eq!(join("“I thought...” ", "?"), (1, "? ".into()));
        assert_eq!(join("“the end.” ", "She left."), (0, "She left. ".into()));
    }

    #[test]
    fn an_abbreviation_keeps_its_period() {
        assert_eq!(join("in the U.S. ", "?"), (1, "? ".into()));
        assert_eq!(join("in the U.S. ", ", and left."), (1, ", and left. ".into()));
        assert_eq!(join("in the U.S., ", "?"), (2, "? ".into()));
        assert_eq!(join("“the U.S.” ", "?"), (2, "”? ".into()));
        assert_eq!(join("“the U.S.,” ", "?"), (3, "”? ".into()));
        assert_eq!(join("“the U.S.”, ", "?"), (3, "”? ".into()));
        // A period said after it is there already.
        assert_eq!(join("in the U.S. ", "."), (2, ". ".into()));
        assert_eq!(join("“the U.S.” ", ". And left."), (2, "” And left. ".into()));
        // The sentence's own goes.
        assert_eq!(join("It's plan B. ", "?"), (2, "? ".into()));
        assert_eq!(join("“It was I.” ", "?"), (3, "”? ".into()));
    }

    #[test]
    fn a_question_mark_the_quotation_has_isnt_doubled() {
        assert_eq!(join("“Who?” ", "?"), (2, "” ".into()));
        assert_eq!(join("\"Stop!\" ", "!"), (2, "\" ".into()));
        assert_eq!(join("“Stop!” ", "?"), (1, "? ".into()));
    }

    #[test]
    fn breaks_and_closing_marks_take_the_space_back() {
        assert_eq!(join("It rained. ", "\n\nNext day."), (1, "\n\nNext day. ".into()));
        assert_eq!(join("“Wait ", "” she said."), (1, "” she said. ".into()));
        assert_eq!(join("Done.\n", "Next."), (0, "Next. ".into()));
        assert_eq!(join("He said, “", "Go."), (0, "Go. ".into()));
        assert_eq!(join("Then: ", "\n"), (1, "\n".into()));
        assert_eq!(join("He said, ", "“Go"), (0, "“Go ".into()));
        assert_eq!(join("Open ", "“"), (0, "“".into()), "nothing after an opening mark");
    }

    #[test]
    fn a_model_break_after_a_dictated_one_is_one_break() {
        assert_eq!(join("Done.\n\n", "\n\nNext."), (0, "Next. ".into()));
        assert_eq!(join("Done.\n", "\n\nNext."), (0, "\nNext. ".into()));
        assert_eq!(join("Done.\n", "\nNext."), (0, "\nNext. ".into()), "two dictated new lines stay two");
        assert_eq!(join("Done. ", "\n\nNext."), (1, "\n\nNext. ".into()));
    }

    #[test]
    fn empty_segments_deliver_nothing_but_breaks_survive() {
        assert_eq!(join("Text. ", ""), (0, String::new()));
        assert_eq!(join("Text. ", "  "), (0, String::new()));
        assert_eq!(join("Text. ", "\n\n"), (1, "\n\n".into()));
    }

    #[test]
    fn a_special_words_own_spaces_are_typed() {
        let s = |n| bd_vocab::SPACE.to_string().repeat(n);
        // At a passage's start, after a break or an opening mark, where
        // joining puts no space.
        assert_eq!(join("", &format!("{}Ysolde came.", s(1))), (0, " Ysolde came. ".into()));
        assert_eq!(join("Done.\n", &format!("{}Ysolde came.", s(2))), (0, "  Ysolde came. ".into()));
        assert_eq!(join("(", &format!("{}Ysolde", s(1))), (0, " Ysolde ".into()));
        // After the space joining left, it's one of them.
        assert_eq!(join("Hello, ", &format!("{}Ysolde.", s(1))), (0, "Ysolde. ".into()));
        assert_eq!(join("Hello, ", &format!("{}Ysolde.", s(2))), (0, " Ysolde. ".into()));
        assert_eq!(join("Hello,", &format!("{}Ysolde.", s(1))), (0, " Ysolde. ".into()));
        // At the end: that many, even where joining would put none.
        assert_eq!(join("So ", &format!("Ysolde{}", s(2))), (0, "Ysolde  ".into()));
        assert_eq!(join("So ", &format!("(Ysolde{}", s(1))), (0, "(Ysolde ".into()));
        assert_eq!(join("So ", &format!("\u{201C}{}", s(1))), (0, "\u{201C} ".into()));
        assert_eq!(join("So ", &s(2)), (0, String::new()));
    }

    #[test]
    fn composer_keeps_a_bounded_tail() {
        let mut c = Composer::new(10);
        assert_eq!(c.append("One two."), (0, "One two. ".into()));
        assert_eq!(c.append("Three."), (0, "Three. ".into()));
        assert_eq!(c.context(), "o. Three. ");
        assert!(c.context().chars().count() <= 10);
        c.clear();
        assert_eq!(c.append("Fresh."), (0, "Fresh. ".into()));
        let mut c = Composer::new(100);
        c.append("Kept.");
        let (_, d) = c.append("Gone.");
        c.retract(&d);
        assert_eq!(c.context(), "Kept. ");
        assert_eq!(c.append("Back."), (0, "Back. ".into()));
        // A break takes the trailing space back, in the context too.
        assert_eq!(c.append("\n\nNew."), (1, "\n\nNew. ".into()));
        assert_eq!(c.context(), "Kept. Back.\n\nNew. ");
    }

    #[test]
    fn a_tidied_sentence_replaces_what_was_typed() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let mut c = Composer::new(4000);
        c.append_at(at(0), "Before.", PunctuationPlacement::Inside);
        c.append_at(at(10), "um so we", PunctuationPlacement::Inside);
        c.append_at(at(12), "Next.", PunctuationPlacement::Inside);
        let from = "Before. ".len();
        // Its context is what came before it.
        assert_eq!(c.recent_until(at(13), from, Duration::from_secs(90), 600), "Before. ");
        c.replace_from(from, "So we. Next. ");
        assert_eq!(c.context(), "Before. So we. Next. ");
        // The replaced text keeps the time of the first piece it replaced.
        assert_eq!(c.recent_at(at(95), Duration::from_secs(90), 600), "So we. Next. ");
        assert_eq!(c.recent_at(at(101), Duration::from_secs(90), 600), "");
    }

    #[test]
    fn cleanup_sees_only_recent_text() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let window = Duration::from_secs(90);
        let mut c = Composer::new(4000);
        c.append_at(at(0), "An old line in another app.", PunctuationPlacement::Inside);
        c.append_at(at(100), "Now this.", PunctuationPlacement::Inside);
        c.append_at(at(110), "And this.", PunctuationPlacement::Inside);
        // Joining still sees everything; cleanup only the last 90 s.
        assert_eq!(c.context(), "An old line in another app. Now this. And this. ");
        assert_eq!(c.recent_at(at(120), window, 600), "Now this. And this. ");
        assert_eq!(c.recent_at(at(300), window, 600), "");
        // ...and only so much of it, from a sentence.
        assert_eq!(c.recent_at(at(120), window, 12), "And this. ");
        // Taking a piece back takes its time with it.
        let (_, d) = c.append_at(at(115), "Gone.", PunctuationPlacement::Inside);
        c.retract(&d);
        assert_eq!(c.recent_at(at(120), window, 600), "Now this. And this. ");
        // A trimmed tail keeps the time of the piece it now starts in.
        let mut c = Composer::new(12);
        c.append_at(at(0), "First part.", PunctuationPlacement::Inside);
        c.append_at(at(50), "Second.", PunctuationPlacement::Inside);
        assert_eq!(c.context(), "rt. Second. ");
        assert_eq!(c.recent_at(at(60), Duration::from_secs(30), 600), "Second. ");
        assert_eq!(c.recent_at(at(60), window, 600), "rt. Second. ");
    }
}
