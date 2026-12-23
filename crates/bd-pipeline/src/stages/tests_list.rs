//! List mode (and titles) on the page, for every way words come in: typed
//! as they're spoken (Nemotron), typed at each pause (Nano) or a sentence at
//! a time; taken care of as they come, or late and all together. The page
//! must be the same, and nothing on it ever taken back.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bd_core::{BoxError, Cleanup, CleanupRequest};
use crossbeam_channel::{Receiver, unbounded};

use super::placing::Ending;
use super::{Finisher, Heard};
use crate::{CaseMode, Event, Hands, PadAction, PipelineConfig};

enum Do {
    /// Says it, then stops for so long that the sentence is ended there.
    Say(&'static str),
    /// Says it and goes on with the next.
    SayOn(&'static str),
    /// Presses Enter.
    Enter,
    /// Does something on an empty line that may have moved the cursor.
    Fiddle,
    /// The app starts a new passage.
    Anew,
    /// Says nothing for longer than the passage gap.
    Wait,
}
use Do::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// Each word as it's spoken.
    Words,
    /// All of it at the pause.
    AtPause,
    /// Only the finished sentence.
    Finished,
}

/// Puts back the capital and the period, as the real model does.
struct Tidier;

impl Cleanup for Tidier {
    fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
        let raw = request.raw.trim_matches(' ');
        let (first, rest) = raw.split_at(raw.chars().next().map_or(0, char::len_utf8));
        let stop = if raw.ends_with(['.', '?', '!', ',']) { "" } else { "." };
        Ok(format!("{}{rest}{stop}", first.to_uppercase()))
    }
}

struct Page {
    f: Finisher,
    events: Receiver<Event>,
    text: String,
    taken_back: Vec<String>,
}

impl Page {
    fn handle_all(&mut self) {
        let (_none, input) = unbounded();
        while let Some(item) = self.f.pop_sentence() {
            self.f.handle(item, &input);
        }
        for event in self.events.try_iter() {
            match event {
                Event::Text { take_back, text, .. } => {
                    (0..take_back).for_each(|_| _ = self.text.pop());
                    self.text.push_str(&text);
                }
                Event::Erase { text, scratch, .. } => {
                    text.chars().for_each(|_| _ = self.text.pop());
                    if !scratch {
                        self.taken_back.push(text);
                    }
                }
                _ => {}
            }
        }
    }
}

/// The page after `steps`. `known`: the platform can tell what hands do.
fn typed(config: &PipelineConfig, known: bool, way: Way, late: bool, steps: &[Do]) -> String {
    let (tx, events) = unbounded();
    let hands = Arc::new(Mutex::new(Hands::Still));
    let probe = hands.clone();
    let config = PipelineConfig { live_typing: way != Way::Finished, ..config.clone() };
    let gap = config.passage_gap;
    let by_hand: Option<crate::HandsProbe> = known.then(|| Box::new(move || std::mem::replace(&mut *probe.lock().unwrap(), Hands::Still)) as _);
    let f = Finisher::new(Some(Box::new(Tidier)), config, tx, true, None, by_hand);
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    for (id, step) in steps.iter().enumerate() {
        let id = id as u64;
        if !matches!(step, Say(_) | SayOn(_)) {
            // They see what they've said first.
            page.handle_all();
        }
        match step {
            Say(text) | SayOn(text) => {
                let ending = if matches!(step, Say(_)) { Ending::Closed } else { Ending::WentOn };
                let words: Vec<&str> = text.split(' ').collect();
                let mut heard = Vec::new();
                if way == Way::Words {
                    heard.extend((1..=words.len()).map(|n| Heard::Partial { id, text: words[..n].join(" "), settled: false }));
                }
                heard.push(Heard::Partial { id, text: text.to_string(), settled: true });
                heard.push(Heard::Text { id, text: text.to_string(), pause: None, ending });
                for heard in heard {
                    page.f.take_in(heard);
                    if !late {
                        page.handle_all();
                    }
                }
            }
            Enter => {
                page.text.push('\n');
                *hands.lock().unwrap() = Hands::Moved;
            }
            Fiddle => {
                page.text.push('\n');
                *hands.lock().unwrap() = Hands::Unknown;
            }
            Anew => page.f.take_in(Heard::NewPassage),
            Wait => page.f.last_segment_at = page.f.last_segment_at.and_then(|t| t.checked_sub(gap + Duration::from_secs(1))),
        }
    }
    page.handle_all();
    // The model's answers: they change nothing here.
    page.f.tidy_flush();
    page.handle_all();
    assert!(page.taken_back.is_empty(), "taken back in {way:?}, late {late}: {:?} from {:?}", page.taken_back, page.text);
    page.text
}

#[track_caller]
fn check(config: &PipelineConfig, known: bool, steps: &[Do], want: &str) {
    for way in [Way::Words, Way::AtPause, Way::Finished] {
        for late in [false, true] {
            assert_eq!(typed(config, known, way, late, steps), want, "{way:?}, late {late}, hands known {known}");
        }
    }
}

fn list() -> PipelineConfig {
    let mut config = PipelineConfig { list_mode: true, ..PipelineConfig::default() };
    config.commands.literal_punctuation = true;
    config
}

fn with_names(names: &str) -> PipelineConfig {
    PipelineConfig { vocabulary: bd_vocab::Vocabulary::parse(names).unwrap(), ..list() }
}

#[test]
fn an_item_has_no_new_line_space_period_or_capital() {
    for known in [true, false] {
        check(&list(), known, &[Say("Eggs.")], "eggs");
        check(&list(), known, &[Say("Milk and bread.")], "milk and bread");
    }
}

#[test]
fn enter_starts_an_item_with_no_space_before_it() {
    check(&list(), true, &[Say("Eggs."), Enter, Say("Milk."), Enter, Say("Sarah's bread.")], "eggs\nmilk\nSarah's bread");
}

#[test]
fn a_new_line_said_starts_an_item() {
    for known in [true, false] {
        check(&list(), known, &[Say("Eggs."), Say("New line. Milk."), Say("New line."), Say("Bread.")], "eggs\nmilk\nbread");
        check(&list(), known, &[SayOn("Eggs. New line. Milk."), Say("New paragraph. Bread.")], "eggs\nmilk\n\nbread");
    }
}

#[test]
fn a_later_sentence_in_an_item_starts_with_a_capital() {
    check(&list(), true, &[Say("Call Sarah. The number is on the fridge."), Say("She knows.")], "call Sarah. The number is on the fridge. She knows");
    check(&list(), false, &[SayOn("Call the vet."), Say("They know.")], "call the vet. They know");
}

#[test]
fn a_pause_never_runs_words_together() {
    for known in [true, false] {
        check(&list(), known, &[SayOn("A tin of"), Say("Red tomatoes.")], "a tin of red tomatoes");
    }
    // Nobody can tell whether they pressed Enter: a space, but no period.
    check(&list(), false, &[Say("Apple."), Say("Banana.")], "apple banana");
    check(&list(), true, &[Say("Apple."), Wait, Say("Banana.")], "apple banana");
    check(&list(), true, &[Say("Apple."), Anew, Say("Banana.")], "apple banana");
    check(&list(), true, &[Say("Apple."), Wait, Enter, Say("Banana.")], "apple\nbanana");
}

#[test]
fn a_dictation_begun_somewhere_else_starts_without_a_space() {
    for known in [true, false] {
        for later in [|| Anew, || Wait] {
            check(&list(), known, &[Say("Eggs."), Fiddle, later(), Say("Milk.")], "eggs\nmilk");
        }
    }
}

#[test]
fn with_no_telling_where_it_is_the_words_only_stay_apart() {
    check(&list(), true, &[Say("Eggs."), Fiddle, Say("Milk is off."), Say("Bread.")], "eggs\n milk is off. Bread");
}

#[test]
fn a_mode_switched_in_the_middle_of_an_utterance_waits_for_the_next() {
    for late in [false, true] {
        let (tx, events) = unbounded();
        let f = Finisher::new(None, list(), tx, true, None, None);
        let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
        let whole = || "Milk and bread.".to_string();
        for heard in [
            Heard::Partial { id: 1, text: whole(), settled: false },
            Heard::Reconfigure(Box::new(PipelineConfig { list_mode: false, ..list() })),
            Heard::Partial { id: 1, text: whole(), settled: true },
            Heard::Text { id: 1, text: whole(), pause: None, ending: Ending::WentOn },
            Heard::Text { id: 2, text: "That was all.".into(), pause: None, ending: Ending::Closed },
        ] {
            page.f.take_in(heard);
            if !late {
                page.handle_all();
            }
        }
        page.handle_all();
        assert_eq!((page.text.as_str(), page.taken_back.len()), ("milk and bread. That was all. ", 0), "late {late}");
    }
}

#[test]
fn a_sentence_typed_once_is_said_in_the_mode_it_began_in() {
    let (tx, events) = unbounded();
    let config = PipelineConfig { live_typing: false, ..list() };
    let f = Finisher::new(None, config.clone(), tx, true, None, None);
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    page.f.take_in(Heard::Partial { id: 1, text: "Milk and".into(), settled: false });
    page.f.take_in(Heard::Reconfigure(Box::new(PipelineConfig { list_mode: false, ..config })));
    page.f.take_in(Heard::Text { id: 1, text: "Milk and bread.".into(), pause: None, ending: Ending::Closed });
    page.handle_all();
    assert_eq!(page.text, "milk and bread");
}

#[test]
fn the_model_reads_the_item_before_with_its_mark() {
    struct Reads(Arc<Mutex<Vec<String>>>);
    impl Cleanup for Reads {
        fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
            self.0.lock().unwrap().push(request.context.to_string());
            Ok(request.raw.to_string())
        }
    }
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let (tx, events) = unbounded();
    // Hands unknown: the item isn't given its mark on the page.
    let f = Finisher::new(Some(Box::new(Reads(contexts.clone()))), PipelineConfig { live_typing: true, ..list() }, tx, true, None, None);
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    for (id, text) in ["Eggs.", "Bear, end the list.", "That was all."].into_iter().enumerate() {
        page.f.take_in(Heard::Text { id: id as u64, text: text.into(), pause: None, ending: Ending::Closed });
        page.handle_all();
    }
    page.f.tidy_flush();
    page.handle_all();
    assert_eq!(page.text, "eggs That was all. ");
    assert_eq!(*contexts.lock().unwrap(), ["eggs."]);
}

#[test]
fn a_mark_said_takes_the_place_of_the_one_left_off() {
    check(&list(), true, &[Say("Call the vet."), Say("Question mark."), Say("Today.")], "call the vet? Today");
    check(&list(), true, &[Say("Call the vet, question mark.")], "call the vet?");
}

#[test]
fn names_keep_their_capitals() {
    check(&list(), true, &[Say("Monday with Sarah.")], "Monday with Sarah");
    let names = with_names("Ysolde\nPort Varrow\nThe Hollow");
    check(&names, true, &[Say("Ysolde's book.")], "Ysolde's book");
    check(&names, true, &[Say("Varrow maps.")], "Varrow maps");
    check(&names, true, &[Say("The Hollow again.")], "The Hollow again");
    check(&names, true, &[Say("The eggs.")], "the eggs");
}

#[test]
fn a_list_started_and_ended_by_voice_is_only_what_was_said_between() {
    let config = PipelineConfig { list_mode: false, ..list() };
    let steps = [Say("We need things."), Say("Bear, start a list."), Say("Eggs."), Say("Bear, end the list."), Say("That was all of it.")];
    // Ended on the same line, the last item gets its period after all.
    check(&config, true, &steps, "We need things. eggs. That was all of it. ");
    let steps = [Say("Bear, start a list."), Say("Eggs."), Say("Bear, end the list."), Enter, Say("That was all of it.")];
    check(&config, true, &steps, "eggs\nThat was all of it. ");
    check(&config, false, &steps, "eggs\n That was all of it. ");
    // The item had no mark to give back.
    let steps = [Say("Bear, start a list."), SayOn("Eggs"), SayOn("Bear, end the list."), Say("That was all of it.")];
    check(&config, true, &steps, "eggs That was all of it. ");
    let steps = [Say("Bear, start a list."), Say("Eggs."), Say("Bear, end the list."), Say("New paragraph. That was all.")];
    check(&config, true, &steps, "eggs\n\nThat was all. ");
}

#[test]
fn scratch_that_takes_an_item_and_leaves_the_one_before_as_it_was() {
    check(&list(), true, &[Say("Call Sarah."), Say("The milk is off."), Say("Scratch that."), Say("She knows.")], "call Sarah. She knows");
    check(&list(), true, &[Say("Eggs."), Say("Milk."), Say("Scratch that."), Enter, Say("Bread.")], "eggs\nbread");
}

#[test]
fn the_first_item_scratched_makes_the_next_the_first() {
    let config = PipelineConfig { list_mode: false, ..list() };
    let steps = [Say("We need things."), Say("Bear, start a list."), Say("Eggs."), Say("Scratch that."), Say("Milk."), Say("It keeps.")];
    check(&config, true, &steps, "We need things. milk. It keeps");
    let steps = [Say("We need things."), Say("Bear, start a list."), Say("Eggs."), Say("Scratch that. Milk.")];
    check(&config, true, &steps, "We need things. milk");
    // Late, the first "scratch that" is still waiting when the second comes.
    let steps = [Say("We need things."), Say("Bear, start a list."), Say("Eggs."), Say("Milk."), Say("Scratch that."), Say("Scratch that."), Say("Bread."), Say("It keeps.")];
    check(&config, true, &steps, "We need things. bread. It keeps");
    let steps = [Say("We need things."), Say("Bear, start a list."), Say("Eggs."), Say("Bear, undo."), Say("Milk.")];
    for way in [Way::Words, Way::AtPause, Way::Finished] {
        assert_eq!(typed(&config, true, way, false, &steps), "We need things. milk", "{way:?}");
    }
}

/// Takes in utterance `id`, finished: `text`.
fn say(f: &mut Finisher, id: u64, text: &str) {
    f.take_in(Heard::Text { id, text: text.into(), pause: None, ending: Ending::Closed });
}

#[test]
fn a_scratch_heard_while_another_is_carried_out_takes_the_first_item() {
    let (tx, events) = unbounded();
    let f = Finisher::new(None, PipelineConfig { list_mode: false, ..list() }, tx, true, None, Some(Box::new(|| Hands::Still)));
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    for (id, text) in ["We need things.", "Bear, start a list.", "Eggs.", "Milk."].into_iter().enumerate() {
        say(&mut page.f, id as u64, text);
        page.handle_all();
    }
    say(&mut page.f, 4, "Scratch that.");
    let (more, input) = unbounded();
    more.send(Heard::Text { id: 5, text: "Scratch that.".into(), pause: None, ending: Ending::Closed }).unwrap();
    let item = page.f.pop_sentence().unwrap();
    page.f.handle(item, &input);
    say(&mut page.f, 6, "Bread.");
    page.handle_all();
    assert_eq!(page.text, "We need things. bread");
}

#[test]
fn the_first_item_scratched_as_the_list_is_switched_off_leaves_what_is_being_said_the_first() {
    let (tx, events) = unbounded();
    let off = PipelineConfig { list_mode: false, ..list() };
    let f = Finisher::new(None, off.clone(), tx, true, None, Some(Box::new(|| Hands::Still)));
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    for (id, text) in ["We need things.", "Bear, start a list.", "Eggs."].into_iter().enumerate() {
        say(&mut page.f, id as u64, text);
        page.handle_all();
    }
    page.f.take_in(Heard::Partial { id: 3, text: "Scratch that.".into(), settled: false });
    page.f.take_in(Heard::Reconfigure(Box::new(off)));
    say(&mut page.f, 3, "Scratch that. Milk.");
    page.handle_all();
    assert_eq!(page.text, "We need things. milk");
}

/// What the pad sends now.
fn sent(f: &mut Finisher, events: &Receiver<Event>) -> String {
    f.take_in(Heard::Pad(PadAction::Send));
    events.try_iter().find_map(|e| if let Event::PadSend { text } = e { Some(text) } else { None }).unwrap()
}

#[test]
fn the_first_item_undone_with_the_button_makes_what_is_being_said_the_first() {
    let (tx, events) = unbounded();
    let mut f = Finisher::new(None, PipelineConfig { pad: true, list_mode: false, ..list() }, tx, true, None, None);
    for (id, text) in ["We need things.", "Bear, start a list.", "Eggs."].into_iter().enumerate() {
        say(&mut f, id as u64, text);
    }
    f.take_in(Heard::Partial { id: 3, text: "Milk".into(), settled: false });
    f.take_in(Heard::Pad(PadAction::Undo));
    say(&mut f, 3, "Milk.");
    say(&mut f, 4, "It keeps.");
    assert_eq!(sent(&mut f, &events), "We need things. milk. It keeps");
}

/// The page after `said`, each handled as it comes. Not [`check`]: a voice
/// edit takes words back.
fn on_the_page(known: bool, said: &[&str]) -> String {
    let (tx, events) = unbounded();
    let by_hand: Option<crate::HandsProbe> = known.then(|| Box::new(|| Hands::Still) as _);
    let f = Finisher::new(None, PipelineConfig { live_typing: true, ..list() }, tx, true, None, by_hand);
    let mut page = Page { f, events, text: String::new(), taken_back: Vec::new() };
    for (id, text) in said.iter().enumerate() {
        say(&mut page.f, id as u64, text);
        page.handle_all();
    }
    page.text
}

/// What the pad sends after `said`.
fn in_the_pad(known: bool, said: &[&str]) -> String {
    let (tx, events) = unbounded();
    let by_hand: Option<crate::HandsProbe> = known.then(|| Box::new(|| Hands::Still) as _);
    let mut f = Finisher::new(None, PipelineConfig { pad: true, ..list() }, tx, true, None, by_hand);
    said.iter().enumerate().for_each(|(id, text)| say(&mut f, id as u64, text));
    sent(&mut f, &events)
}

#[test]
fn deleting_an_item_is_as_if_it_was_never_said() {
    const ENDS: [&str; 4] = [".", "?", "!", ""];
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let delete = ["Bear, delete eggs.", "Bear, delete milk.", "Bear, delete bread."];
    for (n, known) in (0..64).flat_map(|n| [(n, true), (n, false)]) {
        let items: Vec<String> = ["Eggs", "Milk", "Bread"].iter().zip([n % 4, n / 4 % 4, n / 16]).map(|(w, e)| format!("{w}{}", ENDS[e])).collect();
        let said = |also: &[&'static str], keep: usize| -> [String; 2] {
            let mut all = vec!["Is it open?"];
            all.extend(items[..keep].iter().map(String::as_str));
            all.extend(also);
            [on_the_page(known, &all), in_the_pad(known, &all)]
        };
        let ends: [&[&'static str]; 3] = [&[], &["They know."], &["Bear, end the list.", "They know."]];
        for end in ends {
            let with = |edits: &[&'static str]| said(&[edits, end].concat(), 3);
            // The last one, the last two, and all three in any order.
            assert_eq!(with(&[delete[2]]), said(end, 2), "{items:?} {end:?} hands known {known}");
            assert_eq!(with(&[delete[2], delete[1]]), said(end, 1), "{items:?} {end:?} hands known {known}");
            assert_eq!(with(&[delete[1], delete[2]]), said(end, 1), "{items:?} {end:?} hands known {known}");
            for order in ORDERS {
                assert_eq!(with(&order.map(|i| delete[i])), said(end, 0), "{items:?} {order:?} {end:?} hands known {known}");
            }
            // Any one, taken back.
            for one in delete {
                assert_eq!(with(&[one, "Bear, undo."]), said(end, 3), "{items:?} {one} {end:?} hands known {known}");
            }
        }
    }
}

#[test]
fn an_item_deleted_by_voice_leaves_nothing_behind() {
    for (said, want) in [
        (&["Eggs.", "Bear, delete eggs.", "Bear, end the list.", "That was all."][..], "That was all."),
        (&["Call the vet.", "Eggs.", "Bear, delete eggs.", "Bear, end the list.", "That was all."], "call the vet. That was all."),
        (&["Call the vet.", "Eggs.", "Bear, delete eggs.", "They know."], "call the vet. They know"),
        // Only its own: the item before has none again, unless it was said.
        (&["Call the vet.", "Eggs.", "Bear, delete eggs."], "call the vet"),
        (&["Is it open?", "Eggs.", "Bear, delete eggs.", "They know."], "is it open? They know"),
        (&["Call the vet.", "Question mark. Today.", "Bear, delete today."], "call the vet?"),
        (&["Call the vet.", "Question mark. Today.", "Bear, delete today.", "They know."], "call the vet? They know"),
        (&["Call the vet.", "Today question mark.", "Bear, delete today."], "call the vet?"),
        // Said, though it's the one that was left off.
        (&["Is it open?", "Question mark. Today.", "Bear, delete today."], "is it open?"),
        // One after the other, from either end.
        (&["Eggs.", "Milk.", "Bear, delete eggs.", "Bear, delete milk.", "Bread."], "bread"),
        (&["Is it open?", "Eggs.", "Milk.", "Bear, delete eggs.", "Bear, delete milk.", "They know."], "is it open? They know"),
        (&["Is it open?", "Eggs.", "Milk.", "Bear, delete milk.", "Bear, delete eggs.", "They know."], "is it open? They know"),
        (&["Is it open?", "Eggs.", "Milk.", "Bear, delete milk.", "Bear, delete eggs.", "Bear, undo.", "They know."], "is it open? Eggs. They know"),
        // Taken back, it's an item again.
        (&["Eggs.", "Bear, delete eggs.", "Bear, undo.", "It keeps."], "eggs. It keeps"),
        // Part of one, or one before the last.
        (&["Eggs and milk.", "Bear, delete milk.", "It keeps."], "eggs and. It keeps"),
        (&["Eggs.", "Milk.", "Bear, change eggs to bread.", "Scratch that.", "It keeps."], "bread. It keeps"),
    ] {
        assert_eq!(on_the_page(true, said).trim_end(), want, "{said:?}");
        if !said.contains(&"Scratch that.") {
            assert_eq!(in_the_pad(true, said), want, "in the pad: {said:?}");
        }
    }
    assert_eq!(on_the_page(false, &["Eggs.", "Bear, delete eggs.", "Bear, end the list.", "That was all."]), "That was all. ");
}

#[test]
fn a_list_in_the_pad_ends_as_it_was_said_whatever_shows_meanwhile() {
    for (said, want) in [
        (&["Eggs.", "Bear, end the list.", "Bear, send it."][..], "eggs"),
        (&["Eggs.", "Bear, end the list.", "New paragraph. That was all.", "Bear, send it."], "eggs\n\nThat was all."),
        (&["Eggs.", "Bear, end the list.", "That was all.", "Bear, send it."], "eggs. That was all."),
        (&["Eggs.", "Scratch that.", "Milk.", "It keeps.", "Bear, send it."], "milk. It keeps"),
        (&["Bear, end the list.", "We need things.", "Bear, start a list.", "Eggs.", "Scratch that.", "Milk.", "Bear, send it."], "We need things. milk"),
        // The first item is gone, but not scratched.
        (&["Eggs.", "Bear, send it.", "Milk.", "Oops.", "Scratch that.", "It keeps.", "Bear, send it."], "milk. It keeps"),
        (&["Eggs.", "Bear, clear the pad.", "Milk.", "Oops.", "Scratch that.", "It keeps.", "Bear, send it."], "milk. It keeps"),
    ] {
        let (tx, events) = unbounded();
        let mut f = Finisher::new(None, PipelineConfig { pad: true, ..list() }, tx, true, None, None);
        // Closed: a step carries out what's waiting and returns.
        let closed = unbounded().1;
        for (id, text) in said.iter().enumerate() {
            let (id, words) = (id as u64, text.split(' ').collect::<Vec<_>>());
            for n in 1..=words.len() {
                f.take_in(Heard::Partial { id, text: words[..n].join(" "), settled: false });
                f.pad_step(&closed);
            }
            f.take_in(Heard::Text { id, text: text.to_string(), pause: None, ending: Ending::Closed });
        }
        let sent = events.try_iter().filter_map(|e| if let Event::PadSend { text } = e { Some(text) } else { None }).last();
        assert_eq!(sent.as_deref(), Some(want));
    }
}

#[test]
fn a_title_ends_without_a_space() {
    let config = PipelineConfig { case_mode: CaseMode::Title, ..PipelineConfig::default() };
    for known in [true, false] {
        check(&config, known, &[Say("The house of bread.")], "The House of Bread");
        check(&config, known, &[SayOn("The house"), Say("Of bread.")], "The House Of Bread");
    }
    check(&config, true, &[Say("The house."), Enter, Say("The garden.")], "The House\nThe Garden");
}

#[test]
fn what_comes_after_a_long_silence_isnt_typed_twice() {
    // The live words knew nothing of the new passage the finished ones began.
    let config = PipelineConfig::default();
    check(&config, true, &[Say("Hello,"), Wait, Say("How are you?")], "Hello, How are you? ");
}
