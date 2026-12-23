//! What the finisher takes in from the recognizer: transcripts, through the
//! voice wake gate, the vocabulary and the command pass, into the queue;
//! control messages; and new settings.

use std::time::{Duration, Instant};

use bd_commands::CommandPass;
use crossbeam_channel::Receiver;

use super::gate::Step;
use super::placing::Ending;
use super::{Finisher, Heard, Item, Pending, list};
use crate::compose::Held;
use crate::{Hands, PadAction, PipelineConfig};

impl Finisher {
    pub(super) fn take_in_ready(&mut self, input: &Receiver<Heard>) {
        while let Ok(heard) = input.try_recv() {
            self.take_in(heard);
        }
    }

    pub(super) fn take_in(&mut self, heard: Heard) {
        if let Heard::Text { id, .. } = &heard
            && self.speaking == Some(*id)
        {
            self.speaking = None;
        }
        let (id, text, pause, ending) = match heard {
            Heard::Text { id, text, pause, ending } => (id, text, pause, ending),
            Heard::EndSession => return self.queue.push_back(Item::EndSession),
            Heard::Reconfigure(config) => return self.reconfigure(*config),
            Heard::Partial { id, text, settled } => {
                self.speaking = (!text.is_empty()).then_some(id);
                // Asleep, nothing of it is shown: told now, in order with
                // the switches, as its finished text will be, not when it's
                // typed (a wake or sleep taken in since doesn't change it).
                if self.gate.awake() && !self.testing {
                    // Not speech after all: nothing to settle it for.
                    let manner = if text.is_empty() { self.manner_now(Hands::Still) } else { self.manner(id) };
                    // Typed a sentence at a time, that's all it says.
                    if !self.types_live() && self.pad.is_none() {
                        return;
                    }
                    self.queue.push_back(Item::Partial(id, text, settled, manner));
                }
                return;
            }
            Heard::Pad(action) => return self.pad_action(action),
            Heard::Awake(awake) => {
                let step = self.gate.tell(awake);
                return self.follow(step, 0, None, Ending::Alone);
            }
            Heard::Testing(testing) => {
                if testing && !self.testing {
                    self.queue.push_back(Item::Test);
                }
                self.testing = testing;
                return;
            }
            Heard::NewPassage => {
                self.passage_starts();
                self.begun_anew = true;
                return self.queue.push_back(Item::NewPassage { elsewhere: false });
            }
        };
        let words = text.split_whitespace().count();
        let mut step = self.gate.pass(text);
        let kept = step.pass.as_deref().map_or(0, |t| t.split_whitespace().count());
        if kept < words {
            tracing::info!(segment = id, words, kept, woke = step.woke, sleeps = step.sleep_after, "voice wake kept only part");
        }
        if self.testing {
            // It wakes or sleeps, and that's all: no text, no command.
            if let Some(text) = step.pass.take().filter(|t| !t.is_empty()) {
                self.emit(crate::Event::Tested { id, text });
            }
        }
        self.follow(step, id, pause, ending);
    }

    /// Carries out what the voice wake gate decided.
    fn follow(&mut self, step: Step, id: u64, pause: Option<Duration>, ending: Ending) {
        if step.woke {
            if step.fresh {
                self.take_in(Heard::NewPassage);
            }
            self.queue.push_back(Item::Wake);
        }
        if let Some(text) = step.pass {
            self.take_in_text(id, text, pause, ending);
        }
        if step.stayed_asleep {
            self.queue.push_back(Item::StayedAsleep);
        }
        if step.sleep_after {
            self.queue.push_back(Item::Sleep);
        }
    }

    fn take_in_text(&mut self, id: u64, heard: String, pause: Option<Duration>, ending: Ending) {
        let mut manner = self.manner(id);
        self.heard_now();
        let text = self.own_words(&heard);
        let (text, pad_action) = self.pad_command(text);
        let mut out = self.pass.apply(&text, manner.quote_open);
        let scratches = out.scratch_previous();
        if scratches > 0 {
            let mut restored = None;
            for _ in 0..scratches {
                match self.drop_latest() {
                    Some(quote_before) => restored = Some(quote_before),
                    None => {
                        self.emit(crate::Event::ScratchTooLate);
                        break;
                    }
                }
            }
            if let Some(quote) = restored {
                self.quote_open = quote;
                manner.quote_open = quote;
                manner.first = self.list_starts;
                out = self.pass.apply(&text, quote);
                // What's last on the page now may be either.
                self.ends_bare = true;
            }
        }
        let quote_before = manner.quote_open;
        self.quote_open = out.quote_open;
        self.note_commanded(id, &heard, &text, &out, pad_action.as_ref());
        let mut held = None;
        if out.has_words() {
            let cased = manner.case != crate::CaseMode::Normal;
            if cased {
                out.text = self.in_case(&out.text, manner.case, &out.actions);
            }
            if manner.list {
                let (item, marks) = list::item(&out.text, &out.actions, cased, &self.vocabulary.spellings());
                out.text = item;
                held = Some(Held { marks, closed: ending != Ending::WentOn, lead: String::new() });
                if self.list_starts {
                    self.first_item = Some(id);
                }
                self.list_starts = false;
            }
        }
        let long_pause = !manner.as_said() && matches!((pause, self.pause_paragraph), (Some(p), Some(min)) if p >= min);
        if long_pause && self.passage_has_text && !out.text.starts_with('\n') && out.has_words() {
            out.text.insert_str(0, "\n\n");
        }
        if out.has_words() {
            self.passage_has_text = true;
        }
        if !out.text.is_empty() {
            self.ends_bare = manner.bare() && !out.text.ends_with('\n');
        }
        // Live text may be on the page already: an utterance that comes to
        // nothing still has to take it back.
        let typed_live = self.types_live();
        if !out.text.is_empty() || typed_live {
            if self.pad.is_some() {
                self.pad_push(id, out.text, manner, held);
            } else {
                self.queue.push_back(Item::Segment(Pending { id, quote_before, out, ready: Instant::now(), manner, held }));
            }
        }
        match pad_action {
            Some(PadAction::List(on)) => self.set_list(on),
            Some(PadAction::Case(mode)) => self.set_case(mode),
            Some(action) if self.pad.is_some() => self.pad_action(action),
            // In order, after what was said before it.
            Some(action) => self.queue.push_back(Item::Edit(action)),
            None => {}
        }
    }

    /// Segments already taken in keep the settings they were read with.
    pub(super) fn reconfigure(&mut self, config: PipelineConfig) {
        self.vocabulary = config.vocabulary;
        self.pass = CommandPass::new(config.commands, config.style.clone());
        self.style = config.style;
        self.pause_paragraph = config.pause_paragraph;
        self.sentence_hold = config.sentence_hold;
        self.sentence_hold_speaking = config.sentence_hold_speaking;
        self.live_typing = config.live_typing;
        self.switch_list(config.list_mode);
        self.case_mode = config.case_mode;
        if !(self.live && self.live_typing && !config.pad) {
            self.tidy_stop();
        }
        self.context_window = config.context_window;
        self.cleanup_context_chars = config.cleanup_context_chars;
        self.passage_gap = config.passage_gap;
        self.blank_line_paragraphs = config.blank_line_paragraphs;
        self.gate.configure(config.voice_wake);
        self.set_pad(config.pad);
    }
}
