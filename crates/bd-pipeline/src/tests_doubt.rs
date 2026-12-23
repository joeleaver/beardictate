//! The recognizer doubting that its sentence ends where the words stopped
//! (`Held::goes_on`): the sentence waits the longer wait, as after an
//! unfinished word. Its word never ends a sentence sooner.

use std::time::Instant;

use super::*;

/// Each utterance (`say(p, i)`) is heard as `lines[i]`: the stream's whole
/// text so far, and whether the recognizer thinks the speaker goes on.
struct Doubting {
    lines: Vec<(&'static str, bool)>,
    line: usize,
}

impl StreamingAsr for Doubting {
    fn start(&mut self) -> Result<(), BoxError> {
        Ok(())
    }
    fn feed(&mut self, samples: &[f32]) -> Result<Option<String>, BoxError> {
        self.line = samples[0] as usize;
        Ok(Some(self.lines[self.line].0.to_string()))
    }
    fn finish(&mut self) -> Result<String, BoxError> {
        Ok(self.lines[self.line].0.to_string())
    }
    fn hold(&mut self) -> Result<Option<bd_core::Held>, BoxError> {
        let (text, goes_on) = self.lines[self.line];
        Ok(Some(bd_core::Held { text: text.to_string(), goes_on }))
    }
    fn resume(&mut self, _gap: Duration) -> Result<(), BoxError> {
        Ok(())
    }
}

fn rig(lines: Vec<(&'static str, bool)>) -> Pipeline {
    let parts = Parts {
        segmenter: Box::new(LiveChunks),
        asr: Recognizer::Live(Box::new(Doubting { lines, line: 0 })),
        cleanup: None,
        focus: None, by_hand: None,
    };
    Pipeline::spawn(parts, PipelineConfig::default()).unwrap()
}

/// How long the last utterance waited before its sentence was ended.
fn until_ended(p: &Pipeline) -> (Duration, Vec<Event>) {
    let done = Instant::now();
    let events = until(p.events(), |e| matches!(e, Event::Text { text, .. } if text.contains('.')));
    (done.elapsed(), events)
}

const SAID: &str = "I'll send the report";

#[test]
fn a_doubted_end_waits_as_long_as_an_unfinished_word() {
    let p = rig(vec![(SAID, true)]);
    say(&p, 0);
    let (waited, events) = until_ended(&p);
    // The default 1.5 s wait becomes 4 s.
    assert!(waited >= Duration::from_millis(3500), "waited {waited:?}");
    assert_eq!(page(&events), "I'll send the report.");
}

#[test]
fn an_end_the_recognizer_is_sure_of_waits_the_usual_wait_and_no_less() {
    let p = rig(vec![(SAID, false)]);
    say(&p, 0);
    let (waited, events) = until_ended(&p);
    assert!(waited >= Duration::from_millis(1000), "closed early: {waited:?}");
    assert!(waited < Duration::from_millis(3500), "waited {waited:?}");
    assert_eq!(page(&events), "I'll send the report.");
}

#[test]
fn a_doubted_end_the_speaker_went_on_from_gets_no_full_stop() {
    let p = rig(vec![(SAID, true), ("I'll send the report tomorrow", false)]);
    say(&p, 0);
    say(&p, 1);
    let events: Vec<Event> = p.finish().try_iter().collect();
    assert_eq!(page(&events), "I'll send the report tomorrow.");
    assert!(events.iter().all(|e| !matches!(e, Event::Erase { .. })));
}

#[test]
fn a_sound_with_no_words_lets_the_recognizer_think_again() {
    // A cough after the words: heard again, the recognizer is sure now.
    let p = rig(vec![(SAID, true), (SAID, false)]);
    say(&p, 0);
    say(&p, 1);
    let (waited, _) = until_ended(&p);
    assert!(waited < Duration::from_millis(3500), "waited {waited:?}");
    // And the other way round: doubt heard over the cough waits longer.
    let p = rig(vec![(SAID, false), (SAID, true)]);
    say(&p, 0);
    say(&p, 1);
    let (waited, _) = until_ended(&p);
    assert!(waited >= Duration::from_millis(3500), "waited {waited:?}");
}
