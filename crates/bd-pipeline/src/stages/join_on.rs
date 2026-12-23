//! A piece's last touches before it's joined to what's been typed: it reads
//! on from an open sentence in lower case ([`crate::sentence`]), and the
//! special words in it get their own spaces back ([`bd_vocab::Vocabulary::space`]).

use super::Finisher;

impl Finisher {
    /// `text` as it should be joined after `before` (the passage typed so
    /// far).
    pub(super) fn join_on(&self, before: &str, text: &str) -> String {
        self.vocabulary.space(&crate::sentence::read_on(before, text, &self.vocabulary.spellings()))
    }

    /// The text of `next`, a segment joined to the unfinished sentence
    /// `before` before cleanup: read on in lower case, unless the cleanup
    /// model, seeing the sentence whole, is to say ("and said, Oh no" may be
    /// a line to quote).
    pub(super) fn held_on(&self, before: &str, next: &super::Pending) -> String {
        if self.cleanup.is_some() {
            return next.out.text.clone();
        }
        crate::sentence::read_on(before, &next.out.text, &self.vocabulary.spellings())
    }
}
