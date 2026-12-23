//! Tidying text typed as it's spoken, in place: each finished sentence goes
//! to the cleanup model on a thread of its own while typing goes on, and
//! when the cleaned sentence comes back the page is taken back to where the
//! two differ and typed again from there, words typed since included.
//!
//! A sentence is swapped only while what was typed is sure to be what's
//! there: every piece of it still delivered in this passage (not scratched
//! or edited, no new passage or stop since), typed in the last
//! [`REWRITE_WINDOW`], and as [`super::rewrite`] checks. Otherwise it stays
//! as typed.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bd_core::PunctuationPlacement;
use crossbeam_channel::{Receiver, never};

use super::cleaner::{Cleaned, Cleaner};
use super::rewrite::drop_last;
use super::{Finisher, Typed};
use crate::compose::{join_placed, single_return_paragraphs};
use crate::end_mark::{MARKS, closing_taken, ends_quoted, replacing, split_closed};
use crate::{Event, Stage};

/// A sentence typed longer ago than this stays as typed: the speaker may
/// have moved on, clicked, or typed.
const REWRITE_WINDOW: Duration = Duration::from_secs(15);

pub(super) struct Tidy {
    cleaner: Cleaner,
    /// Utterances typed since the last sentence went to the model, and when
    /// the first of them was typed.
    open: Vec<u64>,
    open_since: Option<Instant>,
    /// Sentences waiting for the model, oldest first.
    waiting: VecDeque<Vec<u64>>,
    in_flight: Option<Sent>,
}

/// A sentence with the model.
struct Sent {
    ids: Vec<u64>,
    raw: String,
    context: String,
    /// Edited by voice since it was sent: the answer is for old words.
    void: bool,
}

impl Finisher {
    /// Utterance `id` was just typed as spoken: queue it for tidying, as a
    /// sentence once one ends. Does nothing without a cleanup model.
    pub(super) fn tidy_typed(&mut self, id: u64, ends_sentence: bool) {
        if self.tidy.is_none() {
            let Some(engine) = self.cleanup.take() else { return };
            let Some(cleaner) = Cleaner::spawn(engine) else { return };
            self.tidy = Some(Tidy { cleaner, open: Vec::new(), open_since: None, waiting: VecDeque::new(), in_flight: None });
        }
        let tidy = self.tidy.as_mut().expect("just made");
        if tidy.open.is_empty() {
            tidy.open_since = Some(Instant::now());
        }
        tidy.open.push(id);
        if ends_sentence {
            self.close_sentence();
        }
        self.tidy_send();
    }

    /// The model's answers, to wait on with the input.
    pub(super) fn tidy_results(&self) -> Receiver<Cleaned> {
        self.tidy.as_ref().map_or_else(never, |t| t.cleaner.results.clone())
    }

    /// How long until an unfinished sentence goes to the model anyway.
    pub(super) fn tidy_wait(&self) -> Option<Duration> {
        let since = self.tidy.as_ref()?.open_since?;
        let limit = if self.speaking.is_some() { self.sentence_hold_speaking } else { self.sentence_hold };
        Some((since + limit).saturating_duration_since(Instant::now()))
    }

    /// Sends an unfinished sentence that has waited long enough.
    pub(super) fn tidy_due(&mut self) {
        if self.tidy_wait().is_some_and(|left| left.is_zero()) {
            self.close_sentence();
            self.tidy_send();
        }
    }

    /// One of the model's answers.
    pub(super) fn tidied(&mut self, (result, elapsed, report): Cleaned) {
        let Some(sent) = self.tidy.as_mut().and_then(|t| t.in_flight.take()) else { return };
        match result {
            Ok(text) => {
                let written = report.as_ref().and_then(|r| r.model_output.as_deref());
                let text = keep_open_end(&sent.raw, &text, written);
                self.note_cleaned(sent.ids.clone(), sent.context.clone(), &sent.raw, &text, elapsed, report, false);
                let swapped = if sent.void { Err("edited since") } else { self.rewrite(&sent, &text, elapsed) };
                if let Err(why) = swapped {
                    tracing::info!(segment = sent.ids[0], why, "tidied sentence left as typed");
                }
            }
            Err(message) => self.emit(Event::Error { stage: Stage::Cleanup, message }),
        }
        self.tidy_send();
    }

    /// Before typed text is forgotten (a stop, a sleep, the end): tidies
    /// everything typed so far, waiting for the model.
    pub(super) fn tidy_flush(&mut self) {
        self.close_sentence();
        loop {
            self.tidy_send();
            let Some(tidy) = self.tidy.as_ref() else { return };
            if tidy.in_flight.is_none() {
                return;
            }
            match tidy.cleaner.results.recv() {
                Ok(cleaned) => self.tidied(cleaned),
                Err(_) => return self.tidy_stop(),
            }
        }
    }

    /// A new passage, or a test: what's typed so far belongs to the old one
    /// (perhaps another app), so it stays as it is.
    pub(super) fn tidy_drop(&mut self) {
        if let Some(tidy) = self.tidy.as_mut() {
            tidy.open.clear();
            tidy.open_since = None;
            tidy.waiting.clear();
        }
    }

    /// Typed pieces `ids` were edited by voice: a tidy of the old words
    /// mustn't undo that.
    pub(super) fn tidy_void(&mut self, ids: &[u64]) {
        let Some(tidy) = self.tidy.as_mut() else { return };
        if let Some(sent) = tidy.in_flight.as_mut()
            && sent.ids.iter().any(|id| ids.contains(id))
        {
            sent.void = true;
        }
    }

    /// Stops tidying (the pad, or typing a sentence at a time, took over, or
    /// the model panicked) and has the model back, if there still is one.
    /// What's typed and not tidied yet stays as typed.
    pub(super) fn tidy_stop(&mut self) {
        if let Some(tidy) = self.tidy.take() {
            self.cleaner_stop(tidy.cleaner);
        }
    }

    fn close_sentence(&mut self) {
        if let Some(tidy) = self.tidy.as_mut()
            && !tidy.open.is_empty()
        {
            tidy.waiting.push_back(std::mem::take(&mut tidy.open));
            tidy.open_since = None;
        }
    }

    /// Gives the model the next waiting sentence, if it's free.
    fn tidy_send(&mut self) {
        loop {
            let Some(tidy) = self.tidy.as_mut() else { return };
            if tidy.in_flight.is_some() {
                return;
            }
            let Some(mut ids) = tidy.waiting.pop_front() else { return };
            // Scratched since: what's left of the sentence.
            ids.retain(|id| self.typed.iter().any(|t| t.id == *id));
            let Some((k, finished)) = self.typed_from(&ids) else { continue };
            // As they were said: with their own closing marks, not the ones of
            // the piece before.
            let (first, rest) = self.typed[k..].split_at(1);
            let (rest, later) = rest.split_at(ids.len() - 1);
            let mut raw = first[0].own_text();
            raw.extend(rest.iter().map(|t| t.text.as_str()));
            raw.push_str(later.iter().find(|t| !t.text.is_empty()).map_or("", Typed::carried));
            let raw = raw.trim_matches([' ', '\t']).to_string();
            if !raw.chars().any(char::is_alphanumeric) {
                continue;
            }
            let end = self.composer.context().len() - finished.len();
            let context = self.composer.recent_before(end, self.context_window, self.cleanup_context_chars).trim_end_matches(' ');
            let marks = self.composer.held_at(end).map_or("", |h| h.marks.as_str());
            let context = format!("{context}{marks}{}", first[0].carried());
            let job = (context.clone(), raw.clone(), self.style.clone(), self.vocabulary.spellings());
            let tidy = self.tidy.as_mut().expect("checked above");
            if tidy.cleaner.send(job) {
                tidy.in_flight = Some(Sent { ids, raw, context, void: false });
            } else {
                self.tidy_stop();
            }
            return;
        }
    }

    /// Where the typed pieces `ids` start in [`Finisher::typed`], one after
    /// another, with everything typed from there on; `None` unless that is
    /// all there, at the end of what's been delivered.
    fn typed_from(&self, ids: &[u64]) -> Option<(usize, String)> {
        let k = self.typed.iter().position(|t| Some(&t.id) == ids.first())?;
        let run = self.typed.get(k..k + ids.len())?;
        if !run.iter().map(|t| t.id).eq(ids.iter().copied()) {
            return None;
        }
        let finished: String = self.typed[k..].iter().map(|t| t.text.as_str()).collect();
        self.composer.context().ends_with(&finished).then_some((k, finished))
    }

    /// Swaps the tidied sentence in on the page, if that's still safe.
    fn rewrite(&mut self, sent: &Sent, cleaned: &str, elapsed: Duration) -> Result<(), &'static str> {
        let (k, finished) = self.typed_from(&sent.ids).ok_or("not all there any more")?;
        if self.typed[k].at.elapsed() > REWRITE_WINDOW {
            return Err("typed too long ago");
        }
        let tail = self.composer.context();
        let before = &tail[..tail.len() - finished.len()];
        let first = &self.typed[k];
        let cleaned = if self.blank_line_paragraphs { cleaned.to_string() } else { single_return_paragraphs(cleaned) };
        // What it was said after, with its own closing marks back.
        let mut base = format!("{before}{}", first.carried());
        // After a list item it's a new sentence, whatever the item ends with
        // (as [`Finisher::on_from`] typed it).
        let after_item = self.composer.held_at(before.len()).is_some();
        let cleaned = if after_item { self.vocabulary.space(&cleaned) } else { self.join_on(&base, &cleaned) };
        if cleaned.starts_with([',', '.'])
            && let Some(1..) = first.closing_at()
            && !before.ends_with('.')
        {
            // The mark it starts with was typed inside them, and goes there
            // again (after an abbreviation's period it does anyway).
            base.insert(before.len(), '.');
        }
        let (back, delta) = join_placed(&base, &cleaned, self.style.punctuation);
        // Where the old page and the new can first differ: in the text
        // before, when the new sentence takes its trailing space back.
        let kept = drop_last(&base, back);
        let cut = kept.len().min(before.len());
        let given_back = kept[cut..].to_string();
        let taken = before[cut..].chars().count();
        let closing = closing_taken(&base, back);
        let end = k + sent.ids.len();
        // Pieces with nothing left of them can't say what follows.
        let next = self.typed[end..].iter().position(|t| !t.text.is_empty()).map(|i| end + i);
        let mut later = self.typed[end..].to_vec();
        let mut merged = Typed { id: sent.ids[0], text: delta, closing, quote_before: first.quote_before, at: first.at };
        if let Some(next) = next {
            read_into(&mut merged.text, &mut later[next - end], self.style.punctuation);
        }
        let rest: String = later.iter().map(|t| t.text.as_str()).collect();
        self.rewrite_from(cut, &format!("{given_back}{}{rest}", merged.text), merged.id, &sent.raw, Some(elapsed))?;
        self.typed_taken_back(k, taken);
        if let Some(before) = k.checked_sub(1).and_then(|i| self.typed.get_mut(i)) {
            before.text.push_str(&given_back);
        }
        let merged = (!merged.text.is_empty()).then_some(merged);
        self.typed.splice(k.., merged.into_iter().chain(later));
        Ok(())
    }
}

/// Makes a tidied `sentence` read on into `next`, the piece typed after it.
/// A mark said after the sentence ("…ready" and then "question mark") took
/// the place of the one it ended with: the tidied sentence doesn't bring
/// that back ("ready. ?", “ready.”?).
fn read_into(sentence: &mut String, next: &mut Typed, placement: PunctuationPlacement) {
    let closed = ends_quoted(sentence);
    // The sentence has its closing marks itself now.
    let said = if closed { next.own_text() } else { next.text.clone() };
    if let Some(r) = replacing(sentence, &said, placement) {
        next.closing = closing_taken(sentence, r.take_back);
        next.text = format!("{}{}", r.lead, &said[r.said..]);
        sentence.truncate(drop_last(sentence, r.take_back).len());
        return;
    }
    if said.starts_with(MARKS) || !next.carried().is_empty() {
        sentence.truncate(sentence.trim_end_matches(' ').trim_end_matches(MARKS).len());
    }
    if closed {
        next.closing.clear();
    }
    next.text = said;
}

/// Marks that end a sentence.
const ENDS: &[char] = &['.', '!', '?', '\u{2026}'];

/// A piece that went to the model before its sentence ended (it waited too
/// long, the speaker still talking) keeps its own last mark: the model
/// takes it for a whole sentence and ends it ("…in my life," came back
/// "…in my life." with "but it's improving" still to come, a tester,
/// 2026-10-22).
///
/// A mark inside a closing quotation mark is dialog's own, unless the model
/// wrote it after the quotation (`written`, its answer) and the punctuation
/// setting moved it in.
fn keep_open_end(raw: &str, cleaned: &str, written: Option<&str>) -> String {
    let raw = raw.trim_end();
    let body = cleaned.trim_end();
    let quotes = |c: char| "\"\u{201D}\u{2019}'".contains(c);
    if raw.ends_with(ENDS) || raw.ends_with(quotes) {
        return cleaned.to_string();
    }
    let open = &raw[raw.trim_end_matches(MARKS).len()..];
    let after = &cleaned[body.len()..];
    if !body.ends_with(quotes) {
        return format!("{}{open}{after}", body.trim_end_matches(MARKS));
    }
    let moved_in = written.and_then(|w| w.trim_end().strip_suffix([',', '.'])).is_some_and(|w| {
        let quoted = w.trim_end_matches(quotes);
        quoted.len() < w.len() && !quoted.ends_with(MARKS)
    });
    // The period of an abbreviation is the model's, unless it was heard.
    let dotted = raw.split_whitespace().next_back().is_some_and(|w| w.contains('.'));
    let quoted = split_closed(body).filter(|_| moved_in).map(|(words, closing)| match words.strip_suffix('.') {
        Some(bare) if !dotted => (bare, closing),
        _ => (words, closing),
    });
    let open = open.trim_start_matches('.');
    match quoted {
        Some((words, closing)) if open == "," => format!("{words},{closing}{after}"),
        Some((words, closing)) => format!("{words}{closing}{open}{after}"),
        None => cleaned.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::keep_open_end;

    #[test]
    fn an_unfinished_piece_stays_open() {
        let raw = "Had the worst sore throat I ever had in my life,";
        assert_eq!(keep_open_end(raw, "Had the worst sore throat I ever had in my life.", None), raw);
        assert_eq!(keep_open_end("a new message from Hendrick for the pod,", "A new message from Hendrick for the pod?", None), "A new message from Hendrick for the pod,");
        assert_eq!(keep_open_end("But little by little", "But little by little.", None), "But little by little");
        // A finished sentence is the model's to punctuate.
        assert_eq!(keep_open_end("Oh yeah.", "Oh yeah!", None), "Oh yeah!");
        assert_eq!(keep_open_end("Direct email is:", "Direct email is:", None), "Direct email is:");
        // Dialog the model ended stays as it is.
        assert_eq!(keep_open_end("he said hi", "He said \u{201C}hi.\u{201D}", None), "He said \u{201C}hi.\u{201D}");
        assert_eq!(keep_open_end("he said hi", "He said “hi.”", Some("He said “hi.”")), "He said “hi.”");
    }

    #[test]
    fn an_unfinished_piece_ending_in_a_fragment_stays_open() {
        let open = |raw, cleaned, written| keep_open_end(raw, cleaned, Some(written));
        assert_eq!(open("she called it the end", "She called it “the end.”", "She called it “the end”."), "She called it “the end”");
        assert_eq!(open("she called it the end,", "She called it “the end.”", "She called it “the end”."), "She called it “the end,”");
        assert_eq!(open("she called it the end;", "She called it “the end.”", "She called it “the end”."), "She called it “the end”;");
        assert_eq!(open("she called it the end.", "She called it “the end.”", "She called it “the end”."), "She called it “the end.”");
        // An abbreviation keeps the period it was heard with.
        assert_eq!(open("she called it the U.S.,", "She called it “the U.S.”", "She called it “the U.S”."), "She called it “the U.S.,”");
        assert_eq!(open("she called it Acme Inc", "She called it “Acme Inc.”", "She called it “Acme Inc”."), "She called it “Acme Inc”");
        // The model's doubled mark was dialog's own.
        assert_eq!(open("he said go home", "He said “go home.”", "He said “go home.”."), "He said “go home.”");
        assert_eq!(open("he said stop", "He said “Stop!”", "He said “Stop!”."), "He said “Stop!”");
    }
}
