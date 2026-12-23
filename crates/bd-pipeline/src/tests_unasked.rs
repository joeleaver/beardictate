//! Said asleep or in a test, and on its way to being typed when voice wake is
//! switched or the test ends: never typed, whatever order the caller has.

use super::*;

struct Lines {
    said: Vec<f32>,
}

impl Segmenting for Lines {
    fn accept(&mut self, samples: &[f32]) -> Vec<AudioSegment> {
        self.said.extend_from_slice(samples);
        Vec::new()
    }
    fn flush(&mut self) -> Vec<AudioSegment> {
        self.cut()
    }
    fn cut(&mut self) -> Vec<AudioSegment> {
        if self.said.is_empty() {
            return Vec::new();
        }
        vec![AudioSegment { samples: std::mem::take(&mut self.said), seq: 0, start_sample: 0 }]
    }
}

fn rig(lines: Vec<&'static str>, config: PipelineConfig) -> Pipeline {
    let parts = Parts { segmenter: Box::new(Lines { said: Vec::new() }), asr: Recognizer::Segments(Box::new(ScriptAsr(lines))), cleanup: None, focus: None, by_hand: None };
    Pipeline::spawn(parts, config).unwrap()
}

fn always() -> PipelineConfig {
    PipelineConfig { voice_wake: true, ..PipelineConfig::default() }
}

fn events(p: Pipeline) -> Vec<Event> {
    p.finish().try_iter().collect()
}

#[test]
fn said_asleep_as_voice_wake_is_turned_off() {
    let p = rig(vec!["On the phone.", "It was late."], always());
    say(&p, 0);
    p.reconfigure(PipelineConfig::default());
    say(&p, 1);
    assert_eq!(page(&events(p)), "It was late.");
}

#[test]
fn said_awake_as_voice_wake_is_turned_off() {
    let p = rig(vec!["It was late.", "And cold."], always());
    p.set_awake(true);
    say(&p, 0);
    p.reconfigure(PipelineConfig::default());
    say(&p, 1);
    assert_eq!(page(&events(p)), "It was late. And cold.");
}

#[test]
fn said_in_a_test_commands_and_all() {
    let p = rig(vec!["It was late.", "Scratch that.", "And cold."], PipelineConfig::default());
    say(&p, 0);
    p.set_testing(true);
    say(&p, 1);
    p.set_testing(false);
    say(&p, 2);
    let events = events(p);
    assert_eq!(page(&events), "It was late. And cold.");
    assert!(events.contains(&Event::Tested { id: 1, text: "Scratch that.".into() }));
    assert!(events.iter().all(|e| !matches!(e, Event::Erase { .. } | Event::Scratched { .. })), "{events:?}");
}

#[test]
fn a_test_wakes_and_sleeps() {
    let p = rig(vec!["Bear, wake up. One two.", "It was late."], always());
    p.set_testing(true);
    say(&p, 0);
    p.set_testing(false);
    say(&p, 1);
    let events = events(p);
    assert!(events.contains(&Event::Woke));
    assert_eq!(page(&events), "It was late.");
}

#[test]
fn a_test_does_not_reach_the_pad_or_send_it() {
    let pad = PipelineConfig { pad: true, ..PipelineConfig::default() };
    let p = rig(vec!["It was late.", "One two three.", "Bear, send it.", "Bear, send it."], pad);
    say(&p, 0);
    p.set_testing(true);
    say(&p, 1);
    p.end_session();
    say(&p, 2);
    p.set_testing(false);
    let rx = p.events().clone();
    let mut seen = Vec::new();
    while seen.iter().filter(|e| matches!(e, Event::Tested { .. })).count() < 2 {
        seen.push(rx.recv_timeout(std::time::Duration::from_secs(10)).expect("tested"));
    }
    say(&p, 3);
    p.end_session();
    seen.extend(events(p));
    let sent: Vec<&str> = seen.iter().filter_map(|e| if let Event::PadSend { text } = e { Some(text.trim()) } else { None }).collect();
    assert_eq!(sent, ["It was late."]);
}
