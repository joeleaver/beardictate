//! Bear Pad: dictation collects in a pad instead of being typed, and goes to
//! the focused application in one piece when the user says "bear, send it".
//!
//! Each segment lands in the pad as soon as it is heard, with spoken
//! commands applied: raw. The cleanup model works on the pad, not on each
//! segment: when the speaker pauses, it cleans the paragraph being dictated
//! (the clean part again, with the raw sentences after it), with the two
//! paragraphs before as context. So a later sentence can still fix an earlier
//! one in the same paragraph, and the model never sees more than a few
//! paragraphs at once.
//!
//! The pad is a list of spans: a raw span is one segment; a clean span is
//! the cleaned text of the segments it was made from, which it keeps, so
//! "scratch that" can take one segment out of it (the rest goes back to raw
//! and is cleaned again). What was said in list mode or a case mode stays as
//! it was said: it's never cleaned, only read as context.

use bd_core::PunctuationPlacement;

use crate::compose::{Held, join_placed};

/// A clean pass takes at most about this many characters of the pad.
const BATCH_CHARS: usize = 900;
/// Paragraphs before the cleaned text that the model gets as context.
const CONTEXT_PARAGRAPHS: usize = 2;

/// What the user can do to the pad besides dictating into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PadAction {
    /// Type the pad at the cursor in the focused application, and empty it.
    Send,
    /// Empty it ("scratch that" brings it back).
    Clear,
    /// Take back the last thing said or done, like "scratch that".
    Undo,
    /// Replace the last `from` in the pad with `to`.
    Change { from: String, to: String },
    /// Take the last `word` (or words) out of the pad.
    Delete(String),
    /// List mode on ("bear, start a list") or off ("bear, end the list"),
    /// in the pad or your app.
    List(bool),
    /// A case mode ("bear, all caps", "bear, normal case"), in the pad or
    /// your app.
    Case(crate::CaseMode),
}

/// What the pad shows: its text in order, each part clean or still raw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PadView {
    pub parts: Vec<PadPart>,
    /// The cleanup model is working on the pad.
    pub cleaning: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PadPart {
    pub text: String,
    /// Cleaned (or there is no cleanup model): as it will be sent.
    pub clean: bool,
}

impl PadView {
    pub fn text(&self) -> String {
        self.parts.iter().map(|p| p.text.as_str()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.iter().all(|p| p.text.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seg {
    id: u64,
    /// After the command pass.
    text: String,
    /// Whether a commanded quotation was open before it.
    quote_before: bool,
    /// Never cleaned.
    kept: bool,
    /// How it ends, when it's a list item.
    held: Option<Held>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    segs: Vec<Seg>,
    /// The cleaned text of `segs`; `None` while raw (then it has one seg).
    cleaned: Option<String>,
}

impl Span {
    fn raw(seg: Seg) -> Span {
        Span { segs: vec![seg], cleaned: None }
    }

    /// Waiting for the cleanup model.
    fn is_raw(&self) -> bool {
        self.cleaned.is_none() && !self.kept()
    }

    fn kept(&self) -> bool {
        self.segs.iter().any(|s| s.kept)
    }

    fn text(&self) -> &str {
        self.cleaned.as_deref().unwrap_or(&self.segs[0].text)
    }

    fn text_mut(&mut self) -> &mut String {
        match &mut self.cleaned {
            Some(t) => t,
            None => &mut self.segs[0].text,
        }
    }
}

#[derive(Debug, Clone)]
enum Change {
    Segment(u64),
    /// An edit or a clear, with the pad as it was before.
    Edit(Vec<Span>),
}

/// Part of the pad to clean: spans `start..end`, joined into `raw`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Batch {
    pub start: usize,
    spans: Vec<Span>,
    pub raw: String,
    pub context: String,
}

#[derive(Debug, Default)]
pub(crate) struct Pad {
    spans: Vec<Span>,
    history: Vec<Change>,
    /// A streaming recognizer's text for the utterance still being spoken.
    live: String,
    /// The punctuation setting.
    placement: PunctuationPlacement,
}

impl Pad {
    pub fn is_empty(&self) -> bool {
        self.spans.iter().all(|s| s.text().trim().is_empty())
    }

    pub fn has_raw(&self) -> bool {
        self.spans.iter().any(Span::is_raw)
    }

    pub fn set_placement(&mut self, placement: PunctuationPlacement) {
        self.placement = placement;
    }

    /// Shows the utterance being spoken after the pad's text, until it's
    /// [`pushed`](Self::push). Empty clears it.
    pub fn set_live(&mut self, text: &str) {
        text.clone_into(&mut self.live);
    }

    /// Adds a segment, raw. `text` is after the command pass.
    pub fn push(&mut self, id: u64, text: String, quote_before: bool) {
        self.push_seg(Seg { id, text, quote_before, kept: false, held: None });
    }

    /// Adds a segment that stays as it is: a list item, which ends as `held`
    /// says, or one in a case mode.
    pub fn push_kept(&mut self, id: u64, text: String, quote_before: bool, held: Option<Held>) {
        self.push_seg(Seg { id, text, quote_before, kept: true, held });
    }

    /// How the list item at the end ended, if there is one.
    pub fn held(&self) -> Option<&Held> {
        self.held_before(self.spans.len())
    }

    /// The same for the one before span `i`.
    pub fn held_before(&self, i: usize) -> Option<&Held> {
        self.spans[..i].last().and_then(|s| s.segs.last()).and_then(|s| s.held.as_ref())
    }

    /// The mark the list item at the end, if there is one, was left without.
    pub fn marks_left_off(&self) -> &str {
        self.held().map_or("", |h| h.marks.as_str())
    }

    /// What's pushed next isn't in the list: the item at the end, if there
    /// is one, gets the mark it was left without.
    pub fn end_item(&mut self) {
        if let Some(span) = self.spans.last_mut()
            && let Some(held) = span.segs.last_mut().and_then(|s| s.held.as_mut())
        {
            let marks = std::mem::take(&mut held.marks);
            span.text_mut().push_str(&marks);
        }
    }

    fn push_seg(&mut self, seg: Seg) {
        let Seg { id, ref text, .. } = seg;
        self.live.clear();
        if text.trim().is_empty() && !text.contains('\n') {
            return;
        }
        self.spans.push(Span::raw(seg));
        self.history.push(Change::Segment(id));
    }

    /// Takes back the last segment or edit. Returns the commanded-quotation
    /// state to carry on with (`quote_now` unless a segment went), or `None`
    /// when there was nothing to take back.
    pub fn undo(&mut self, quote_now: bool) -> Option<bool> {
        match self.history.pop()? {
            Change::Edit(before) => {
                self.spans = before;
                Some(quote_now)
            }
            Change::Segment(id) => {
                let Some(i) = self.spans.iter().position(|s| s.segs.iter().any(|g| g.id == id)) else {
                    return Some(quote_now);
                };
                let span = self.spans.remove(i);
                let mut quote = quote_now;
                let mut rest = Vec::new();
                for seg in span.segs {
                    if seg.id == id {
                        quote = seg.quote_before;
                    } else {
                        rest.push(Span::raw(seg));
                    }
                }
                self.spans.splice(i..i, rest);
                Some(quote)
            }
        }
    }

    /// Whether the segment `id` is in the pad.
    pub fn has(&self, id: u64) -> bool {
        self.spans.iter().any(|s| s.segs.iter().any(|g| g.id == id))
    }

    /// Empties the pad, which "scratch that" can undo. False if it was empty.
    pub fn clear(&mut self) -> bool {
        if self.spans.is_empty() {
            return false;
        }
        self.history.push(Change::Edit(std::mem::take(&mut self.spans)));
        true
    }

    /// Replaces the last whole-word `from` (any case) with `to`, which takes
    /// the capital of the word it replaces. False if `from` isn't there.
    pub fn change(&mut self, from: &str, to: &str) -> bool {
        let from = from.trim();
        if from.is_empty() {
            return false;
        }
        let before = self.spans.clone();
        for i in (0..self.spans.len()).rev() {
            let marks_before = self.held_before(i).map_or(String::new(), |h| h.marks.clone());
            let span = &mut self.spans[i];
            // Only a list item has one, and it's a span of its own.
            let mut held = span.segs.last_mut().and_then(|s| s.held.take());
            let item = held.is_some();
            let edited = edit_item(span.text_mut(), &mut held, &marks_before, from, to);
            if let Some(seg) = span.segs.last_mut() {
                seg.held = held;
            }
            if edited {
                if item && span.text().is_empty() {
                    self.spans.remove(i);
                }
                self.history.push(Change::Edit(before));
                return true;
            }
        }
        false
    }

    /// Everything in the pad, ready to send; the pad is left empty, with
    /// nothing to undo (the text has gone to another application).
    pub fn take(&mut self) -> String {
        let text = self.settled();
        self.spans.clear();
        self.history.clear();
        text.trim_end_matches([' ', '\t']).to_string()
    }

    /// The pad's text. With `no_model`, raw text shows as clean (nothing
    /// will clean it).
    pub fn view(&self, no_model: bool) -> PadView {
        let mut acc = String::new();
        let mut parts: Vec<PadPart> = Vec::new();
        for span in &self.spans {
            let (back, delta) = join_placed(&acc, span.text(), self.placement);
            for _ in 0..back {
                acc.pop();
                pop_part(&mut parts);
            }
            acc.push_str(&delta);
            let clean = no_model || !span.is_raw();
            push_part(&mut parts, delta, clean);
        }
        if !self.live.is_empty() {
            let (back, delta) = join_placed(&acc, &self.live, self.placement);
            for _ in 0..back {
                pop_part(&mut parts);
            }
            push_part(&mut parts, delta.trim_end_matches(' ').to_string(), false);
        }
        PadView { parts, cleaning: false }
    }

    /// The pad's text without the live line.
    pub(crate) fn settled(&self) -> String {
        self.text_before(self.spans.len())
    }

    /// The joined text before span `i`, before anything `i` takes back.
    pub(crate) fn text_before(&self, i: usize) -> String {
        let mut acc = String::new();
        for span in &self.spans[..i] {
            let (back, delta) = join_placed(&acc, span.text(), self.placement);
            for _ in 0..back {
                acc.pop();
            }
            acc.push_str(&delta);
        }
        acc
    }

    /// The next part to clean, if any: the paragraph the first raw span is
    /// in, from its start, through its last raw sentence that's finished.
    /// With `all`, through the last raw span, finished or not.
    pub fn next_batch(&self, all: bool) -> Option<Batch> {
        let first_raw = self.spans.iter().position(Span::is_raw)?;
        // Back to the start of the paragraph, within the size limit.
        let mut start = first_raw;
        let mut size = self.spans[first_raw].text().chars().count();
        while start > 0 {
            let prev = self.spans[start - 1].text();
            if self.spans[start - 1].kept() || starts_paragraph(self.spans[start].text()) || ends_paragraph(prev) {
                break;
            }
            size += prev.chars().count();
            if size > BATCH_CHARS {
                break;
            }
            start -= 1;
        }
        let mut raw = String::new();
        let mut finished = None;
        let mut end = start;
        while end < self.spans.len() {
            if self.spans[end].kept() {
                // Nothing more comes to finish it.
                finished = Some((end, raw.clone()));
                break;
            }
            // One paragraph a pass.
            if end > first_raw && (starts_paragraph(self.spans[end].text()) || ends_paragraph(self.spans[end - 1].text())) {
                break;
            }
            let (back, delta) = join_placed(&raw, self.spans[end].text(), self.placement);
            for _ in 0..back {
                raw.pop();
            }
            raw.push_str(&delta);
            end += 1;
            let raw_part = end > first_raw;
            if raw_part && ends_sentence(&raw) {
                finished = Some((end, raw.clone()));
            }
            if raw_part && raw.chars().count() >= BATCH_CHARS {
                break;
            }
        }
        let full = raw.chars().count() >= BATCH_CHARS;
        let (end, raw) = if all || (full && finished.is_none()) { (end, raw) } else { finished? };
        Some(Batch {
            start,
            spans: self.spans[start..end].to_vec(),
            raw: raw.trim_end_matches([' ', '\t']).to_string(),
            context: last_paragraphs(&self.text_before(start), CONTEXT_PARAGRAPHS).to_string(),
        })
    }

    /// Puts a batch's cleaned text in, if that part of the pad hasn't
    /// changed since. False when it had (the result is dropped).
    pub fn apply(&mut self, batch: Batch, cleaned: &str) -> bool {
        let end = batch.start + batch.spans.len();
        if self.spans.get(batch.start..end) != Some(&batch.spans[..]) {
            return false;
        }
        let segs = batch.spans.into_iter().flat_map(|s| s.segs).collect();
        let cleaned = cleaned.trim_end_matches([' ', '\t']).to_string();
        self.spans.splice(batch.start..end, [Span { segs, cleaned: Some(cleaned) }]);
        true
    }
}

/// Adds `text` to the last part when it's the same kind, else as a new one.
fn push_part(parts: &mut Vec<PadPart>, text: String, clean: bool) {
    match parts.last_mut() {
        Some(last) if last.clean == clean => last.text.push_str(&text),
        _ if text.is_empty() => {}
        _ => parts.push(PadPart { text, clean }),
    }
}

/// Takes the last character off the parts.
fn pop_part(parts: &mut Vec<PadPart>) {
    if let Some(last) = parts.last_mut() {
        last.text.pop();
        if last.text.is_empty() {
            parts.pop();
        }
    }
}

impl Batch {
    /// The segment ids in it.
    pub fn segments(&self) -> Vec<u64> {
        self.spans.iter().flat_map(|s| s.segs.iter().map(|g| g.id)).collect()
    }
}

fn starts_paragraph(text: &str) -> bool {
    text.trim_start_matches([' ', '\t']).starts_with('\n')
}

fn ends_paragraph(text: &str) -> bool {
    text.trim_end_matches([' ', '\t']).ends_with('\n')
}

/// Whether `text` ends a sentence (or a line), so it can be cleaned whole.
fn ends_sentence(text: &str) -> bool {
    let text = text.trim_end_matches([' ', '\t']);
    if text.ends_with('\n') {
        return true;
    }
    let text = text.trim_end_matches(['\u{201D}', '\u{2019}', '"', '\'', ')', ']', '\u{00BB}']);
    text.ends_with(['.', '!', '?', '\u{2026}'])
}

/// The last `n` paragraphs (or lines) of `text`.
fn last_paragraphs(text: &str, n: usize) -> &str {
    let text = text.trim_end();
    let mut seen = 0;
    let mut prev_newline = false;
    for (i, c) in text.char_indices().rev() {
        if c == '\n' {
            if !prev_newline {
                seen += 1;
                if seen == n {
                    return text[i + 1..].trim_start();
                }
            }
            prev_newline = true;
        } else {
            prev_newline = false;
        }
    }
    text
}

/// [`edit_text`] for a piece that may be a list item, which ended as `held`
/// says, after one left without `marks_before`. With no words left it's no
/// longer an item, and if it began with those marks they go too: the one
/// before is last again, without them. A mark that was said stays.
pub(crate) fn edit_item(text: &mut String, held: &mut Option<Held>, marks_before: &str, from: &str, to: &str) -> bool {
    if !edit_text(text, from, to) {
        return false;
    }
    if held.is_some() && !text.contains(char::is_alphanumeric) {
        *held = None;
        if text.trim_matches(' ') == marks_before {
            text.clear();
        }
    }
    true
}

/// Replaces the last `from` in `text` (whole words, ignoring case) with
/// `to`, capitalized like what it replaces; an empty `to` cuts it out. False
/// when `from` isn't there.
pub(crate) fn edit_text(text: &mut String, from: &str, to: &str) -> bool {
    let from = from.trim();
    if from.is_empty() {
        return false;
    }
    let Some((s, e)) = find_last(text, from) else { return false };
    let to = match_case(&text[s..e], to.trim());
    text.replace_range(s..e, &to);
    if to.is_empty() {
        tidy_cut(text, s);
    }
    true
}

/// The byte range of the last whole-word, ASCII-case-insensitive `needle`.
fn find_last(hay: &str, needle: &str) -> Option<(usize, usize)> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.len() > h.len() {
        return None;
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '\'' || c == '\u{2019}');
    (0..=h.len() - n.len()).rev().find_map(|s| {
        let e = s + n.len();
        let fits = hay.is_char_boundary(s) && hay.is_char_boundary(e) && h[s..e].eq_ignore_ascii_case(n);
        (fits && !word(hay[..s].chars().next_back()) && !word(hay[e..].chars().next())).then_some((s, e))
    })
}

/// `to` with the first letter capitalized when `found` started with one.
fn match_case(found: &str, to: &str) -> String {
    let capital = found.chars().next().is_some_and(char::is_uppercase);
    let mut chars = to.chars();
    match chars.next() {
        Some(c) if capital && c.is_lowercase() => c.to_uppercase().chain(chars).collect(),
        _ => to.to_string(),
    }
}

/// After a word was cut out at `at`: no doubled space, no space before a
/// mark, none at the start.
fn tidy_cut(text: &mut String, at: usize) {
    let next = text[at..].chars().next();
    let prev = text[..at].chars().next_back();
    let mark = |c: Option<char>| c.is_none_or(|c| c == ' ' || c == '\n' || ",.;:!?\u{201D}\u{2019})".contains(c));
    if prev == Some(' ') && mark(next) {
        text.remove(at - 1);
    } else if prev.is_none_or(|c| c == '\n') && next == Some(' ') {
        text.remove(at);
    }
}

#[cfg(test)]
#[path = "pad_tests.rs"]
mod tests;
