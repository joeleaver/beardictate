//! A pause in the middle of a sentence: the recognizer's stream is held
//! open over it, and the next words say how the sentence goes on.

use std::time::Instant;

use super::*;

/// One stream across the utterances. Each line is the stream's whole text
/// after each piece of that utterance; holding gives its last, and the
/// stream finishes as it was.
pub(super) struct Stream {
    lines: Vec<Vec<&'static str>>,
    line: usize,
    fed: usize,
    text: &'static str,
}

impl Stream {
    pub(super) fn new(lines: Vec<Vec<&'static str>>) -> Stream {
        Stream { lines, line: 0, fed: 0, text: "" }
    }
}

impl StreamingAsr for Stream {
    fn start(&mut self) -> Result<(), BoxError> {
        self.text = "";
        Ok(())
    }
    fn feed(&mut self, samples: &[f32]) -> Result<Option<String>, BoxError> {
        if samples[0] as usize != self.line || self.fed == 0 {
            (self.line, self.fed) = (samples[0] as usize, 0);
        }
        self.text = self.lines[self.line][self.fed.min(self.lines[self.line].len() - 1)];
        self.fed += 1;
        Ok(Some(self.text.to_string()))
    }
    fn finish(&mut self) -> Result<String, BoxError> {
        Ok(self.text.to_string())
    }
    fn hold(&mut self) -> Result<Option<bd_core::Held>, BoxError> {
        self.fed = 0;
        self.text = self.lines[self.line].last().unwrap();
        Ok(Some(bd_core::Held::text(self.text)))
    }
    fn resume(&mut self, _gap: Duration) -> Result<(), BoxError> {
        Ok(())
    }
}

fn rig(lines: Vec<Vec<&'static str>>, config: PipelineConfig, contexts: Option<Arc<Mutex<Vec<String>>>>) -> Pipeline {
    let parts = Parts {
        segmenter: Box::new(LiveChunks),
        asr: Recognizer::Live(Box::new(Stream::new(lines))),
        cleanup: contexts.map(|contexts| Box::new(FakeCleanup { contexts, gate: None }) as Box<dyn Cleanup>),
        focus: None,
    };
    Pipeline::spawn(parts, config).unwrap()
}

const PAUSED: [&str; 4] = [
    "I'm going to",
    "I'm going to say a",
    "I'm going to say a sentence with a",
    "I'm going to say a sentence with a pause",
];

#[test]
fn a_pause_mid_sentence_gets_no_full_stop() {
    let p = rig(
        vec![
            PAUSED.to_vec(),
            vec![
                "I'm going to say a sentence with a pause in",
                "I'm going to say a sentence with a pause in the",
                "I'm going to say a sentence with a pause in the middle of",
                "I'm going to say a sentence with a pause in the middle of it",
            ],
        ],
        PipelineConfig::default(),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'm going to say a sentence with a pause in the middle of it.");
    // Nothing was typed to be taken back: no full stop after "pause".
    assert!(events.iter().all(|e| !matches!(e, Event::Erase { .. })));
}

#[test]
fn the_recognizer_says_where_a_sentence_ended() {
    let p = rig(
        vec![
            vec!["I finished", "I finished the", "I finished the report", "I finished the report"],
            vec!["I finished the report. Can", "I finished the report. Can you check it", "I finished the report. Can you check it before Friday"],
        ],
        PipelineConfig::default(),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I finished the report. Can you check it before Friday?");
}

#[test]
fn a_last_utterance_ends_its_sentence_after_a_while() {
    let p = rig(vec![PAUSED.to_vec()], PipelineConfig::default(), None);
    say(&p, 0);
    let done = Instant::now();
    let events = until(p.events(), |e| matches!(e, Event::Text { text, .. } if text.contains('.')));
    assert!(done.elapsed() >= Duration::from_millis(1000), "waited {:?}", done.elapsed());
    assert_eq!(page(&events), "I'm going to say a sentence with a pause.");
}

#[test]
fn typed_once_the_halves_are_cleaned_as_one_sentence() {
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let config = PipelineConfig { live_typing: false, ..PipelineConfig::default() };
    let p = rig(
        vec![PAUSED.to_vec(), vec!["I'm going to say a sentence with a pause in the middle"]],
        config,
        Some(contexts.clone()),
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'm going to say a sentence with a pause in the middle.");
    assert_eq!(contexts.lock().unwrap().len(), 1);
}

#[test]
fn a_mark_said_after_a_pause_takes_the_place_of_the_full_stop() {
    let mut config = PipelineConfig::default();
    config.commands.literal_punctuation = true;
    let p = rig(
        vec![
            vec!["So", "So necessary", "So necessary", "So necessary"],
            vec!["So necessary. Exclamation", "So necessary. Exclamation point", "So necessary. Exclamation point"],
            vec!["So necessary. Exclamation point. Then", "So necessary. Exclamation point. Then we left"],
        ],
        config,
        None,
    );
    say(&p, 0);
    say(&p, 1);
    say(&p, 2);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "So necessary! Then we left.");
}

fn listing(list_join: bool) -> PipelineConfig {
    PipelineConfig { list_mode: true, list_join, ..PipelineConfig::default() }
}

#[test]
fn in_a_list_words_said_after_a_short_pause_go_on_the_same_item() {
    let p = rig(
        vec![
            vec!["Eggs", "Eggs", "Eggs"],
            vec!["Eggs. A tin", "Eggs. A tin of", "Eggs. A tin of"],
            vec!["Eggs. A tin of red", "Eggs. A tin of red tomatoes"],
        ],
        listing(true),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    say(&p, 2);
    let events: Vec<Event> = p.finish().try_iter().collect();
    // The recognizer ended "eggs" knowing what came next: a new item.
    assert_eq!(page(&events), "eggs\na tin of red tomatoes");
    let joined = events.iter().filter(|e| matches!(e, Event::Rejoined { .. })).count();
    assert_eq!(joined, 1);
}

#[test]
fn an_item_that_scratches_the_one_before_starts_its_own_line() {
    let p = rig(
        vec![
            vec!["Milk", "Milk", "Milk"],
            vec!["Milk. A tin", "Milk. A tin of", "Milk. A tin of"],
            vec!["Milk. A tin of scratch", "Milk. A tin of scratch that.", "Milk. A tin of scratch that. Eggs"],
        ],
        listing(true),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    say(&p, 2);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "milk\neggs");
    assert!(events.iter().all(|e| !matches!(e, Event::Rejoined { .. })));
}

#[test]
fn with_list_join_off_each_pause_starts_an_item() {
    let p = rig(
        vec![vec!["A tin of", "A tin of", "A tin of"], vec!["A tin of red", "A tin of red tomatoes"]],
        listing(false),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "a tin of\nred tomatoes");
    assert!(events.iter().all(|e| !matches!(e, Event::Rejoined { .. })));
}

#[test]
fn an_item_said_after_going_to_sleep_starts_its_own_line() {
    let config = PipelineConfig { voice_wake: true, ..listing(true) };
    const SLEPT: &str = "Bear, wake up. A tin of, bear, go to sleep.";
    let p = rig(
        vec![
            vec!["Bear, wake up.", "Bear, wake up."],
            vec!["Bear, wake up. A tin of", SLEPT, SLEPT],
            vec!["Bear, wake up. A tin of, bear, go to sleep. Bear, wake up. Tomatoes"],
        ],
        config,
        None,
    );
    say(&p, 0);
    say(&p, 1);
    say(&p, 2);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "a tin of\ntomatoes");
    assert!(events.iter().all(|e| !matches!(e, Event::Rejoined { .. })));
}

const WENT_ON: [&str; 2] = ["I'm going to say a sentence with a pause in", "I'm going to say a sentence with a pause in the middle"];

fn paused(events: &[Event]) -> Vec<crate::sentence_wait::Pause> {
    events.iter().filter_map(|e| if let Event::Paused(p) = e { Some(*p) } else { None }).collect()
}

#[test]
fn a_pause_the_speaker_went_on_from_is_reported_with_its_wait() {
    let config = PipelineConfig { sentence_wait: Duration::from_secs(2), ..PipelineConfig::default() };
    let p = rig(vec![PAUSED.to_vec(), WENT_ON.to_vec()], config, None);
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    let pauses = paused(&events);
    assert_eq!(pauses.len(), 1, "{events:?}");
    assert_eq!(pauses[0].wait, Duration::from_secs(2));
    assert!(pauses[0].pause < pauses[0].wait);
}

#[test]
fn no_pause_is_reported_at_a_sentence_end_or_after_an_unfinished_word() {
    // The recognizer ended the sentence, hearing what came next.
    let p = rig(
        vec![
            vec!["I finished", "I finished the report", "I finished the report"],
            vec!["I finished the report. Can", "I finished the report. Can you check it"],
        ],
        PipelineConfig::default(),
        None,
    );
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert!(paused(&events).is_empty(), "{events:?}");
    // "to": the longer wait, a different kind of pause.
    let p = rig(vec![vec!["I'm going", "I'm going to", "I'm going to"], vec!["I'm going to say it"]], PipelineConfig::default(), None);
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'm going to say it.");
    assert!(paused(&events).is_empty(), "{events:?}");
}

#[test]
fn a_longer_wait_set_while_running_holds_the_sentence_open_longer() {
    let p = rig(vec![PAUSED.to_vec()], PipelineConfig::default(), None);
    p.reconfigure(PipelineConfig { sentence_wait: Duration::from_millis(2500), ..PipelineConfig::default() });
    say(&p, 0);
    let done = Instant::now();
    let events = until(p.events(), |e| matches!(e, Event::Text { text, .. } if text.contains('.')));
    // The default 1.5 s would have ended it well before.
    assert!(done.elapsed() >= Duration::from_millis(2200), "waited {:?}", done.elapsed());
    assert_eq!(page(&events), "I'm going to say a sentence with a pause.");
}

#[test]
fn a_setting_changed_mid_sentence_leaves_the_sentence_open() {
    let p = rig(vec![PAUSED.to_vec(), WENT_ON.to_vec()], PipelineConfig::default(), None);
    say(&p, 0);
    p.reconfigure(PipelineConfig { sentence_wait: Duration::from_secs(2), ..PipelineConfig::default() });
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'm going to say a sentence with a pause in the middle.");
    let pauses = paused(&events);
    assert_eq!(pauses.len(), 1, "{events:?}");
    // Filed under the wait in force when the words went on.
    assert_eq!(pauses[0].wait, Duration::from_secs(2));
}

#[test]
fn switching_to_typing_once_mid_sentence_ends_the_sentence_where_it_was() {
    // A new stream after the first is finished: it hears only what follows.
    let p = rig(vec![PAUSED.to_vec(), vec!["In the", "In the middle"]], PipelineConfig::default(), None);
    say(&p, 0);
    p.reconfigure(PipelineConfig { live_typing: false, ..PipelineConfig::default() });
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    let heard: Vec<&str> = events.iter().filter_map(|e| if let Event::Transcribed { text, .. } = e { Some(text.as_str()) } else { None }).collect();
    assert_eq!(heard, ["I'm going to say a sentence with a pause.", "In the middle."], "{events:?}");
    assert!(paused(&events).is_empty(), "{events:?}");
}

#[test]
fn a_cough_during_the_pause_still_counts_the_pause_from_where_the_words_stopped() {
    const SAME: &str = "I'm going to say a sentence with a pause";
    let p = rig(vec![PAUSED.to_vec(), vec![SAME, SAME], WENT_ON.to_vec()], PipelineConfig::default(), None);
    say(&p, 0);
    let stopped = Instant::now();
    say(&p, 1);
    std::thread::sleep(Duration::from_millis(300));
    say(&p, 2);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'm going to say a sentence with a pause in the middle.");
    let pauses = paused(&events);
    assert_eq!(pauses.len(), 1, "{events:?}");
    assert!(pauses[0].pause >= Duration::from_millis(250), "{:?}", pauses[0]);
    assert!(pauses[0].pause <= stopped.elapsed(), "{:?}", pauses[0]);
}
