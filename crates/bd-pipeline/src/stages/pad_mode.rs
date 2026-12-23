//! The finisher in Bear Pad mode ([`crate::pad`]): segments go into the
//! pad, and the cleanup model runs on the pad, on a thread of its own, so a
//! segment shows in the pad while the one before is being cleaned.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, never, select};

use super::cleaner::{Cleaned, Cleaner};
use super::manner::Manner;
use super::placing::goes_on;
use super::{Finisher, Heard, list, pad_voice};
use crate::compose::{Held, single_return_paragraphs};
use crate::pad::{Batch, Pad};
use crate::{Event, PadAction, Stage};

/// Clean the finished sentences once the speaker has paused this long...
const PAUSE: Duration = Duration::from_millis(1500);
/// ...and an unfinished one after this long.
const LONG_PAUSE: Duration = Duration::from_secs(5);
/// How long to wait when nothing is due.
const IDLE: Duration = Duration::from_secs(3600);

pub(super) struct PadMode {
    pad: Pad,
    /// `None` without a cleanup model, or once it has panicked: the pad is
    /// sent as dictated.
    cleaner: Option<Cleaner>,
    in_flight: Option<Batch>,
    last_heard: Instant,
}

impl PadMode {
    /// A batch to clean now, if one is due.
    fn due(&self) -> Option<Batch> {
        if self.cleaner.is_none() || self.in_flight.is_some() {
            return None;
        }
        match self.last_heard.elapsed() {
            idle if idle >= LONG_PAUSE => self.pad.next_batch(true),
            idle if idle >= PAUSE => self.pad.next_batch(false),
            _ => None,
        }
    }

    /// How long until a batch may come due.
    fn wait(&self) -> Duration {
        if self.cleaner.is_none() || self.in_flight.is_some() || !self.pad.has_raw() {
            return IDLE;
        }
        let idle = self.last_heard.elapsed();
        if idle < PAUSE { PAUSE - idle } else { LONG_PAUSE.saturating_sub(idle).max(Duration::from_millis(10)) }
    }
}

impl Finisher {
    /// Turns Bear Pad mode on or off. Turning it off drops what's in the pad.
    pub(super) fn set_pad(&mut self, on: bool) {
        if on {
            self.tidy_stop();
        }
        match (on, self.pad.take()) {
            (true, None) => {
                let cleaner = self.cleanup.take().and_then(Cleaner::spawn);
                self.pad = Some(PadMode { pad: Pad::default(), cleaner, in_flight: None, last_heard: Instant::now() });
                self.pad_emit();
            }
            (true, Some(mode)) => self.pad = Some(mode),
            (false, Some(mode)) => {
                if !mode.pad.is_empty() {
                    tracing::warn!("Bear Pad turned off with text in it; dropped");
                }
                if let Some(cleaner) = mode.cleaner {
                    self.cleaner_stop(cleaner);
                }
                self.emit(Event::Pad(Default::default()));
            }
            (false, None) => {}
        }
        if let Some(mode) = self.pad.as_mut() {
            mode.pad.set_placement(self.style.punctuation);
        }
    }

    /// One turn of the loop in pad mode. False when the input has closed.
    pub(super) fn pad_step(&mut self, input: &Receiver<Heard>) -> bool {
        // Stops, wakes, and segments queued before pad mode came on.
        while let Some(item) = self.queue.pop_front() {
            self.handle(item, input);
        }
        let Some(mode) = self.pad.as_mut() else { return true };
        if let Some(batch) = mode.due() {
            self.pad_start(batch);
        }
        let Some(mode) = self.pad.as_ref() else { return true };
        let results = mode.cleaner.as_ref().map_or_else(never, |c| c.results.clone());
        let wait = mode.wait();
        select! {
            recv(input) -> heard => match heard {
                Ok(heard) => self.take_in(heard),
                // A batch with the model is waited out, its answer unread
                // (nothing sends the pad any more): see [`Cleaner`]. No
                // other is started.
                Err(_) => return false,
            },
            recv(results) -> cleaned => match cleaned {
                Ok(cleaned) => self.pad_cleaned(cleaned),
                Err(_) => self.pad_cleaner_lost(),
            },
            default(wait) => {}
        }
        true
    }

    /// Splits a pad command off the end of a segment.
    /// In your app, only the edits: there's no pad to send or clear.
    pub(super) fn pad_command(&self, text: String) -> (String, Option<PadAction>) {
        let in_pad = self.pad.is_some();
        let heard = pad_voice::heard(&text)
            .filter(|h| in_pad || matches!(h.action, PadAction::Change { .. } | PadAction::Delete(_) | PadAction::Undo | PadAction::List(_) | PadAction::Case(_)));
        match heard {
            Some(h) => (h.before, Some(h.action)),
            None => (text, None),
        }
    }

    /// `held`: how it ends, when it's a list item.
    pub(super) fn pad_push(&mut self, id: u64, text: String, manner: Manner, held: Option<Held>) {
        let Some(mode) = self.pad.as_mut() else { return };
        if !manner.list && goes_on(&text) {
            mode.pad.end_item();
        }
        let Some(mode) = self.pad.as_ref() else { return };
        // As typed into an app: no capital reading on from an open
        // sentence, and the special words' own spaces.
        let said = text;
        let text = self.on_from(&mode.pad.settled(), mode.pad.held(), &said, manner);
        let held = held.map(|h| h.led_by(mode.pad.held(), &said, &text));
        let Some(mode) = self.pad.as_mut() else { return };
        if manner.as_said() {
            mode.pad.push_kept(id, text, manner.quote_open, held);
        } else {
            mode.pad.push(id, text, manner.quote_open);
        }
        mode.last_heard = Instant::now();
        self.pad_emit();
    }

    /// A streaming recognizer's text so far, shown at the end of the pad.
    /// Its commands are carried out when it ends.
    pub(super) fn pad_live(&mut self, text: &str, manner: Manner) {
        let mut shown = bd_vocab::breaks_as_text(&self.own_words(text));
        let Some(mode) = self.pad.as_ref() else { return };
        let ends_item = if !manner.list && goes_on(&shown) { mode.pad.marks_left_off().to_string() } else { String::new() };
        if manner.as_said() && shown.chars().any(char::is_alphanumeric) {
            let cased = manner.case != crate::CaseMode::Normal;
            if cased {
                shown = self.in_case(&shown, manner.case, &[]);
            }
            if manner.list {
                shown = list::item(&shown, &[], cased, &self.vocabulary.spellings()).0;
            }
            shown = self.on_from(&mode.pad.settled(), mode.pad.held(), &shown, manner);
        }
        if !ends_item.is_empty() {
            // Only shown: these may turn out to be a command, or nothing,
            // and the item ends as it did.
            shown = format!("{ends_item} {}", shown.trim_start());
        }
        let Some(mode) = self.pad.as_mut() else { return };
        mode.pad.set_live(&shown);
        mode.last_heard = Instant::now();
        self.pad_emit();
    }

    /// "Scratch that": see [`Pad::undo`].
    pub(super) fn pad_undo(&mut self) -> Option<bool> {
        let pad = &mut self.pad.as_mut()?.pad;
        // Not one sent or cleared before.
        let first = self.first_item.filter(|&id| pad.has(id));
        let quote = pad.undo(self.quote_open);
        if let Some(first) = first.filter(|&id| !pad.has(id)) {
            self.item_dropped(first);
            // Undone with the pad's button while the next was being said.
            if let Some((_, manner)) = self.manner.as_mut() {
                manner.first = true;
            }
        }
        self.pad_emit();
        quote
    }

    pub(super) fn pad_action(&mut self, action: PadAction) {
        match action {
            PadAction::List(on) => return self.set_list(on),
            PadAction::Case(m) => return self.set_case(m),
            _ => {}
        }
        let Some(mode) = self.pad.as_mut() else { return };
        tracing::info!(?action, "pad");
        match action {
            PadAction::Send => return self.pad_send(),
            PadAction::Clear => {
                mode.pad.clear();
                // A quotation opened by voice goes with the text.
                self.quote_open = false;
            }
            PadAction::Undo => match self.pad_undo() {
                Some(quote) => self.quote_open = quote,
                None => self.emit(Event::ScratchTooLate),
            },
            PadAction::Change { from, to } => {
                if !mode.pad.change(&from, &to) {
                    self.emit(Event::PadNotFound { words: from });
                }
            }
            PadAction::Delete(words) => {
                if !mode.pad.change(&words, "") {
                    self.emit(Event::PadNotFound { words });
                }
            }
            PadAction::List(_) | PadAction::Case(_) => unreachable!("handled above"),
        }
        self.pad_emit();
    }

    /// Cleans what's left, then delivers the pad and empties it.
    fn pad_send(&mut self) {
        loop {
            let Some(mode) = self.pad.as_mut() else { return };
            if mode.in_flight.is_some() {
                match mode.cleaner.as_ref().and_then(|c| c.results.recv().ok()) {
                    Some(cleaned) => self.pad_cleaned(cleaned),
                    None => self.pad_cleaner_lost(),
                }
            } else if let Some(batch) = mode.cleaner.as_ref().and_then(|_| mode.pad.next_batch(true)) {
                self.pad_start(batch);
            } else {
                break;
            }
        }
        let Some(mode) = self.pad.as_mut() else { return };
        let text = mode.pad.take();
        self.quote_open = false;
        if !text.trim().is_empty() {
            let text = if self.blank_line_paragraphs { text } else { single_return_paragraphs(&text) };
            tracing::info!(chars = text.chars().count(), "sending the pad");
            self.emit(Event::PadSend { text });
        }
        self.pad_emit();
    }

    fn pad_start(&mut self, batch: Batch) {
        let (style, names) = (self.style.clone(), self.vocabulary.spellings());
        let Some(mode) = self.pad.as_mut() else { return };
        if !batch.raw.chars().any(char::is_alphanumeric) {
            // Only breaks or marks: nothing for the model to do.
            let raw = batch.raw.clone();
            mode.pad.apply(batch, &raw);
            return self.pad_emit();
        }
        let Some(cleaner) = mode.cleaner.as_ref() else { return };
        if cleaner.send((batch.context.clone(), batch.raw.clone(), style, names)) {
            mode.in_flight = Some(batch);
            self.pad_emit();
        } else {
            self.pad_cleaner_lost();
        }
    }

    /// The model panicked: what it was cleaning is still in the pad, raw.
    fn pad_cleaner_lost(&mut self) {
        let Some(mode) = self.pad.as_mut() else { return };
        mode.in_flight = None;
        if let Some(cleaner) = mode.cleaner.take() {
            self.cleaner_stop(cleaner);
        }
        self.pad_emit();
    }

    fn pad_cleaned(&mut self, (result, elapsed, report): Cleaned) {
        let Some(mode) = self.pad.as_mut() else { return };
        let Some(batch) = mode.in_flight.take() else { return };
        let raw = batch.raw.clone();
        let segments = batch.segments();
        let text = match result {
            Ok(text) => {
                let text = keep_leading_break(&raw, text);
                self.note_cleaned(segments, batch.context.clone(), &raw, &text, elapsed, report, true);
                text
            }
            Err(e) => {
                self.emit(Event::Error { stage: Stage::Cleanup, message: e });
                raw.clone()
            }
        };
        let Some(mode) = self.pad.as_ref() else { return };
        // The model may give back a capital after an open sentence, or drop
        // a special word's own spaces. After a list item it's a new sentence.
        let text = if mode.pad.held_before(batch.start).is_some() {
            self.vocabulary.space(&text)
        } else {
            self.join_on(&mode.pad.text_before(batch.start), &text)
        };
        let Some(mode) = self.pad.as_mut() else { return };
        let kept = mode.pad.apply(batch, &text);
        tracing::info!(ms = elapsed.as_millis(), chars = raw.chars().count(), kept, "pad cleaned");
        self.pad_emit();
    }

    fn pad_emit(&self) {
        let Some(mode) = self.pad.as_ref() else { return };
        let mut view = mode.pad.view(mode.cleaner.is_none());
        view.cleaning = mode.in_flight.is_some();
        self.emit(Event::Pad(view));
    }
}

/// The break a batch starts with, which a model may drop.
fn keep_leading_break(raw: &str, cleaned: String) -> String {
    let lead = &raw[..raw.len() - raw.trim_start_matches('\n').len()];
    if lead.is_empty() || cleaned.starts_with('\n') { cleaned } else { format!("{lead}{}", cleaned.trim_start()) }
}

