//! The guarded pipeline around a scripted backend.

use bd_core::{Cleanup, CleanupRequest, Style};

use super::*;

/// Replies with canned answers and records what it was asked.
struct Scripted {
    replies: Vec<String>,
    seen: Vec<Vec<ChatMessage>>,
}

impl ChatBackend for Scripted {
    fn complete(&mut self, messages: &[ChatMessage], _max_tokens: usize) -> Result<Completion, CleanupError> {
        self.seen.push(messages.to_vec());
        Ok(Completion { text: self.replies.remove(0), stats: None })
    }
}

fn guarded(replies: &[&str]) -> GuardedCleanup<Scripted> {
    let backend = Scripted { replies: replies.iter().map(|s| s.to_string()).collect(), seen: Vec::new() };
    GuardedCleanup::new(backend, "generic-v1").unwrap()
}

fn req<'a>(raw: &'a str, style: &'a Style) -> CleanupRequest<'a> {
    CleanupRequest { context: "", raw, style, names: &[] }
}

#[test]
fn accepted_output_is_used() {
    let style = Style::default();
    let mut c = guarded(&["<think>\n\n</think>\n\n“Get down,” Tom hissed.  "]);
    let out = c.clean(&req("get down um Tom hissed", &style)).unwrap();
    assert_eq!(out, "“Get down,” Tom hissed.");
    let last = c.last_outcome().unwrap();
    assert!(!last.fell_back());
    assert!(c.backend_mut().seen[0][1].content.contains("get down um Tom hissed"));
}

#[test]
fn rejected_output_falls_back_to_the_input() {
    let style = Style::default();
    let mut c = guarded(&["Tom whispered, “Get down.”"]);
    let raw = "“get down” Tom hissed";
    let outcome = c.clean_detailed(&req(raw, &style)).unwrap();
    assert_eq!(outcome.text, raw);
    assert!(outcome.fell_back());
    assert_eq!(outcome.model_output.as_deref(), Some("Tom whispered, “Get down.”"));
}

#[test]
fn segments_without_words_skip_the_model() {
    let style = Style::default();
    let mut c = guarded(&[]);
    for raw in ["", "\n\n", "“"] {
        let outcome = c.clean_detailed(&req(raw, &style)).unwrap();
        assert_eq!(outcome.text, raw);
        assert!(outcome.verdict.is_none());
    }
    assert!(c.backend_mut().seen.is_empty());
}

#[test]
fn unknown_template_is_an_error() {
    let backend = Scripted { replies: vec![], seen: vec![] };
    assert!(matches!(GuardedCleanup::new(backend, "nope"), Err(CleanupError::UnknownTemplate(_))));
}

#[test]
fn finalize_tidies_answers() {
    let cases: &[(&str, &str, &str)] = &[
        ("he left", "He left.\n", "He left."),
        ("he left", "  He left.", "He left."),
        ("he left", "\n\n\n“He left.”", "\n\n“He left.”"),
        ("he left", "\nHe left.", "\nHe left."),
        ("he left", "Answer: He left.", "He left."),
        ("he left", "Answer:\n\nHe left.", "\n\nHe left."),
        ("he left", "```\nHe left.\n```", "He left."),
        ("he left", "<think>hmm</think>He left.", "He left."),
        // A whole answer echoed in straight quotes is unwrapped, unless the
        // input had them or the quotes are dialog inside the answer.
        ("he left", "\"He left.\"", "He left."),
        ("\"he left\"", "\"He left.\"", "\"He left.\""),
        ("hi he said bye", "\"Hi,\" he said. \"Bye.\"", "\"Hi,\" he said. \"Bye.\""),
        ("he left", "<think>never closed", ""),
        // Breaks the command pass put at the edges survive the model.
        ("\n\nhe left", "He left.", "\n\nHe left."),
        ("he left\n\n", "He left.", "He left.\n\n"),
        ("\n\n", "", "\n\n"),
    ];
    for (raw, answer, expected) in cases {
        assert_eq!(finalize(raw, answer), *expected, "{raw:?} / {answer:?}");
    }
}

#[test]
fn budget_grows_with_input() {
    assert!(max_new_tokens("") >= 32);
    assert!(max_new_tokens(&"word ".repeat(40)) > 100);
}

#[test]
fn a_miscopied_word_is_repaired_not_thrown_away() {
    let style = Style::default();
    let mut c = guarded(&["He said, \"Oh yes, it is came.\""]);
    let outcome = c.clean_detailed(&req("he said, oh yes, it is coming.", &style)).unwrap();
    assert_eq!(outcome.text, "He said, \u{201C}Oh yes, it is coming.\u{201D}");
    assert!(!outcome.fell_back());
    assert!(!outcome.verdict.as_ref().unwrap().is_accepted());
    assert_eq!(outcome.repair.unwrap().restored, [("came".to_string(), "coming".to_string())]);
}

#[test]
fn a_misheard_special_word_may_be_respelled_and_nothing_else() {
    let style = Style::default();
    let names = vec!["Teskar".to_string(), "Elba".to_string()];
    let raw = "um desk car said hello";
    let mut c = guarded(&["Teskar said hello.", "Teskar said goodbye."]);
    let request = CleanupRequest { context: "", raw, style: &style, names: &names };
    let outcome = c.clean_detailed(&request).unwrap();
    assert_eq!(outcome.text, "Teskar said hello.");
    assert_eq!(outcome.respelled.len(), 1);
    // A fix plus a changed word: the segment falls back to what was said.
    let outcome = c.clean_detailed(&request).unwrap();
    assert!(outcome.respelled.is_empty() && outcome.fell_back());
    assert_eq!(outcome.text, raw);
    // A name that doesn't sound like what was said is never allowed.
    let mut c = guarded(&["Elba was I."]);
    let request = CleanupRequest { context: "", raw: "able was I", style: &style, names: &names };
    assert_eq!(c.clean_detailed(&request).unwrap().text, "Able was I.");
}

#[test]
fn commas_and_periods_go_where_the_style_puts_them() {
    use bd_core::PunctuationPlacement;
    let inside = Style::default();
    let logical = Style { punctuation: PunctuationPlacement::Logical, ..Style::default() };
    let raw = "she called it the end and left";
    let answers = ["She called it “the end”, and left.", "She called it “the end,” and left."];
    for (style, want) in [(&inside, answers[1]), (&logical, answers[0])] {
        for answer in answers {
            let outcome = guarded(&[answer]).clean_detailed(&req(raw, style)).unwrap();
            assert_eq!(outcome.text, want);
            // What the model wrote is still reported.
            assert_eq!(outcome.model_output.as_deref(), Some(answer));
        }
    }
    // An answer the same as the dictation is placed too; a dictation used
    // because the answer was rejected is not.
    let raw = "She called it “the end”.";
    assert_eq!(guarded(&[raw]).clean_detailed(&req(raw, &inside)).unwrap().text, "She called it “the end.”");
    let outcome = guarded(&["He named it the finish."]).clean_detailed(&req(raw, &inside)).unwrap();
    assert!(outcome.fell_back());
    assert_eq!(outcome.text, raw);
    // A repaired answer is placed; so are straight marks made curly.
    let outcome = guarded(&["He said, \"it is came\"."]).clean_detailed(&req("he said, it is coming.", &inside)).unwrap();
    assert!(outcome.repair.is_some());
    assert_eq!(outcome.text, "He said, “it is coming.”");
}
