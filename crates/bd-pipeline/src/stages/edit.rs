//! Spoken edits of what was just typed into your app, as in the pad:
//! "bear, change Smith to Smythe", "bear, delete very", "bear, undo". The
//! last match in this passage's recent text is changed on the page
//! ([`super::rewrite`]); "bear, undo" takes the last edit back, or, with
//! none to take back, works like "scratch that".

use std::time::Duration;

use super::{Finisher, Typed};
use crate::compose::Held;
use crate::pad::edit_item;
use crate::{Event, PadAction};

/// Text typed longer ago than this isn't searched: the speaker means
/// something recent, and the cursor may have moved since.
const EDIT_WINDOW: Duration = Duration::from_secs(60);

/// An edit, to take back: the pieces from the one it changed on, before and
/// after it.
#[derive(Debug)]
pub(super) struct Edit {
    before: Pieces,
    after: Pieces,
}

/// Typed pieces, each with how it ended when it's a list item.
#[derive(Debug, Clone)]
struct Pieces {
    typed: Vec<Typed>,
    held: Vec<Option<Held>>,
}

impl Finisher {
    /// One of the pad's commands, said while typing into your app.
    pub(super) fn edit_typed(&mut self, action: PadAction) {
        match action {
            PadAction::Change { from, to } => self.change_typed(&from, &to),
            PadAction::Delete(words) => self.change_typed(&words, ""),
            PadAction::Undo => self.undo_edit(),
            // Not taken from the text outside the pad.
            PadAction::Send | PadAction::Clear | PadAction::List(_) | PadAction::Case(_) => {}
        }
    }

    fn change_typed(&mut self, from: &str, to: &str) {
        for j in (0..self.typed.len()).rev() {
            if self.typed[j].at.elapsed() > EDIT_WINDOW {
                break;
            }
            let before = Pieces { typed: self.typed[j..].to_vec(), held: self.held_in(j) };
            let mut after = before.clone();
            let start = self.composer.context().len().checked_sub(before.typed.iter().map(|t| t.text.len()).sum());
            let marks_before = start.and_then(|at| self.composer.held_at(at)).map_or("", |h| h.marks.as_str());
            if !edit_item(&mut after.typed[0].text, &mut after.held[0], marks_before, from, to) {
                continue;
            }
            if let Err(why) = self.retype_pieces(&before, &after) {
                tracing::info!(why, "voice edit not made");
                return self.emit(Event::PadNotFound { words: from.to_string() });
            }
            self.edits.push(Edit { before, after });
            return;
        }
        self.emit(Event::PadNotFound { words: from.to_string() });
    }

    /// How each of the typed pieces from `j` on ended, for the list items.
    fn held_in(&self, j: usize) -> Vec<Option<Held>> {
        let mut end = self.composer.context().len();
        let mut held: Vec<_> = self.typed[j..]
            .iter()
            .rev()
            .map(|t| {
                let of = self.composer.held_at(end).cloned();
                end = end.saturating_sub(t.text.len());
                of
            })
            .collect();
        held.reverse();
        held
    }

    fn undo_edit(&mut self) {
        if let Some(edit) = self.edits.pop() {
            match self.retype_pieces(&edit.after, &edit.before) {
                Ok(()) => return,
                Err(why) => tracing::info!(why, "can't undo the voice edit; scratching instead"),
            }
        }
        // Handled in order, everything said before it is on the page: the
        // last of that goes, as "scratch that" would take it.
        let Some(last) = self.typed.pop() else { return self.emit(Event::ScratchTooLate) };
        self.tidy_void(&[last.id]);
        self.quote_open = last.quote_before;
        self.erase_typed(last);
    }

    /// Replaces the last typed pieces, `old` (which must be what's there),
    /// with `new`, on the page and in [`Finisher::typed`].
    fn retype_pieces(&mut self, old: &Pieces, new: &Pieces) -> Result<(), &'static str> {
        let (old, held, new) = (&old.typed, &new.held, &new.typed);
        let k = self.typed.len().checked_sub(old.len()).ok_or("typed since")?;
        if self.typed[k..] != old[..] {
            return Err("typed since");
        }
        let finished: String = old.iter().map(|t| t.text.as_str()).collect();
        let tail = self.composer.context();
        if !tail.ends_with(&finished) {
            return Err("not what was typed");
        }
        let cut = tail.len() - finished.len();
        let new_rest: String = new.iter().map(|t| t.text.as_str()).collect();
        let id = new.first().or(old.first()).map_or(0, |t| t.id);
        self.rewrite_from(cut, &new_rest, id, &new_rest, None)?;
        let ids: Vec<u64> = old.iter().map(|t| t.id).collect();
        self.tidy_void(&ids);
        self.typed.splice(k.., new.iter().cloned());
        self.composer.hold_pieces(new.iter().map(|t| t.text.len()).zip(held.iter().cloned()).collect());
        Ok(())
    }
}
