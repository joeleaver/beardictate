//! Bear Pad mode, end to end with the scripted stages.

use super::*;

fn pad_rig(script: Vec<&'static str>, cleanup: bool) -> Rig {
    rig_with(script, cleanup, false, PipelineConfig { pad: true, ..PipelineConfig::default() })
}

fn sent(events: &[Event]) -> Option<&str> {
    events.iter().find_map(|e| match e {
        Event::PadSend { text } => Some(text.as_str()),
        _ => None,
    })
}

#[test]
fn the_pad_cleans_when_the_speaker_pauses_and_sends_on_command() {
    let r = pad_rig(vec!["Um, we stayed in.", "Bear, change stayed to slept.", "Bear, send it."], true);
    let rx = r.pipeline.events().clone();
    say(&r.pipeline, 0);
    say(&r.pipeline, 1);
    let events = until(&rx, |e| matches!(e, Event::Pad(v) if v.text() == "Um, we slept in. "));
    assert!(events.iter().all(|e| !matches!(e, Event::Text { .. })), "nothing is typed");
    // After the pause, the cleanup model cleans the pad.
    until(&rx, |e| matches!(e, Event::Pad(v) if v.text() == "We slept in. " && v.parts.iter().all(|p| p.clean)));
    say(&r.pipeline, 2);
    let events = until(&rx, |e| matches!(e, Event::PadSend { .. }));
    assert_eq!(sent(&events), Some("We slept in."));
    assert!(matches!(next(&rx), Event::Pad(v) if v.is_empty()));
}

#[test]
fn sending_cleans_what_is_left_first_and_scratch_that_takes_back_a_segment() {
    let r = pad_rig(vec!["Um, we went out.", "It rained.", "Scratch that.", "Bear, send it."], true);
    for i in 0..4 {
        say(&r.pipeline, i);
    }
    let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
    assert_eq!(sent(&events), Some("We went out."));
    assert!(events.iter().all(|e| !matches!(e, Event::Text { .. })));
}

#[test]
fn without_cleanup_the_pad_sends_what_was_dictated() {
    let r = pad_rig(vec!["Um, we went out.", "New paragraph. Bear, send it."], false);
    say(&r.pipeline, 0);
    say(&r.pipeline, 1);
    let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
    assert_eq!(sent(&events), Some("Um, we went out.\n\n"));
}

fn pad_vocab(list: &str) -> PipelineConfig {
    PipelineConfig { pad: true, vocabulary: bd_vocab::Vocabulary::parse(list).unwrap(), ..PipelineConfig::default() }
}

#[test]
fn the_pad_reads_on_after_a_comma_like_your_app() {
    for cleanup in [false, true] {
        let r = pad_rig(vec!["Hello,", "How are you?", "Thanks,", "Sarah said hi.", "Bear, send it."], cleanup);
        for i in 0..5 {
            say(&r.pipeline, i);
        }
        let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
        assert_eq!(sent(&events), Some("Hello, how are you? Thanks, Sarah said hi."), "cleanup {cleanup}");
    }
}

#[test]
fn the_pad_keeps_a_special_words_own_spaces() {
    for cleanup in [false, true] {
        let r = rig_with(vec!["Ussel came.", "Then Ussel left.", "Bear, send it."], cleanup, false, pad_vocab("<space><space>Ysolde: Ussel"));
        for i in 0..3 {
            say(&r.pipeline, i);
        }
        let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
        assert_eq!(sent(&events), Some("  Ysolde came. Then  Ysolde left."), "cleanup {cleanup}");
    }
}

#[test]
fn a_list_in_the_pad_stays_as_it_was_said() {
    let script = vec!["Um, we need things.", "Bear, start a list.", "Um, we need eggs.", "New line. Milk.", "It keeps.", "Bear, end the list.", "Um, we went.", "Bear, send it."];
    for cleanup in [false, true] {
        let r = pad_rig(script.clone(), cleanup);
        for i in 0..script.len() {
            say(&r.pipeline, i);
        }
        let contexts = r.contexts.clone();
        let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
        let (first, last) = if cleanup { ("We need things.", "We went.") } else { ("Um, we need things.", "Um, we went.") };
        // The model would have put "We need eggs." for the item.
        assert_eq!(sent(&events), Some(format!("{first} um, we need eggs\nmilk. It keeps. {last}").as_str()), "cleanup {cleanup}");
        assert_eq!(contexts.lock().unwrap().len(), if cleanup { 2 } else { 0 }, "only what's outside the list is cleaned");
    }
}

#[test]
fn a_list_item_waits_for_no_model_in_the_pad_and_scratches_whole() {
    let r = pad_rig(vec!["Bear, start a list.", "Eggs.", "Milk.", "Scratch that.", "New line. Bread.", "Bear, send it."], true);
    let rx = r.pipeline.events().clone();
    say(&r.pipeline, 0);
    say(&r.pipeline, 1);
    until(&rx, |e| matches!(e, Event::Pad(v) if v.text() == "eggs " && v.parts.iter().all(|p| p.clean)));
    for i in 2..6 {
        say(&r.pipeline, i);
    }
    let events: Vec<Event> = r.pipeline.finish().try_iter().collect();
    assert_eq!(sent(&events), Some("eggs\nbread"));
}
