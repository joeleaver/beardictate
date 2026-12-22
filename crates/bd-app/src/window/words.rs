//! The special words page: names and invented words, and how hard the
//! ASR listens for them.

use std::rc::Rc;

use rinch::prelude::*;

use crate::settings::{Settings, SpecialWord, WordGroup};
use crate::ui::{Shared, change};

/// The recommended stretch of the boost slider, and its top. Below the
/// range names are missed (Nano finds 68 of the vocab bench's 88 at 1.5,
/// 74 at 2, 80 from 2.5); above it ordinary words start turning into them
/// (Nano, from 3.5, on 48 ordinary clips with 20 short made-up names
/// listed; none at 3, with Nemotron neither). Measured in
/// docs/research/2026-12-nano-dots.md ("0.1.30").
const BOOST_MAX: f64 = 5.0;
const BOOST_GOOD: (f64, f64) = (2.0, 3.0);

fn boost_slider(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let boost = Signal::new(f64::from(untracked(|| s.settings.get()).hotword_boost));
    let s = s.clone();
    let pct = |v: f64| v / BOOST_MAX * 100.0;
    let band = format!(
        "position: absolute; top: 0; height: 6px; border-radius: 3px; left: {:.1}%; width: {:.1}%; background: var(--rinch-color-teal-4, #63e6be);",
        pct(BOOST_GOOD.0),
        pct(BOOST_GOOD.1 - BOOST_GOOD.0)
    );
    let band_label = format!(
        "position: absolute; top: 9px; left: {:.1}%; width: {:.1}%; text-align: center;",
        pct(BOOST_GOOD.0),
        pct(BOOST_GOOD.1 - BOOST_GOOD.0)
    );
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 6px; padding-top: 14px; border-top: 1px solid var(--rinch-color-default-border);",
            div { style: "display: flex; justify-content: space-between; align-items: baseline;",
                Text { style: "font-weight: 600;", "How hard to listen for these words" }
                Text { size: "sm", color: "dimmed",
                    {move || match boost.get() {
                        v if v <= 0.0 => "off".to_string(),
                        v => format!("{v:.2}"),
                    }}
                }
            }
            Slider {
                min: Some(0.0),
                max: Some(BOOST_MAX),
                step: Some(0.25),
                value_signal: Some(boost),
                onchange: move |v: f64| {
                    boost.set(v);
                    change(&s, |st| st.hotword_boost = v as f32);
                },
            }
            div { style: "position: relative; height: 26px; font-size: 11px; color: var(--rinch-color-dimmed);",
                div { style: band }
                div { style: band_label, "recommended" }
                div { style: "position: absolute; top: 9px; left: 0;", "off" }
                div { style: "position: absolute; top: 9px; right: 0;", "strong" }
            }
            Text { size: "xs", color: "dimmed",
                "Higher catches more of your words, but past the recommended range it starts turning ordinary words into them. The replacements above work at any setting."
            }
        }
    }
}

/// Something of the settings, for a row to show: it changes only when that
/// does, so another setting changing doesn't write over what's being typed.
fn shown<T: Clone + Default + PartialEq + 'static>(s: &Shared, of: impl Fn(&Settings) -> Option<T> + 'static) -> Memo<T> {
    let settings = s.settings;
    // Nothing: the row is about to go.
    Memo::new(move || settings.with(|st| of(st).unwrap_or_default()))
}

/// A word being added: what's typed so far.
#[derive(Clone, Default, PartialEq)]
struct Adding {
    word: String,
    heard: String,
}

/// The page. Its rows are told apart by their place, and read what they
/// show: a row made anew whenever its word changed would take the keyboard
/// from the field just clicked, as leaving the last one saves it.
pub fn words(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    // The group whose delete button was pressed once: it asks to confirm.
    let confirm_delete: Signal<Option<usize>> = Signal::new(None);
    // What's typed in each group's "Add a word" fields, by the group's place:
    // kept here, as deleting a group makes the rows of the others anew.
    let adding: Signal<Vec<Adding>> = Signal::new(Vec::new());
    // Counts the groups deleted, to do that: a row's place is its for good.
    let deleted = Signal::new(0usize);
    let delete_group = move |s: &Shared, gi: usize| {
        confirm_delete.set(None);
        deleted.update(|n| *n += 1);
        adding.update(|a| {
            if gi < a.len() {
                a.remove(gi);
            }
        });
        change(s, |st| { st.word_groups.remove(gi); });
    };
    let list = s.clone();
    let count = shown(s, |st| Some(st.word_groups.len()));
    let add_group = {
        let s = s.clone();
        move || {
            change(&s, |st| {
                let n = st.word_groups.len() + 1;
                st.word_groups.push(WordGroup::new(&format!("Group {n}")));
            })
        }
    };
    rsx! {
        // Not checked for spelling: they're names no dictionary has.
        div { spellcheck: "false", style: "display: flex; flex-direction: column; gap: 14px;",
            Title { order: 3, "Special words" }
            Text { size: "sm", color: "dimmed",
                "Names and invented words. beardictate listens for each spelling, and replaces what it tends to hear instead. Group them by book or series and switch a whole group off when you're not writing it. Changes apply right away."
            }
            Text { size: "sm", color: "dimmed",
                "A spelling can have breaks in it: \u{201C}Best wishes,<new line>Ysolde\u{201D} types two lines (<enter> or \\n work too), and <paragraph> starts a new paragraph. Give it something to hear, such as \u{201C}sign off\u{201D}. Spaces at its start or end are typed too, even at the start of a line; <space> is one you can see."
            }
            for (gi, round) in (0..count.get()).map(|gi| (gi, deleted.get())) {
                let (ga, gb, gc, gd) = (list.clone(), list.clone(), list.clone(), list.clone());
                let words = list.clone();
                let name = shown(&list, move |st| Some(st.word_groups.get(gi)?.name.clone()));
                let enabled = shown(&list, move |st| Some(st.word_groups.get(gi)?.enabled));
                let count = shown(&list, move |st| Some(st.word_groups.get(gi)?.words.len()));
                let typed = move || adding.with(|a| a.get(gi).cloned().unwrap_or_default());
                let type_in = move |set: &dyn Fn(&mut Adding)| adding.update(|a| {
                    if a.len() <= gi {
                        a.resize(gi + 1, Adding::default());
                    }
                    set(&mut a[gi]);
                });
                let add = Rc::new({
                    let s = list.clone();
                    move || {
                        // Spaces at the ends are kept: a spelling may start or end with one.
                        let Adding { word, heard } = typed();
                        if word.trim().is_empty() {
                            return;
                        }
                        let mut w = SpecialWord::new(&word, &[]);
                        w.heard = split_heard(&heard);
                        change(&s, |st| st.word_groups[gi].words.push(w));
                        type_in(&|a| *a = Adding::default());
                    }
                });
                let (add1, add2, add3) = (add.clone(), add.clone(), add.clone());
                div { key: format!("{round}g{gi}"), style: "display: flex; flex-direction: column; gap: 8px; padding: 12px; border: 1px solid var(--rinch-color-default-border); border-radius: 8px;",
                    div { style: "display: flex; gap: 8px; align-items: center;",
                        Checkbox {
                            checked_fn: move || enabled.get(),
                            onchange: move || change(&ga, |st| st.word_groups[gi].enabled = !st.word_groups[gi].enabled),
                        }
                        TextInput {
                            value_fn: move || name.get(),
                            style: "flex: 1; font-weight: 600;",
                            onchange: move |v: String| {
                                let v = v.trim().to_string();
                                if !v.is_empty() {
                                    change(&gb, |st| st.word_groups[gi].name = v);
                                }
                            },
                        }
                        if confirm_delete.get() == Some(gi) {
                            Text { size: "sm", {move || format!("Delete {} word{}?", count.get(), if count.get() == 1 { "" } else { "s" })} }
                            Button { variant: "light", color: "red", size: "xs",
                                onclick: {let gc = gc.clone(); move || delete_group(&gc, gi)},
                                "Delete"
                            }
                            Button { variant: "subtle", size: "xs", onclick: move || confirm_delete.set(None), "Keep" }
                        } else {
                            ActionIcon {
                                variant: "subtle",
                                color: "red",
                                onclick: {let gd = gd.clone(); move || {
                                    if count.get() == 0 {
                                        delete_group(&gd, gi);
                                    } else {
                                        confirm_delete.set(Some(gi));
                                    }
                                }},
                                "×"
                            }
                        }
                    }
                    div { style: {move || format!("display: flex; flex-direction: column; gap: 6px; padding-left: 30px; {}", dimmed(enabled.get()))},
                        for wi in 0..count.get() {
                            let (a, b, c, d) = (words.clone(), words.clone(), words.clone(), words.clone());
                            let of = move |st: &Settings| st.word_groups.get(gi)?.words.get(wi).cloned();
                            let word = shown(&words, move |st| Some(of(st)?.word));
                            let heard = shown(&words, move |st| Some(of(st)?.heard.join(", ")));
                            let enabled = shown(&words, move |st| Some(of(st)?.enabled));
                            div { key: wi, style: "display: flex; gap: 8px; align-items: center;",
                                Checkbox {
                                    checked_fn: move || enabled.get(),
                                    onchange: move || change(&d, |st| {
                                        let w = &mut st.word_groups[gi].words[wi];
                                        w.enabled = !w.enabled;
                                    }),
                                }
                                TextInput {
                                    value_fn: move || word.get(),
                                    style: {move || format!("width: 180px; font-weight: 600; {}", dimmed(enabled.get()))},
                                    onchange: move |v: String| {
                                        if !v.trim().is_empty() {
                                            change(&a, |st| st.word_groups[gi].words[wi].word = v);
                                        }
                                    },
                                }
                                TextInput {
                                    value_fn: move || heard.get(),
                                    placeholder: "heard as (separate with commas)",
                                    style: {move || format!("flex: 1; min-width: 0; {}", dimmed(enabled.get()))},
                                    onchange: move |v: String| change(&b, |st| st.word_groups[gi].words[wi].heard = split_heard(&v)),
                                }
                                ActionIcon {
                                    variant: "subtle",
                                    color: "red",
                                    onclick: move || change(&c, |st| { st.word_groups[gi].words.remove(wi); }),
                                    "×"
                                }
                            }
                        }
                        div { style: "display: flex; gap: 8px; align-items: center;",
                            div { style: "width: 20px; flex-shrink: 0;" }
                            TextInput {
                                placeholder: "Add a word",
                                style: "width: 180px; flex-shrink: 0;",
                                value_fn: move || typed().word,
                                oninput: move |v: String| type_in(&|a| a.word = v.clone()),
                                onsubmit: move || add1(),
                            }
                            TextInput {
                                placeholder: "heard as… (optional)",
                                style: "flex: 1; min-width: 0;",
                                value_fn: move || typed().heard,
                                oninput: move |v: String| type_in(&|a| a.heard = v.clone()),
                                onsubmit: move || add2(),
                            }
                            Button { variant: "light", size: "xs", onclick: move || add3(), "Add" }
                        }
                    }
                }
            }
            div {
                Button { variant: "default", onclick: add_group, "New group" }
            }
            {boost_slider(__scope, s)}
        }
    }
}

/// What's switched off is shown faded.
fn dimmed(enabled: bool) -> &'static str {
    if enabled { "" } else { "opacity: 0.5;" }
}

/// "a, b ,c" → ["a", "b", "c"], dropping empty entries.
fn split_heard(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect()
}
