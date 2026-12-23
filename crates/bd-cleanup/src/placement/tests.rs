use bd_core::PunctuationPlacement::{self, Inside, Logical};

use super::{comma_goes_inside, place};

/// Curly double text in the other styles' marks (apostrophes stay `'`).
fn restyle(text: &str, [open, close, inner_open, inner_close]: [char; 4]) -> String {
    text.chars()
        .map(|c| match c {
            '“' => open,
            '”' => close,
            '‘' => inner_open,
            '’' => inner_close,
            c => c,
        })
        .collect()
}

const STYLES: [[char; 4]; 4] = [['“', '”', '‘', '’'], ['‘', '’', '“', '”'], ['"', '"', '\'', '\''], ['\'', '\'', '"', '"']];

/// Checks each (before, after) once and again on its own result.
#[track_caller]
fn check(placement: PunctuationPlacement, names: &[&str], cases: &[(&str, &str)]) {
    let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    for (before, after) in cases {
        assert_eq!(place("", before, placement, &names), *after, "{before}");
        assert_eq!(place("", after, placement, &names), *after, "again: {after}");
    }
}

/// [`check`] in all four quote styles.
#[track_caller]
fn check_styles(placement: PunctuationPlacement, cases: &[(&str, &str)]) {
    for style in STYLES {
        let cases: Vec<(String, String)> = cases.iter().map(|(b, a)| (restyle(b, style), restyle(a, style))).collect();
        let cases: Vec<(&str, &str)> = cases.iter().map(|(b, a)| (b.as_str(), a.as_str())).collect();
        check(placement, &[], &cases);
    }
}

#[test]
fn inside_moves_them_in() {
    check_styles(
        Inside,
        &[
            ("She called it “the end”.", "She called it “the end.”"),
            ("“To the river”, he said. “Now”.", "“To the river,” he said. “Now.”"),
            ("The “end”, the “start” (the “middle”.)", "The “end,” the “start” (the “middle.”)"),
            ("“To the river,” he said.", "“To the river,” he said."),
            ("“Go”; he left “now”: “so”?", "“Go”; he left “now”: “so”?"),
            ("It's “don't”.\n\nThe dogs' “bowl”, too.", "It's “don't.”\n\nThe dogs' “bowl,” too."),
            ("In “1984”, he left.", "In “1984,” he left."),
            // Nested: inside both.
            ("“He told me ‘go home’”.", "“He told me ‘go home.’”"),
            ("“He told me ‘go home’.”", "“He told me ‘go home.’”"),
            ("“He told me ‘go home’”, she said.", "“He told me ‘go home,’” she said."),
        ],
    );
}

#[test]
fn inside_never_doubles_up() {
    check_styles(
        Inside,
        &[
            ("He yelled “Stop!”. She ran.", "He yelled “Stop!” She ran."),
            ("He asked “Why?”.", "He asked “Why?”"),
            ("He said “I thought…”.", "He said “I thought…”"),
            ("He said “I thought...”.", "He said “I thought...”"),
            ("“Go home.”.", "“Go home.”"),
            ("“Go home,”, he said.", "“Go home,” he said."),
            ("“Go home.”, he said.", "“Go home,” he said."),
            ("He said “go home,”.", "He said “go home.”"),
            // The comma may be a list's.
            ("“Who?”, “What?”, and “I…”, he said.", "“Who?”, “What?”, and “I…”, he said."),
            ("“I thought...”, he said.", "“I thought...”, he said."),
            ("“I was—”, she said.", "“I was—”, she said."),
        ],
    );
}

#[test]
fn inside_leaves_other_marks_alone() {
    check(
        Inside,
        &[],
        &[
            ("", ""),
            (".", "."),
            ("”", "”"),
            ("“”.", "“”."),
            ("the “.45”.", "the “.45.”"),
            ("the marks “.”, “,”, and “?”.", "the marks “.”, “,”, and “?”."),
            ("a \".45 caliber\" gun", "a \".45 caliber\" gun"),
            ("“wait”... no", "“wait”... no"),
            ("the “x”.5 point", "the “x”.5 point"),
            // Abbreviations keep theirs.
            ("“Acme Inc.”, he said.", "“Acme Inc.,” he said."),
            ("At “5 a.m.”, he left “the U.S.”.", "At “5 a.m.,” he left “the U.S.”"),
            ("“Harry S.”, he said.", "“Harry S.,” he said."),
            ("“Plan B.”, he said.", "“Plan B,” he said."),
            // Feet and inches.
            ("He's 6'2\", she said.", "He's 6'2\", she said."),
            ("\"He's 6'2\", tops,\" she said.", "\"He's 6'2\", tops,\" she said."),
        ],
    );
}

#[test]
fn apostrophes_are_not_closing_marks() {
    check(
        Inside,
        &[],
        &[
            ("It was the dogs', not mine.", "It was the dogs', not mine."),
            ("It was the dogs’, not mine.", "It was the dogs’, not mine."),
            ("'Tis the dogs', not mine.", "'Tis the dogs', not mine."),
            ("Get 'em, in the '90s, for the boys'.", "Get 'em, in the '90s, for the boys'."),
            ("Rock 'n', well, roll.", "Rock 'n', well, roll."),
            ("“It was the dogs’”.", "“It was the dogs’.”"),
            // The one that can't be an apostrophe closes.
            ("‘The dogs’ dinner is home’, he said.", "‘The dogs’ dinner is home,’ he said."),
            ("'The dogs' dinner is home', he said.", "'The dogs' dinner is home,' he said."),
            ("‘Goin’ home’, he said.", "‘Goin’ home,’ he said."),
            // It could be one, or either could: left.
            ("‘I fed the dogs’, he said.", "‘I fed the dogs’, he said."),
            ("‘Give me tha’, mate’, he said.", "‘Give me tha’, mate’, he said."),
            ("‘I fed the dogs’, said the boys’ mother.", "‘I fed the dogs’, said the boys’ mother."),
        ],
    );
}

#[test]
fn logical_moves_them_out_of_fragments() {
    check_styles(
        Logical,
        &[
            ("She called it “the end.”", "She called it “the end”."),
            ("She called it “the end,” and left.", "She called it “the end”, and left."),
            ("He was called “the bear.” She ran.", "He was called “the bear”. She ran."),
            ("The word “river,” to him, means “home.”", "The word “river”, to him, means “home”."),
            ("He knew it as “The Big River.”", "He knew it as “The Big River”."),
            ("They call it “plan B.”", "They call it “plan B”."),
            ("It was the “version 2.5.”", "It was the “version 2.5”."),
            ("“She called it ‘the end.’”", "“She called it ‘the end’.”"),
            ("He called it “the ‘end.’”", "He called it “the ‘end’”."),
            ("She called it “the end”.", "She called it “the end”."),
            ("They nicknamed him “the bear.”", "They nicknamed him “the bear”."),
            ("She called him “sir,” and he noted it.", "She called him “sir”, and he noted it."),
        ],
    );
}

#[test]
fn logical_leaves_dialog_and_doubt() {
    let same = [
        "“To the river,” he said.",
        "He said, “Go home.”",
        "He said “go home.”",
        "“Well,” he said, “to the river.”",
        "He told her “go home.”",
        "He called “come back.”",
        "He called out to her “come back.”",
        "He called the dog and shouted “come here.”",
        "She called it “the end,” he said.",
        "She called him “sir,” he noted.",
        "She called him “sir,”",
        "She called softly “come back.”",
        "A boy named Tom mumbled “go home.”",
        "The mean old man barked “get out.”",
        "She called the boy “come here.”",
        "“Go home.”",
        "Some say “perhaps.”",
        "He called it “the end. I mean it.”",
        "He called it “the end...”",
        "He called it “the end?”",
        "He came at the “5 a.m.”",
        "He called it “one two three four five six seven eight nine.”",
        "“To the river”, he said.",
        "“Go,” he said.\n\n“Now.”",
        "He called it “”.",
    ];
    check_styles(Logical, &same.map(|s| (s, s)));
}

#[test]
fn an_open_quotation_carries_over_paragraphs_and_segments() {
    let place = |context: &str, text: &str, placement| place(context, text, placement, &[]);
    assert_eq!(place("", "“We ran.\n\n“Then we swam”.", Inside), "“We ran.\n\n“Then we swam.”");
    assert_eq!(place("", "“We ran.\n\nThen we swam”.", Inside), "“We ran.\n\nThen we swam.”");
    // Opened in the text before, in every style.
    for [open, close, ..] in STYLES {
        let context = format!("He said, {open}We went");
        assert_eq!(place(&context, &format!("home{close}, and left."), Inside), format!("home,{close} and left."));
        assert_eq!(place(&context, &format!("{close}. Then he left."), Inside), format!(".{close} Then he left."));
        assert_eq!(place(&format!("{context}."), &format!("{close}. Then."), Inside), format!("{close} Then."));
        let context = format!("She called it {open}the");
        assert_eq!(place(&context, &format!("end,{close} and left."), Logical), format!("end{close}, and left."));
        // The text before is typed already.
        assert_eq!(place(&format!("{context} end{close}"), &format!(", and {open}so{close}."), Inside), format!(", and {open}so.{close}"));
        assert_eq!(place(&format!("{context} end,"), &format!("{close}. So."), Inside), format!("{close}. So."));
    }
    // Still open at the end of the paragraph or text: an apostrophe.
    for text in ["‘I was only jokin’, mate.\n\n‘Then he left.’", "“'Ave you been drinkin', mate?”", "“'E was drinkin', mate.”", "“'Course it's the dogs', mate.”"] {
        assert_eq!(place("", text, Inside), text);
    }
    assert_eq!(place("‘It was", "the girls’, not ours.", Inside), "the girls’, not ours.");
    // Nothing open before: an apostrophe.
    assert_eq!(place("It was", "the dogs', not mine.", Inside), "the dogs', not mine.");
    assert_eq!(place("‘Go.’ It was", "the dogs’, not mine.", Inside), "the dogs’, not mine.");
}

#[test]
fn a_comma_after_an_abbreviation_goes_where_the_setting_puts_it() {
    for [open, close, ..] in STYLES {
        let inside = |lead: &str, after, placement| comma_goes_inside(&format!("{lead} {open}the U.S."), &close.to_string(), after, placement);
        for (lead, after) in [("He wrote", " and left."), ("She called it", " he said."), ("She called it", " and left."), ("She called it", "")] {
            assert!(inside(lead, after, Inside));
            assert_eq!(inside(lead, after, Logical), (lead, after) != ("She called it", " and left."), "{lead}{after}");
        }
    }
}

#[test]
fn special_words_keep_their_marks() {
    let names = ["\"Big\", Inc", "Dept. 9", "the Dogs'", "Zed.", "Nobody"];
    check(
        Inside,
        &names,
        &[
            ("He joined “Big”, Inc today.", "He joined “Big”, Inc today."),
            ("‘He fed the Dogs’, he said.", "‘He fed the Dogs’, he said."),
            ("“Zed.”, he said.", "“Zed.,” he said."),
            ("“Nobody”, he said.", "“Nobody,” he said."),
        ],
    );
    check(Logical, &names, &[("They call it “Zed.”", "They call it “Zed.”"), ("They call it “Dept. 9.”", "They call it “Dept. 9”.")]);
}

/// Every short text of these characters, in every style: placing twice is
/// placing once, only commas and periods change, and none is added.
#[test]
fn any_short_text_is_placed_once_and_keeps_its_words() {
    let alphabet = ['s', ' ', '“', '”', '’', ',', '.'];
    let stops = |c: &char| matches!(c, ',' | '.');
    for style in [STYLES[0], STYLES[3]] {
        for n in 0..alphabet.len().pow(6) {
            let text: String = std::iter::successors(Some(n), |n| Some(n / alphabet.len())).take(6).map(|n| alphabet[n % alphabet.len()]).collect();
            let text = restyle(&format!("the {text}"), style);
            for placement in [Inside, Logical] {
                let once = place("", &text, placement, &[]);
                assert_eq!(place("", &once, placement, &[]), once, "{text}");
                let rest = |t: &str| t.chars().filter(|c| !stops(c)).collect::<String>();
                assert_eq!(rest(&once), rest(&text), "{text}");
                let count = |t: &str| t.chars().filter(stops).count();
                assert!(count(&once) <= count(&text), "{text} -> {once}");
                assert!(placement == Inside || count(&once) == count(&text), "{text} -> {once}");
            }
        }
    }
}
