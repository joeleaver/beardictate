//! How an utterance is to be typed, settled at its first word and kept
//! until its end.
//!
//! An utterance's words come to the finisher twice, as they're spoken and
//! when it ends, with others' in between. Were the settings, the passage or
//! an open quotation read each time, the two could differ (list mode
//! switched off by what was said next, the first item taken for a later
//! one), and the page would be taken back and typed again for nothing the
//! speaker did (a tester, 2026-12: "it is backing up and deleting things").

use std::time::Instant;

use super::{Finisher, Item};
use crate::{CaseMode, Hands};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Manner {
    /// See [`crate::PipelineConfig::list_mode`].
    pub list: bool,
    /// The first thing said since the list was started: it starts an item,
    /// whatever is on the line before it.
    pub first: bool,
    /// See [`crate::PipelineConfig::case_mode`].
    pub case: CaseMode,
    /// Whether a commanded quotation is open before it.
    pub quote_open: bool,
    /// What the user's hands did since the utterance before it.
    pub hands: Hands,
}

impl Manner {
    /// Typed as it is, not tidied: the model would put back the capitals
    /// and periods these leave off.
    pub fn as_said(self) -> bool {
        self.list || self.case != CaseMode::Normal
    }

    /// Typed without a space after it: what's said next brings its own, and
    /// a list item or a heading ends where its last word does.
    pub fn bare(self) -> bool {
        self.list || self.case == CaseMode::Title
    }
}

impl Finisher {
    /// The manner of utterance `id`, one of whose words just came in:
    /// settled the first time it's asked, after starting a new passage if
    /// the user has moved on.
    pub(super) fn manner(&mut self, id: u64) -> Manner {
        if let Some((of, manner)) = self.manner
            && of == id
        {
            return manner;
        }
        let hands = self.new_passage_if_moved_on();
        let manner = self.manner_now(hands);
        self.manner = Some((id, manner));
        manner
    }

    /// The manner of something beginning now.
    pub(super) fn manner_now(&self, hands: Hands) -> Manner {
        Manner { list: self.list_mode, first: self.list_starts, case: self.case_mode, quote_open: self.quote_open, hands }
    }

    /// Starts a new passage before this utterance if the speaker paused a
    /// long time since the last one, or is dictating into another app or, by
    /// hand, on another line: what's in the context then belongs somewhere
    /// else. Says what their hands did.
    fn new_passage_if_moved_on(&mut self) -> Hands {
        if self.pad.is_some() {
            // The pad's text is all ours, and nobody types in it.
            return Hands::Still;
        }
        let paused = self.last_segment_at.is_some_and(|t| t.elapsed() >= self.passage_gap);
        let app = self.focus.as_mut().and_then(|probe| probe());
        let moved = matches!((&self.last_focus, &app), (Some(a), Some(b)) if a != b);
        if app.is_some() {
            self.last_focus = app;
        }
        // Asked every time, to forget what they did before.
        let hands = self.by_hand.as_mut().map_or(Hands::Unknown, |probe| probe());
        // Only after a list item or a title is there no space on the page,
        // so that it matters whether what comes next is on the same line. With
        // no telling, what's said after a long silence, or in a dictation
        // begun anew, is taken to be somewhere else.
        let elsewhere = self.ends_bare && (moved || hands == Hands::Moved || (hands == Hands::Unknown && (paused || self.begun_anew)));
        self.begun_anew = false;
        if elsewhere || ((paused || moved) && self.passage_has_text) {
            tracing::info!(paused, moved, ?hands, "new passage");
            self.passage_starts();
            self.ends_bare &= !(elsewhere || moved);
            self.queue.push_back(Item::NewPassage { elsewhere: elsewhere || moved });
        }
        hands
    }

    /// Forgets what was taken in of the passage before.
    pub(super) fn passage_starts(&mut self) {
        self.quote_open = false;
        self.passage_has_text = false;
    }

    /// Something was heard to its end: [`Finisher::new_passage_if_moved_on`]
    /// counts the speaker's silence from here.
    pub(super) fn heard_now(&mut self) {
        self.last_segment_at = Some(Instant::now());
    }
}
