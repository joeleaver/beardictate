//! Commas and periods at the end of a quotation, put where
//! [`PunctuationPlacement`] says, whichever model tidied the text.
//!
//! **Inside:** a comma or period right after a closing mark moves inside it,
//! past nested closing marks too. It never doubles up: a period after a
//! quotation that already ends in `.`, `?`, `!` or `…` goes, and of a comma
//! and a period the outer one wins (an abbreviation keeps its period and
//! gets the comma as well). A comma after `?`, `!`, `…` or a dash stays
//! outside: `“Who?”, “What?”` needs it.
//!
//! **Logical:** a comma or period moves out only from what is plainly a
//! quoted fragment ([`fragment`]): she called it “the end”. All else stays
//! as the model wrote it, dialog above all.
//!
//! Marks the author spoke are treated the same: by now they can't all be
//! told from the recognizer's.

mod fragment;
mod marks;
#[cfg(test)]
mod tests;

use bd_core::PunctuationPlacement;

use marks::{Glyph, Role};

/// `text`, a tidied segment that follows `context`, with its commas and
/// periods placed. `names` are the special words, whose own marks are left
/// alone. Only `text` changes, so a comma that starts it stays there even if
/// `context` ends in a closing mark.
pub(crate) fn place(context: &str, text: &str, placement: PunctuationPlacement, names: &[String]) -> String {
    if !text.contains([',', '.']) || !text.contains(marks::is_closing) {
        return text.to_string();
    }
    let (mut glyphs, start) = marks::read(context, text, names);
    match placement {
        PunctuationPlacement::Inside => move_in(&mut glyphs, start),
        PunctuationPlacement::Logical => move_out(&mut glyphs, start),
    }
    glyphs[start..].iter().map(|g| g.c).collect()
}

/// Whether a comma said after a quotation goes inside its `closing` marks,
/// when what's quoted, at the end of `before`, ends in an abbreviation's own
/// period and so has no mark whose place it could take. `after` is what was
/// said after the comma.
pub fn comma_goes_inside(before: &str, closing: &str, after: &str, placement: PunctuationPlacement) -> bool {
    !place(before, &format!(",{closing}{after}"), placement, &[]).starts_with(closing)
}

/// Moves commas and periods inside; only from `start` on.
fn move_in(glyphs: &mut Vec<Glyph>, start: usize) {
    let mut i = start;
    while i < glyphs.len() {
        let mark = glyphs[i];
        let mut first = i;
        while first > start && glyphs[first - 1].is_close() {
            first -= 1;
        }
        // An outer mark, not a decimal point, an ellipsis or part of a run.
        let ends = glyphs.get(i + 1).is_none_or(|n| !n.c.is_alphanumeric() && !",.;:!?\u{2026}".contains(n.c));
        // A quotation of just a mark (“.”) is about that mark.
        let only_a_mark = first >= 2 && glyphs[first - 2].role == Role::Open && !glyphs[first - 1].c.is_alphanumeric();
        if first == i || first == 0 || !mark.is_stop() || !ends || only_a_mark {
            i += 1;
            continue;
        }
        let last = glyphs[first - 1];
        let replace = match (last.c, mark.c) {
            ('.' | '?' | '!' | '\u{2026}', '.') | (',', ',') => {
                glyphs.remove(i);
                continue;
            }
            (',', '.') => true,
            ('.', _) if first >= 2 && glyphs[first - 2].c == '.' => false,
            ('.', _) if last.own || marks::ends_in_abbreviation(&glyphs[..first]) => {
                move_mark(glyphs, i, first);
                false
            }
            ('.', _) => true,
            (c, _) => {
                let word = c.is_alphanumeric() || !(c.is_whitespace() || last.role != Role::Plain || "?!\u{2026};:-\u{2013}\u{2014}([{".contains(c));
                if word {
                    move_mark(glyphs, i, first);
                }
                false
            }
        };
        if replace && first > start && !last.own {
            glyphs[first - 1].c = mark.c;
            glyphs.remove(i);
            // It may itself follow a closing mark.
            i = first - 1;
        } else {
            i += 1;
        }
    }
}

fn move_mark(glyphs: &mut [Glyph], from: usize, to: usize) {
    glyphs[to..=from].rotate_right(1);
}

/// Moves commas and periods out of fragments; only from `start` on.
fn move_out(glyphs: &mut [Glyph], start: usize) {
    for i in start..glyphs.len().saturating_sub(1) {
        let Role::Close(Some(open)) = glyphs[i + 1].role else { continue };
        // Nothing else may follow the closing mark.
        let ends = glyphs.get(i + 2).is_none_or(|n| n.c.is_whitespace() || n.is_close() || ")]}".contains(n.c));
        if glyphs[i].is_stop() && ends && fragment::is_fragment(glyphs, open, i) {
            // The next step looks at it again, for a mark around this one.
            glyphs.swap(i, i + 1);
        }
    }
}
