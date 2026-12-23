//! A streaming recognizer, end to end: words typed as they're heard, or
//! shown in the pad.

use bd_core::{LiveAudio, StreamingAsr};

use super::*;
use crate::{CaseMode, Recognizer};

/// Each chunk is one utterance; its first sample picks the script line.
/// The utterance is handed out as a start, three more pieces and an end.
struct LiveChunks;

impl Segmenting for LiveChunks {
    fn accept(&mut self, _samples: &[f32]) -> Vec<AudioSegment> {
        Vec::new()
    }
    fn flush(&mut self) -> Vec<AudioSegment> {
        Vec::new()
    }
    fn cut(&mut self) -> Vec<AudioSegment> {
        Vec::new()
    }
    fn accept_live(&mut self, samples: &[f32]) -> Vec<LiveAudio> {
        let seg = AudioSegment { samples: samples.to_vec(), seq: 0, start_sample: 0 };
        let more = || LiveAudio::More(samples.to_vec());
        vec![LiveAudio::Start(samples.to_vec()), more(), more(), more(), LiveAudio::End(seg)]
    }
}

/// Script lines are the partials in order, then the final text.
struct Script {
    lines: Vec<Vec<&'static str>>,
    line: usize,
    fed: usize,
}

impl StreamingAsr for Script {
    fn start(&mut self) -> Result<(), BoxError> {
        self.fed = 0;
        Ok(())
    }
    fn feed(&mut self, samples: &[f32]) -> Result<Option<String>, BoxError> {
        self.line = samples[0] as usize;
        let partials = &self.lines[self.line];
        self.fed += 1;
        Ok(partials.get(self.fed - 1).filter(|_| self.fed < partials.len()).map(|s| s.to_string()))
    }
    fn finish(&mut self) -> Result<String, BoxError> {
        Ok(self.lines[self.line].last().unwrap().to_string())
    }
}

fn live_rig(lines: Vec<Vec<&'static str>>, config: PipelineConfig) -> Pipeline {
    live_rig_with(lines, config, None, None)
}

fn live_rig_with(
    lines: Vec<Vec<&'static str>>,
    config: PipelineConfig,
    cleanup: Option<Arc<Mutex<Vec<String>>>>,
    focus: Option<crate::FocusProbe>,
) -> Pipeline {
    live_rig_gated(lines, config, cleanup, focus, None)
}

/// With `gate`, the cleanup model says when it starts and waits to be let go.
fn live_rig_gated(
    lines: Vec<Vec<&'static str>>,
    config: PipelineConfig,
    cleanup: Option<Arc<Mutex<Vec<String>>>>,
    focus: Option<crate::FocusProbe>,
    gate: Option<(Sender<()>, Receiver<()>)>,
) -> Pipeline {
    let cleanup = cleanup.map(|contexts| Box::new(FakeCleanup { contexts, gate }) as Box<dyn Cleanup>);
    let parts = Parts {
        segmenter: Box::new(LiveChunks),
        asr: Recognizer::Live(Box::new(Script { lines, line: 0, fed: 0 })),
        cleanup,
        focus,
    };
    Pipeline::spawn(parts, config).unwrap()
}

/// Typed once, cleaned: the words wait for the end of the sentence.
fn typed_once() -> PipelineConfig {
    PipelineConfig { live_typing: false, ..PipelineConfig::default() }
}

/// The page after the events: typed text, take-backs and erasures.
fn page(events: &[Event]) -> String {
    let mut out = String::new();
    for e in events {
        match e {
            Event::Text { take_back, text, .. } => {
                for _ in 0..*take_back {
                    out.pop();
                }
                out.push_str(text);
            }
            Event::Erase { text, .. } => {
                for _ in text.chars() {
                    out.pop();
                }
            }
            _ => {}
        }
    }
    out.trim_end_matches(' ').to_string()
}

#[test]
fn words_are_typed_while_spoken_and_commands_wait_for_the_next_word() {
    let p = live_rig(
        vec![
            vec!["It was", "It was late new", "It was late. New paragraph.", "It was late. New paragraph. Morning came."],
            vec!["She", "She left", "She left the", "She left the room."],
        ],
        PipelineConfig::default(),
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "It was late.\n\nMorning came. She left the room.");
    // "It" was typed alone, from the text so far, and "new" never was.
    assert!(matches!(events.iter().find(|e| matches!(e, Event::Text { .. })), Some(Event::Text { text, .. }) if text == "It"));
    assert!(events.iter().all(|e| !matches!(e, Event::Text { text, .. } if text.contains("new"))));
}

#[test]
fn a_later_word_that_changes_earlier_ones_retypes_them() {
    let p = live_rig(
        vec![vec!["he said quote", "he said quote get down", "he said quote get down end quote", "He said quote get down end quote."]],
        PipelineConfig::default(),
    );
    say(&p, 0);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "He said \u{201C}get down.\u{201D}");
    assert!(events.iter().any(|e| matches!(e, Event::Erase { .. })));
}

#[test]
fn scratch_that_takes_back_a_live_typed_utterance() {
    let p = live_rig(vec![vec!["Wrong words", "Wrong words here."], vec!["Scratch", "Scratch that."]], PipelineConfig::default());
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "");
}

#[test]
fn in_the_pad_the_words_show_while_spoken() {
    let config = PipelineConfig { pad: true, ..PipelineConfig::default() };
    let p = live_rig(vec![vec!["Hello", "Hello there", "Hello there friend", "Hello there, friend."]], config);
    say(&p, 0);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert!(events.iter().any(|e| matches!(e, Event::Pad(v) if v.text() == "Hello there" && v.parts.iter().all(|p| !p.clean))));
    assert!(events.iter().any(|e| matches!(e, Event::Pad(v) if v.text() == "Hello there, friend. ")));
    assert!(events.iter().all(|e| !matches!(e, Event::Text { .. })));
}

#[test]
fn with_voice_wake_a_sentence_starting_with_bear_waits_for_the_end() {
    let config = PipelineConfig { voice_wake: true, ..PipelineConfig::default() };
    let p = live_rig(
        vec![
            vec!["Bear wake", "Bear, wake up.", "Bear, wake up.", "Bear, wake up."],
            vec!["It rained. Bear", "It rained. Bear go to", "It rained. Bear, go to sleep", "It rained. Bear, go to sleep."],
        ],
        config,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "It rained.");
    assert!(events.iter().all(|e| !matches!(e, Event::Text { text, .. } if text.to_lowercase().contains("bear"))));
}

#[test]
fn without_live_typing_each_sentence_is_cleaned_and_typed_once() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let p = live_rig_with(
        vec![vec!["He said", "He said um", "He said, um, wait", "He said, um, wait,"], vec!["Um, we", "Um, we go", "Um, we go now", "Um, we go now."]],
        typed_once(),
        Some(contexts.clone()),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    // One sentence, joined, cleaned once, nothing typed or erased while spoken.
    assert_eq!(page(&events), "He said, um, wait, We go now.");
    assert_eq!(contexts.lock().unwrap().len(), 1);
    assert!(events.iter().all(|e| !matches!(e, Event::Erase { .. })));
    assert_eq!(events.iter().filter(|e| matches!(e, Event::Text { .. })).count(), 1);
}

#[test]
fn another_app_starts_a_new_passage() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let apps = Arc::new(Mutex::new(vec!["mail", "mail", "chat"].into_iter()));
    let focus: crate::FocusProbe = Box::new(move || apps.lock().unwrap().next().map(String::from));
    let p = live_rig_with(
        vec![vec!["One", "One."], vec!["Two", "Two."], vec!["Three", "Three."]],
        typed_once(),
        Some(contexts.clone()),
        Some(focus),
    );
    for line in 0..3 {
        say(&p, line);
    }
    let _ = p.finish();
    assert_eq!(*contexts.lock().unwrap(), ["", "One.", ""]);
}

#[test]
fn a_long_silence_starts_a_new_passage() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let config = PipelineConfig { passage_gap: Duration::from_millis(300), ..typed_once() };
    let p = live_rig_with(vec![vec!["One", "One."], vec!["Two", "Two."], vec!["Three", "Three."]], config, Some(contexts.clone()), None);
    let rx = p.events().clone();
    say(&p, 0);
    say(&p, 1);
    let _ = until(&rx, |e| matches!(e, Event::Text { id: 1, .. }));
    std::thread::sleep(Duration::from_millis(400));
    say(&p, 2);
    let _ = p.finish();
    assert_eq!(*contexts.lock().unwrap(), ["", "One.", ""]);
}

#[test]
fn typed_as_spoken_then_the_tidied_sentence_is_swapped_in() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let p = live_rig_with(
        vec![vec!["Um, we", "Um, we go", "Um, we go now", "Um, we go now."]],
        PipelineConfig::default(),
        Some(contexts.clone()),
        None,
    );
    say(&p, 0);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "We go now.");
    // Typed while spoken first, then taken back to where it changed.
    assert!(matches!(events.iter().find(|e| matches!(e, Event::Text { .. })), Some(Event::Text { text, .. }) if text == "Um,"));
    assert!(events.iter().any(|e| matches!(e, Event::Erase { .. })));
    assert_eq!(contexts.lock().unwrap().len(), 1);
}

#[test]
fn a_sentence_over_two_utterances_is_tidied_whole_and_later_words_kept() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started) = unbounded();
    let (go, go_rx) = bounded(0);
    let p = live_rig_gated(
        vec![vec!["Um, we", "Um, we said", "Um, we said,", "Um, we said,"], vec!["go", "go now", "go now.", "go now."], vec!["Next", "Next one", "Next one.", "Next one."]],
        PipelineConfig::default(),
        Some(contexts.clone()),
        None,
        Some((started_tx, go_rx)),
    );
    say(&p, 0);
    say(&p, 1);
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    // The next sentence is typed while the first is being tidied.
    say(&p, 2);
    std::thread::sleep(Duration::from_millis(100));
    go.send(()).unwrap();
    // Then the next sentence's turn.
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    go.send(()).unwrap();
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "We said, go now. Next one.");
    // One clean for the first sentence, with no context; one for the next,
    // with the first one tidied.
    assert_eq!(contexts.lock().unwrap().len(), 2);
    assert_eq!(contexts.lock().unwrap()[1], "We said, go now.");
}

#[test]
fn a_scratched_sentence_is_not_brought_back_by_its_tidy() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started) = unbounded();
    let (go, go_rx) = bounded(0);
    let p = live_rig_gated(
        vec![vec!["Um, we", "Um, we go", "Um, we go now", "Um, we go now."], vec!["Scratch", "Scratch that."]],
        PipelineConfig::default(),
        Some(contexts),
        None,
        Some((started_tx, go_rx)),
    );
    say(&p, 0);
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    say(&p, 1);
    std::thread::sleep(Duration::from_millis(100));
    go.send(()).unwrap();
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "");
}

#[test]
fn a_tidy_that_comes_back_in_another_app_is_left_undone() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let apps = Arc::new(Mutex::new(vec!["mail", "chat"].into_iter()));
    let focus: crate::FocusProbe = Box::new(move || apps.lock().unwrap().next().map(String::from));
    let p = live_rig_with(vec![vec!["Um, we", "Um, we go", "Um, we go now", "Um, we go now."]], PipelineConfig::default(), Some(contexts.clone()), Some(focus));
    say(&p, 0);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "Um, we go now.");
    assert_eq!(contexts.lock().unwrap().len(), 1, "it was tidied, just not swapped in");
}

/// A spoken edit, as Nemotron hears it while it's said.
fn edit_line(final_text: &'static str) -> Vec<&'static str> {
    vec!["Bear", "Bear, do", final_text, final_text]
}

fn cold() -> Vec<&'static str> {
    vec!["It was", "It was very very", "It was very very cold.", "It was very very cold."]
}

fn run_live(lines: Vec<Vec<&'static str>>) -> Vec<Event> {
    let n = lines.len();
    let p = live_rig(lines, PipelineConfig::default());
    for line in 0..n {
        say(&p, line);
    }
    p.finish().try_iter().collect()
}

#[test]
fn bear_change_edits_what_was_typed_and_is_never_typed_itself() {
    let events = run_live(vec![
        vec!["The man", "The man named Smith", "The man named Smith left.", "The man named Smith left."],
        edit_line("Bear, change Smith to Smythe."),
    ]);
    assert_eq!(page(&events), "The man named Smythe left.");
    assert!(events.iter().all(|e| !matches!(e, Event::Text { text, .. } if text.to_lowercase().contains("bear"))));
}

#[test]
fn bear_delete_takes_out_the_last_one() {
    let events = run_live(vec![cold(), edit_line("Bear, delete very.")]);
    assert_eq!(page(&events), "It was very cold.");
}

#[test]
fn bear_undo_takes_the_edit_back_then_works_like_scratch_that() {
    let events = run_live(vec![cold(), edit_line("Bear, delete very."), edit_line("Bear, undo.")]);
    assert_eq!(page(&events), "It was very very cold.");
    let events = run_live(vec![cold(), edit_line("Bear, undo.")]);
    assert_eq!(page(&events), "");
}

#[test]
fn an_edit_of_words_not_there_says_so() {
    let events = run_live(vec![cold(), edit_line("Bear, change Smith to Smythe.")]);
    assert_eq!(page(&events), "It was very very cold.");
    assert!(events.iter().any(|e| matches!(e, Event::PadNotFound { words } if words == "Smith")));
}

#[test]
fn an_edit_while_the_sentence_is_being_tidied_wins() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started) = unbounded();
    let (go, go_rx) = bounded(0);
    let p = live_rig_gated(
        vec![vec!["Um, we", "Um, we met", "Um, we met Smith.", "Um, we met Smith."], edit_line("Bear, change Smith to Smythe.")],
        PipelineConfig::default(),
        Some(contexts),
        None,
        Some((started_tx, go_rx)),
    );
    say(&p, 0);
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    say(&p, 1);
    std::thread::sleep(Duration::from_millis(100));
    go.send(()).unwrap();
    let events: Vec<Event> = p.finish().try_iter().collect();
    // The tidy was of "Smith": it's dropped, and the edit stays.
    assert_eq!(page(&events), "Um, we met Smythe.");
}

#[test]
fn a_spoken_list_is_items_on_lines_of_their_own() {
    let mut config = PipelineConfig::default();
    config.commands.literal_punctuation = true;
    let p = live_rig(
        vec![
            vec!["Here is the shopping.", "Here is the shopping."],
            vec!["Bear, start", "Bear, start a list."],
            vec!["Eggs", "Eggs."],
            vec!["Milk and", "Milk and bread."],
            vec!["Numeral twelve", "Numeral twelve oranges."],
            vec!["Call the vet", "Call the vet, question mark."],
            vec!["Bear, end", "Bear, end the list."],
            vec!["That is", "That is all."],
        ],
        config,
    );
    for line in 0..8 {
        say(&p, line);
    }
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "Here is the shopping.\neggs\nmilk and bread\n12 oranges\ncall the vet?\nThat is all.");
    assert!(events.iter().any(|e| matches!(e, Event::ListMode(true))));
    assert!(events.iter().any(|e| matches!(e, Event::ListMode(false))));
}

#[test]
fn a_mark_said_while_its_sentence_is_tidied_stays_the_only_mark() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started) = unbounded();
    let (go, go_rx) = bounded(0);
    let mut config = PipelineConfig::default();
    config.commands.literal_punctuation = true;
    let p = live_rig_gated(
        vec![vec!["Um, we", "Um, we wonder if it's", "Um, we wonder if it's ready."], vec!["Question", "Question mark."]],
        config,
        Some(contexts),
        None,
        Some((started_tx, go_rx)),
    );
    say(&p, 0);
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    say(&p, 1);
    std::thread::sleep(Duration::from_millis(100));
    go.send(()).unwrap();
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "We wonder if it's ready?");
}

#[path = "tests_free.rs"]
mod free;

#[path = "tests_crash.rs"]
mod crash;

#[path = "tests_hold.rs"]
mod hold;

#[path = "tests_doubt.rs"]
mod doubt;

#[path = "tests_sleep.rs"]
mod sleep;

#[path = "tests_unasked.rs"]
mod unasked;

#[test]
fn someone_elses_voice_is_neither_shown_as_spoken_nor_typed() {
    let config = PipelineConfig { drop_far_voices: true, ..PipelineConfig::default() };
    let p = live_rig(
        vec![
            // Line 0 comes in silent (its samples are zeros): the room.
            vec!["Someone", "Someone across", "Someone across the", "Someone across the room."],
            vec!["It", "It was", "It was late", "It was late."],
            vec!["We", "We stayed", "We stayed in", "We stayed in."],
        ],
        config,
    );
    for line in [1, 0, 2] {
        p.push_audio(vec![line as f32; 16_000]);
    }
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "It was late. We stayed in.");
    let shown = |e: &Event| matches!(e, Event::Partial { text, .. } if text.contains("Someone"));
    assert!(!events.iter().any(shown), "{events:?}");
}

#[test]
fn case_modes_last_until_switched_back_and_are_not_tidied() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let p = live_rig_with(
        vec![
            vec!["Bear, title", "Bear, title case."],
            vec!["The lord of", "The lord of the rings."],
            vec!["Bear, all", "Bear, all caps."],
            vec!["Um, watch", "Um, watch out."],
            vec!["Bear, normal", "Bear, normal case."],
            vec!["Um, what", "Um, what now?"],
        ],
        PipelineConfig::default(),
        Some(contexts.clone()),
        None,
    );
    for line in 0..6 {
        say(&p, line);
    }
    let events: Vec<Event> = p.finish().try_iter().collect();
    // The fake tidy takes out "Um, ": only where no case mode is on.
    assert_eq!(page(&events), "The Lord of the Rings UM, WATCH OUT. What now?");
    for mode in [CaseMode::Title, CaseMode::Upper, CaseMode::Normal] {
        assert!(events.contains(&Event::CaseMode(mode)), "{mode:?}");
    }
}

#[test]
fn typed_as_spoken_after_a_comma_and_a_special_words_spaces() {
    let vocabulary = bd_vocab::Vocabulary::parse("<space>Ysolde: Ussel").unwrap();
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let lines = vec![vec!["Ussel", "Ussel came,"], vec!["Um, we", "Um, we left."]];
    let p = live_rig_with(lines, PipelineConfig { vocabulary, ..PipelineConfig::default() }, Some(contexts.clone()), None);
    say(&p, 0);
    p.end_session();
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    // Typed as spoken, then each piece tidied: it reads on in lower case
    // (the fake tidy only drops a capital "Um, w").
    assert_eq!(page(&events), " Ysolde came, um, we left.");
    assert_eq!(*contexts.lock().unwrap(), ["", " Ysolde came,"]);
}

#[test]
fn a_test_leaves_what_was_typed_before_it_as_typed() {
    // Waiting for the sentence's end; with the model; and waiting for it.
    let said: [&[&'static str]; 3] = [&["Um, we go,"], &["Um, we go."], &["Um, we go.", "Um, we went."]];
    for said in said {
        let (started_tx, started) = unbounded();
        let (go, go_rx) = unbounded();
        let contexts = Arc::new(Mutex::new(Vec::new()));
        // No sentence is sent unended while this goes on.
        let config = PipelineConfig { sentence_hold: Duration::from_secs(600), ..PipelineConfig::default() };
        let lines = said.iter().chain(&["One two."]).map(|line| vec![*line]).collect();
        let p = live_rig_gated(lines, config, Some(contexts.clone()), None, Some((started_tx, go_rx)));
        // Failed, it doesn't leave the model waiting.
        let go = go;
        let rx = p.events().clone();
        let next = |so_far: &[Event]| rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("only {so_far:?}"));
        let typed = said.join(" ");
        let mut events = Vec::new();
        for i in 0..said.len() {
            say(&p, i);
        }
        while page(&events) != typed {
            events.push(next(&events));
        }
        let sent = usize::from(typed.ends_with('.'));
        for _ in 0..sent {
            started.recv_timeout(Duration::from_secs(10)).expect("with the model");
        }
        p.set_testing(true);
        say(&p, said.len());
        // It has come to the test, which it sees to before anything the
        // model answers from here.
        while !matches!(events.last(), Some(Event::Tested { .. })) {
            events.push(next(&events));
        }
        for _ in 0..3 {
            go.send(()).unwrap();
        }
        drop(p);
        events.extend(rx.try_iter());
        assert_eq!(page(&events), typed);
        assert!(events.iter().all(|e| !matches!(e, Event::Erase { .. })), "{events:?}");
        assert_eq!(contexts.lock().unwrap().len(), sent, "sent to the model");
    }
}

#[path = "tests_quotes.rs"]
mod quotes;
