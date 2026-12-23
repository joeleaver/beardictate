//! What is said after a quotation the cleanup model ended with a comma or
//! period, once the punctuation setting has placed it: a mark that takes its
//! place, or the rest of the sentence.

use bd_cleanup::{ChatBackend, ChatMessage, CleanupError, Completion, GuardedCleanup};
use bd_core::{CleanupReport, PunctuationPlacement, QuoteStyle, Style};

use super::*;

const END: &str = "She called it the end.";

struct Reply(String);

impl ChatBackend for Reply {
    fn complete(&mut self, _: &[ChatMessage], _: usize) -> Result<Completion, CleanupError> {
        Ok(Completion { text: self.0.clone(), stats: None })
    }
}

/// The real cleanup around a model that quotes "the end" with its mark
/// outside, and leaves everything else as it was. Waits to be let go.
struct Quoting {
    inner: GuardedCleanup<Reply>,
    go: Receiver<()>,
}

impl Cleanup for Quoting {
    fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
        let _ = self.go.recv();
        let mut reply = request.raw.to_string();
        if !reply.contains('“') && reply.contains("the end") {
            reply = reply.replace("the end", "“the end”");
            if !reply.ends_with(['.', ',']) {
                reply.push('.');
            }
        }
        self.inner.backend_mut().0 = reply;
        self.inner.clean(request)
    }

    fn last_report(&self) -> Option<CleanupReport> {
        self.inner.last_report()
    }
}

struct Said {
    /// Dropped first, so that a failed test doesn't leave the model waiting.
    go: Option<Sender<()>>,
    pipeline: Pipeline,
    events: Vec<Event>,
}

impl Said {
    fn new(lines: &[&'static str], placement: PunctuationPlacement, config: PipelineConfig) -> Said {
        let lines = lines.iter().map(|l| vec![*l]).collect();
        Said::heard_by(Box::new(Script { lines, line: 0, fed: 0 }), placement, config)
    }

    fn heard_by(asr: Box<dyn StreamingAsr>, placement: PunctuationPlacement, mut config: PipelineConfig) -> Said {
        let (go, go_rx) = unbounded();
        let inner = GuardedCleanup::new(Reply(String::new()), "generic-v1").unwrap();
        let cleanup = Some(Box::new(Quoting { inner, go: go_rx }) as Box<dyn Cleanup>);
        let parts = Parts { segmenter: Box::new(LiveChunks), asr: Recognizer::Live(asr), cleanup, focus: None, by_hand: None };
        config.style.punctuation = placement;
        config.commands.literal_punctuation = true;
        Said { go: Some(go), pipeline: Pipeline::spawn(parts, config).unwrap(), events: Vec::new() }
    }

    /// Waits until the page reads `want`.
    fn reads(&mut self, want: &str) {
        while page(&self.events) != want {
            let next = self.pipeline.events().recv_timeout(Duration::from_secs(10));
            self.events.push(next.unwrap_or_else(|_| panic!("the page reads {:?}, not {want:?}", page(&self.events))));
        }
    }

    /// The model may answer, now and from here on.
    fn answer(&mut self) {
        self.go = None;
    }

    fn page(mut self) -> String {
        self.answer();
        self.events.extend(self.pipeline.finish().try_iter());
        page(&self.events)
    }
}

/// `lines` said one after another, each once the page has settled on `first`
/// (`tidied`), or all before the model answers.
fn said(lines: &[&'static str], placement: PunctuationPlacement, first: &str, tidied: bool) -> String {
    let mut s = Said::new(lines, placement, PipelineConfig::default());
    say(&s.pipeline, 0);
    s.reads(lines[0]);
    if tidied {
        s.answer();
        s.reads(first);
    }
    for line in 1..lines.len() {
        say(&s.pipeline, line);
    }
    if !tidied {
        // Typed before the model answers.
        std::thread::sleep(Duration::from_millis(200));
    }
    s.page()
}

/// The page after `lines`, when the model answers `reply.1` to `reply.0` and
/// leaves all else as it was: the later lines said once that's on the page
/// (`tidied`), or before the model answers.
fn answered(lines: &[&'static str], reply: (&'static str, &str), placement: PunctuationPlacement, quotes: QuoteStyle, tidied: bool) -> String {
    struct Fixed {
        inner: GuardedCleanup<Reply>,
        said: &'static str,
        reply: String,
        go: Receiver<()>,
    }
    impl Cleanup for Fixed {
        fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
            let _ = self.go.recv();
            self.inner.backend_mut().0 = if request.raw == self.said { self.reply.clone() } else { request.raw.to_string() };
            self.inner.clean(request)
        }

        fn last_report(&self) -> Option<CleanupReport> {
            self.inner.last_report()
        }
    }
    let (go, go_rx) = unbounded();
    let inner = GuardedCleanup::new(Reply(String::new()), "generic-v1").unwrap();
    let cleanup = Fixed { inner, said: reply.0, reply: reply.1.to_string(), go: go_rx };
    let asr = Script { lines: lines.iter().map(|l| vec![*l]).collect(), line: 0, fed: 0 };
    let parts = Parts { segmenter: Box::new(LiveChunks), asr: Recognizer::Live(Box::new(asr)), cleanup: Some(Box::new(cleanup)), focus: None, by_hand: None };
    let style = Style { quotes, punctuation: placement, ..Style::default() };
    let mut config = PipelineConfig { style, ..PipelineConfig::default() };
    config.commands.literal_punctuation = true;
    let mut s = Said { go: Some(go), pipeline: Pipeline::spawn(parts, config).unwrap(), events: Vec::new() };
    say(&s.pipeline, 0);
    if tidied {
        s.answer();
        s.reads(reply.1);
    } else {
        s.reads(reply.0);
    }
    for line in 1..lines.len() {
        say(&s.pipeline, line);
    }
    if !tidied {
        std::thread::sleep(Duration::from_millis(200));
    }
    s.page()
}

/// Checks (said, tidied, said next, the page Inside, the page Logical), with
/// the next line said after the model's answer and before it, in curly and
/// straight marks.
#[track_caller]
fn check_after(cases: &[(&'static str, &str, &'static str, &str, &str)]) {
    for &(said, reply, next, inside, logical) in cases {
        for (placement, want) in [(Inside, inside), (Logical, logical)] {
            for tidied in [true, false] {
                for quotes in [QuoteStyle::default(), QuoteStyle::Straight] {
                    let marks = |t: &str| if quotes.is_straight() { t.replace(['“', '”'], "\"") } else { t.to_string() };
                    let page = answered(&[said, next], (said, &marks(reply)), placement, quotes, tidied);
                    assert_eq!(page, marks(want), "{next} {placement:?} {quotes:?}, tidied first: {tidied}");
                }
            }
        }
    }
}

use PunctuationPlacement::{Inside, Logical};

#[test]
fn an_abbreviation_in_a_quotation_keeps_its_period() {
    let us = ("He wrote U.S.", "He wrote “U.S.”");
    let called = ("She called it the U.S.", "She called it “the U.S.”");
    let inc = ("He wrote Acme Inc.", "He wrote “Acme Inc.”");
    check_after(&[
        (us.0, us.1, "Question mark.", "He wrote “U.S.”?", "He wrote “U.S.”?"),
        // Logical moves a comma out only after words that show a fragment.
        (us.0, us.1, ", and left.", "He wrote “U.S.,” and left.", "He wrote “U.S.,” and left."),
        (called.0, called.1, ", and left.", "She called it “the U.S.,” and left.", "She called it “the U.S.”, and left."),
        (us.0, us.1, "Period.", us.1, us.1),
        (inc.0, inc.1, "Question mark.", "He wrote “Acme Inc.”?", "He wrote “Acme Inc.”?"),
        (inc.0, inc.1, ", and left.", "He wrote “Acme Inc.,” and left.", "He wrote “Acme Inc.,” and left."),
    ]);
}

#[test]
fn outside_a_quotation_the_period_always_goes() {
    let (us, general) = ("He moved to the U.S.", "Is that you, Gen.");
    check_after(&[
        (general, general, "Question mark.", "Is that you, Gen?", "Is that you, Gen?"),
        (us, us, "Question mark.", "He moved to the U.S?", "He moved to the U.S?"),
        (us, us, ", and left.", "He moved to the U.S, and left.", "He moved to the U.S, and left."),
        (us, us, "Period.", us, us),
        ("Was it plan B.", "Was it plan B.", "Question mark.", "Was it plan B?", "Was it plan B?"),
    ]);
}

#[test]
fn a_short_word_in_a_quotation_gives_up_the_sentences_period() {
    check_after(&[
        ("He said no.", "He said “no.”", "Question mark.", "He said “no”?", "He said “no”?"),
        ("He said it was I.", "He said “it was I.”", ", and left.", "He said “it was I,” and left.", "He said “it was I,” and left."),
    ]);
}

#[test]
fn a_quoted_question_gets_no_second_mark() {
    let who = "He said, “Who are you?”";
    check_after(&[("He said, who are you?", who, "Question mark.", who, who)]);
    // The whole piece: a straight pair around all of an answer is the model's.
    let reply = ("Who are you?", "“Who are you?”");
    for tidied in [true, false] {
        assert_eq!(answered(&[reply.0, "Question mark."], reply, Inside, QuoteStyle::default(), tidied), reply.1);
    }
}

#[test]
fn scratching_a_mark_after_an_abbreviation_leaves_it_whole() {
    for (next, scratched) in [("Question mark.", "He wrote “U.S.”"), (", and left.", "He wrote “U.S.”")] {
        let reply = ("He wrote U.S.", "He wrote “U.S.”");
        assert_eq!(answered(&[reply.0, next, "Scratch that."], reply, Inside, QuoteStyle::default(), true), scratched);
    }
}

#[test]
fn a_mark_said_after_a_quotation_takes_the_place_of_the_one_inside_it() {
    for tidied in [true, false] {
        for (placement, first) in [(Inside, "She called it “the end.”"), (Logical, "She called it “the end”.")] {
            let after = |line| said(&[END, line], placement, first, tidied);
            assert_eq!(after("Question mark."), "She called it “the end”?", "{placement:?} {tidied}");
            assert_eq!(after("Exclamation point."), "She called it “the end”!", "{placement:?} {tidied}");
            let comma = if placement == Inside { "She called it “the end,”" } else { "She called it “the end”," };
            assert_eq!(after("Comma."), comma, "{placement:?} {tidied}");
            assert_eq!(after(", and left."), format!("{comma} and left."), "{placement:?} {tidied}");
        }
    }
}

#[test]
fn scratching_that_mark_leaves_the_quotation_closed() {
    for (mark, marked) in [("Question mark.", "She called it “the end”?"), ("Comma.", "She called it “the end,”")] {
        let mut s = Said::new(&[END, mark, "Scratch that.", "She left."], Inside, PipelineConfig::default());
        s.answer();
        say(&s.pipeline, 0);
        s.reads("She called it “the end.”");
        say(&s.pipeline, 1);
        s.reads(marked);
        say(&s.pipeline, 2);
        s.reads("She called it “the end”");
        // What's typed next starts from there.
        say(&s.pipeline, 3);
        assert_eq!(s.page(), "She called it “the end” she left.");
    }
}

#[test]
fn a_quotation_closed_on_its_own_is_replaced_and_scratched_too() {
    // The mark takes back more than the last piece has.
    let lines = ["She called it open quote the end.", "Close quote.", "Question mark.", "Scratch that."];
    let mut s = Said::new(&lines, Inside, PipelineConfig::default());
    say(&s.pipeline, 0);
    s.reads("She called it “the end.");
    say(&s.pipeline, 1);
    s.reads("She called it “the end.”");
    say(&s.pipeline, 2);
    s.reads("She called it “the end”?");
    say(&s.pipeline, 3);
    s.reads("She called it “the end”");
}

#[test]
fn marks_dictated_with_the_quotation_are_replaced_too() {
    let line = "She called it open quote the end. Close quote.";
    for tidied in [true, false] {
        let after = |mark| said_quoted(line, mark, tidied);
        assert_eq!(after("Question mark."), "She called it “the end”?");
        assert_eq!(after(", and left."), "She called it “the end,” and left.");
    }
}

fn said_quoted(line: &'static str, mark: &'static str, tidied: bool) -> String {
    let mut s = Said::new(&[line, mark], Inside, PipelineConfig::default());
    say(&s.pipeline, 0);
    s.reads("She called it “the end.”");
    if tidied {
        s.answer();
    }
    say(&s.pipeline, 1);
    if !tidied {
        std::thread::sleep(Duration::from_millis(200));
    }
    s.page()
}

#[test]
fn an_unfinished_sentence_ending_in_a_quotation_reads_on() {
    let soon = Duration::from_millis(50);
    let config = || PipelineConfig { sentence_hold: soon, sentence_hold_speaking: soon, ..PipelineConfig::default() };
    for (placement, comma) in [(Inside, "She called it “the end,”"), (Logical, "She called it “the end”,")] {
        // The speaker pauses, and the recognizer puts no mark there.
        for (quotes, want) in [(QuoteStyle::default(), "She called it “the end” and left."), (QuoteStyle::Straight, "She called it \"the end\" and left.")] {
            let lines = vec![vec!["She called it the end"], vec!["She called it the end And", "She called it the end And left"]];
            let style = Style { quotes, ..Style::default() };
            let mut s = Said::heard_by(Box::new(super::hold::Stream::new(lines)), placement, PipelineConfig { style, ..config() });
            s.answer();
            say(&s.pipeline, 0);
            say(&s.pipeline, 1);
            s.reads(want);
            assert_eq!(s.page(), want, "{placement:?}");
        }

        // Or a comma.
        let mut s = Said::new(&["She called it the end,", "And left."], placement, config());
        s.answer();
        say(&s.pipeline, 0);
        s.reads(comma);
        say(&s.pipeline, 1);
        assert_eq!(s.page(), format!("{comma} and left."));
    }
}

#[test]
fn typed_once_and_in_straight_marks() {
    let mut s = Said::new(&[END, "Question mark."], Inside, typed_once());
    s.answer();
    say(&s.pipeline, 0);
    s.reads("She called it “the end.”");
    say(&s.pipeline, 1);
    assert_eq!(s.page(), "She called it “the end”?");

    let style = Style { quotes: QuoteStyle::Straight, ..Style::default() };
    let mut s = Said::new(&[END, ", And left."], Inside, PipelineConfig { style, ..PipelineConfig::default() });
    say(&s.pipeline, 0);
    s.reads(END);
    s.answer();
    s.reads("She called it \"the end.\"");
    say(&s.pipeline, 1);
    assert!(s.page().starts_with("She called it \"the end,\" "));
}

#[test]
fn in_the_pad() {
    let mut s = Said::new(&[END, "Question mark."], Inside, PipelineConfig { pad: true, ..PipelineConfig::default() });
    s.answer();
    let shows = |s: &Said, want: &str| {
        while !matches!(s.pipeline.events().recv_timeout(Duration::from_secs(10)).expect(want), Event::Pad(v) if v.text().trim_end() == want) {}
    };
    say(&s.pipeline, 0);
    shows(&s, "She called it “the end.”");
    say(&s.pipeline, 1);
    shows(&s, "She called it “the end”?");
}
