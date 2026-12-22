//! The Writing page: what you can say, tidying, quotation marks, paragraphs,
//! punctuation, numbers, spelling and pauses.

use rinch::prelude::*;

use super::modes::switches;
use super::sentence_wait::sentence_wait;
use super::spelling::spelling;
use crate::models;
use crate::settings::{Punctuation, QuoteMarks, Settings};
use crate::ui::{Shared, change};
use bd_commands::NumberStyle;

pub(super) fn writing(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let switches = switches(__scope, s);
    let quotes = quotation_marks(__scope, s);
    let paragraphs = paragraphs(__scope, s);
    let spoken = toggle(__scope, s, "Type punctuation marks when I say them", "For example, “comma” or “question mark”. Turn this off to type the words.", |_| true, |st| &mut st.spoken_punctuation);
    let numbers = numbers(__scope, s);
    let spelling = spelling(__scope, s);
    let wait = sentence_wait(__scope, s);
    let join = toggle(__scope, s, "Allow short pauses within a list item", "Turn this off to start a new item at every pause.", |_| true, |st| &mut st.list_join_pauses);
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            Title { order: 3, "Writing" }
            div {
                Button { variant: "light", size: "xs", onclick: || crate::ui::open_help("commands"), "What you can say" }
            }
            {switches}
            {quotes}
            {paragraphs}
            div { style: GROUP,
                Text { style: HEADING, "Spoken punctuation" }
                {spoken}
            }
            {numbers}
            {spelling}
            div { style: GROUP,
                Text { style: HEADING, "Pauses and lists" }
                {wait}
                {join}
            }
        }
    }
}

const GROUP: &str = "display: flex; flex-direction: column; gap: 8px;";
const HEADING: &str = "font-weight: 600;";

fn quotation_marks(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let marks = |scope: &mut RenderScope, label, value| radio(scope, s, "quote-marks", label, "", value, |st| &mut st.quote_marks);
    let (m1, m2) = (marks(__scope, "“Double”", QuoteMarks::Double), marks(__scope, "‘Single’", QuoteMarks::Single));
    let shape = |scope: &mut RenderScope, label, curly| radio(scope, s, "curly", label, "", curly, |st| &mut st.curly_quotes);
    let c1 = shape(__scope, "Curly: “like this” and ‘like this’", true);
    let c2 = shape(__scope, "Straight: \"like this\" and 'like this'", false);
    let punctuation = |scope: &mut RenderScope, label, value| radio(scope, s, "punctuation", label, "", value, |st| &mut st.punctuation);
    let p1 = punctuation(__scope, "Always inside: she called it “the end.”", Punctuation::Inside);
    let p2 = punctuation(__scope, "Inside only in dialog: she called it “the end”.", Punctuation::Logical);
    let run_on = |scope: &mut RenderScope, label, example, close| radio(scope, s, "run-on", label, example, close, |st| &mut st.close_continued_speech);
    let r1 = run_on(__scope, "Start the new paragraph with a quotation mark", "“We went to the river. ¶ “Then it rained.”", false);
    let r2 = run_on(__scope, "Also put one at the end of the first paragraph", "“We went to the river.” ¶ “Then it rained.”", true);
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            div { style: GROUP,
                Text { style: HEADING, "Quotation marks" }
                {m1} {m2}
            }
            div { style: GROUP,
                Text { style: HEADING, "Quotation mark shape" }
                {c1} {c2}
            }
            div { style: GROUP,
                Text { style: HEADING, "Commas and periods next to a closing quotation mark" }
                {p1} {p2}
            }
            div { style: GROUP,
                Text { style: HEADING, "When dialog continues into a new paragraph" }
                {r1} {r2}
            }
        }
    }
}

fn paragraphs(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let command = toggle(__scope, s, "When I say “new paragraph”", "Also starts a new line when you say “new line”. Turn this off to type the words.", |_| true, |st| &mut st.paragraph_on_command);
    // The model starts these two, and knows who speaks only with Dialog.
    let speaker = toggle(__scope, s, "When a different character speaks", "Needs Dialog.", |st| st.tidy && st.dialog, |st| &mut st.paragraph_on_speaker);
    let topic = toggle(__scope, s, "When the topic, place or time changes", "Needs Tidy up.", |st| st.tidy, |st| &mut st.paragraph_on_topic);
    let pause = toggle(__scope, s, "After a long pause", "", |_| true, |st| &mut st.paragraph_on_pause);
    let space = |scope: &mut RenderScope, label, description, blank| radio(scope, s, "breaks", label, description, blank, |st| &mut st.blank_line_paragraphs);
    let b1 = space(__scope, "Blank line", "", true);
    let b2 = space(__scope, "No blank line", "Choose this if your editor adds the space.", false);
    let (settings, states) = (s.settings, s.models.states);
    // Hidden, not disabled, with a model that's never told: the engine
    // ignores it then, and it's kept for another model.
    let topics = move || settings.with(|st| states.with(|m| models::told_about_topics(&st.cleanup, m)));
    let s = s.clone();
    let set_pause = move |v: String| {
        if let Ok(secs) = v.parse::<f32>() {
            change(&s, |st| st.pause_paragraph_secs = secs);
        }
    };
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            div { style: GROUP,
                Text { style: HEADING, "Start a new paragraph" }
                {command}
                {speaker}
                div { style: {move || if topics() { "" } else { "display: none;" }}, {topic} }
                {pause}
                div { style: {move || if settings.with(|st| st.paragraph_on_pause) { "padding-left: 28px; max-width: 260px;" } else { "display: none;" }},
                    Select {
                        data: vec![
                            SelectOption::new("2", "2 seconds"),
                            SelectOption::new("3", "3 seconds"),
                            SelectOption::new("4", "4 seconds"),
                            SelectOption::new("6", "6 seconds"),
                        ],
                        value_fn: move || format!("{}", settings.with(|st| st.pause_paragraph_secs.round() as u32)),
                        onchange: set_pause,
                    }
                }
            }
            div { style: GROUP,
                Text { style: HEADING, "Space between paragraphs" }
                {b1} {b2}
            }
        }
    }
}

fn numbers(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let style = |scope: &mut RenderScope, label, description, value| radio(scope, s, "numbers", label, description, value, |st| &mut st.numbers);
    let n1 = style(__scope, "Always words", "“twenty-five people”. Say “numeral” before a number to get digits.", NumberStyle::AsSaid);
    let n2 = style(__scope, "Mostly words", "Digits for money, percentages, times with a.m. or p.m., dates, and most numbers over one hundred (“three hundred” stays in words).", NumberStyle::StyleGuide);
    rsx! {
        div { style: GROUP,
            Text { style: HEADING, "Numbers" }
            {n1} {n2}
        }
    }
}

/// A checkbox for a setting (`field`, read from a copy, so that it's named
/// once), disabled while `applies` says it does nothing.
fn toggle(
    __scope: &mut RenderScope,
    s: &Shared,
    label: &'static str,
    description: &'static str,
    applies: fn(&Settings) -> bool,
    field: fn(&mut Settings) -> &mut bool,
) -> NodeHandle {
    let settings = s.settings;
    let s = s.clone();
    rsx! {
        Checkbox {
            label: label,
            description: description,
            disabled: {move || !settings.with(applies)},
            checked_fn: move || *field(&mut settings.get()),
            onchange: {let s = s.clone(); move || change(&s, |st| {
                let on = field(st);
                *on = !*on;
            })},
        }
    }
}

/// One of the choices, by `name`, for a setting.
fn radio<T: Copy + PartialEq + 'static>(
    __scope: &mut RenderScope,
    s: &Shared,
    name: &'static str,
    label: &'static str,
    description: &'static str,
    value: T,
    field: fn(&mut Settings) -> &mut T,
) -> NodeHandle {
    let settings = s.settings;
    let s = s.clone();
    rsx! {
        Radio {
            name: name,
            label: label,
            description: description,
            checked_fn: move || *field(&mut settings.get()) == value,
            onchange: move || change(&s, |st| *field(st) = value),
        }
    }
}
