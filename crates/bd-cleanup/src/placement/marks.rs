//! Which quote marks open, which close, and which are apostrophes.

/// What a character is to a quotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Anything else, apostrophes and doubtful marks included.
    Plain,
    Open,
    /// With the index of its opening mark, if it's in the same paragraph.
    Close(Option<usize>),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    pub c: char,
    pub role: Role,
    /// Part of a special word.
    pub own: bool,
}

impl Glyph {
    pub fn is_close(&self) -> bool {
        matches!(self.role, Role::Close(_))
    }

    /// A comma or period that isn't a special word's own.
    pub fn is_stop(&self) -> bool {
        matches!(self.c, ',' | '.') && !self.own
    }
}

/// The pairs of marks. A curly `’` only closes a `‘`, so that `'` beside
/// them is an apostrophe.
const PAIRS: &[(char, char)] = &[('\u{201C}', '\u{201D}'), ('\u{2018}', '\u{2019}'), ('"', '"'), ('\'', '\'')];

pub(super) fn is_closing(c: char) -> bool {
    PAIRS.iter().any(|(_, close)| *close == c)
}

/// Words written with an apostrophe in front.
const ELIDED_START: &[&str] = &[
    "tis", "twas", "twere", "twill", "twould", "em", "er", "im", "cause", "cos", "coz", "til", "till", "bout", "round", "n", "neath", "tween",
    "nother", "ere", "gainst", "fraid", "kay", "sup", "cuz",
];

/// Words written with an apostrophe behind, beside plurals and `-in'`.
const ELIDED_END: &[&str] = &["o", "th", "an", "n", "t", "wi", "ol", "mo", "po", "lil"];

/// Abbreviations that keep their period, beside those with one inside.
const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "st", "jr", "sr", "inc", "ltd", "co", "corp", "vs", "etc", "prof", "gen", "capt", "sgt", "lt", "col", "rev", "esq",
    "ave", "blvd", "dept", "approx",
];

/// `context` and `text` as one run of glyphs, and where `text` starts.
pub(super) fn read(context: &str, text: &str, names: &[String]) -> (Vec<Glyph>, usize) {
    let mut chars: Vec<char> = context.chars().collect();
    if starts_apart(text) && chars.last().is_some_and(|c| !c.is_whitespace()) {
        chars.push(' ');
    }
    let start = chars.len();
    chars.extend(text.chars());
    let own = special_words(&chars, names);
    let mut glyphs: Vec<Glyph> = chars.into_iter().zip(own).map(|(c, own)| Glyph { c, role: Role::Plain, own }).collect();
    for &(open, close) in PAIRS {
        pair(&mut glyphs, open, close);
    }
    (glyphs, start)
}

/// Whether a space goes between the context and `text`: not before a mark
/// that belongs to what came before.
fn starts_apart(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), next) if is_closing(c) => next.is_some_and(char::is_alphanumeric),
        (Some(c), _) => !c.is_whitespace() && !",.;:!?\u{2026})]}\u{2014}\u{2013}-".contains(c),
        _ => false,
    }
}

/// Which characters belong to a special word that has a quote mark, comma or
/// period of its own, whichever way its marks face.
fn special_words(chars: &[char], names: &[String]) -> Vec<bool> {
    let fold = |c: char| match c {
        '\u{201C}' | '\u{201D}' => '"',
        '\u{2018}' | '\u{2019}' => '\'',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    let folded: Vec<char> = chars.iter().map(|c| fold(*c)).collect();
    let mut own = vec![false; chars.len()];
    for name in names {
        let name: Vec<char> = name.trim().chars().map(fold).collect();
        if !name.iter().any(|c| c.is_alphanumeric()) || !name.iter().any(|c| "\"',.".contains(*c)) {
            continue;
        }
        for (at, span) in folded.windows(name.len()).enumerate() {
            let end = at + name.len();
            let inside_a_word = |edge: usize| edge > 0 && edge < folded.len() && folded[edge - 1].is_alphanumeric() && folded[edge].is_alphanumeric();
            if span == name && !inside_a_word(at) && !inside_a_word(end) {
                own[at..end].fill(true);
            }
        }
    }
    own
}

/// Gives the `open` and `close` marks their roles.
fn pair(glyphs: &mut [Glyph], open: char, close: char) {
    // A closing curly double mark is never anything else, whether or not
    // its opening one is in sight.
    let sure = close == '\u{201D}';
    let mut opened: Option<usize> = None;
    let mut found: Vec<usize> = Vec::new();
    for i in 0..=glyphs.len() {
        let opens = i < glyphs.len() && !glyphs[i].own && glyphs[i].c == open && is_opening(glyphs, i);
        if i == glyphs.len() || opens || glyphs[i].c == '\n' {
            if let Some(at) = opened.take()
                && let Some(end) = closing(glyphs, at, &found)
            {
                glyphs[at].role = Role::Open;
                glyphs[end].role = Role::Close(Some(at));
            }
            found.clear();
        }
        if opens {
            glyphs[i].role = Role::Open;
            opened = Some(i);
        } else if i < glyphs.len() && glyphs[i].c == close && !glyphs[i].own {
            if sure {
                glyphs[i].role = Role::Close(opened.take());
            } else if glyphs.get(i + 1).is_none_or(|n| !n.c.is_alphanumeric()) {
                found.push(i);
            }
        }
    }
}

/// Whether the mark at `i`, which can open, does.
fn is_opening(glyphs: &[Glyph], i: usize) -> bool {
    let c = glyphs[i].c;
    if c == '\u{201C}' {
        return true;
    }
    if c != '"' && has_elided_start(glyphs, i) {
        return false;
    }
    if c == '\u{2018}' {
        return true;
    }
    let Some(next) = glyphs.get(i + 1).map(|g| g.c).filter(|n| !n.is_whitespace()) else { return false };
    match i.checked_sub(1).map(|p| glyphs[p].c) {
        None => true,
        Some(p) if p.is_whitespace() || "([{\u{201C}\u{2018}".contains(p) => true,
        Some(p) => "\u{2014}\u{2013}-\"'".contains(p) && next.is_alphanumeric(),
    }
}

/// 'tis, 'em, '69, the '90s.
fn has_elided_start(glyphs: &[Glyph], i: usize) -> bool {
    let word: String = glyphs[i + 1..].iter().map(|g| g.c).take_while(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let year = word.strip_suffix('s').unwrap_or(&word);
    ELIDED_START.contains(&word.as_str()) || (year.len() == 2 && year.bytes().all(|b| b.is_ascii_digit()))
}

/// Which of the marks `found` after the opening one at `open` closes it, if
/// that's plain: the first right after a mark (“…home.’”), or the only one
/// after a word it can't be the apostrophe of. The quotation may go on past
/// this text, so being the only one there is isn't enough, but for `"`.
fn closing(glyphs: &[Glyph], open: usize, found: &[usize]) -> Option<usize> {
    let sure: Vec<usize> = found.iter().copied().filter(|&i| !may_be_apostrophe(glyphs, open, i)).collect();
    if glyphs[open].c == '"' {
        return sure.first().copied().or(if let [only] = found { Some(*only) } else { None });
    }
    match sure[..] {
        [only] => Some(only),
        _ => sure.into_iter().find(|&i| ",.;:?!\u{2026}".contains(glyphs[i - 1].c)),
    }
}

/// The dogs' dinner, goin', o', 6' 2". A number quoted by itself (‘1984’)
/// is no measurement.
fn may_be_apostrophe(glyphs: &[Glyph], open: usize, i: usize) -> bool {
    if glyphs[i - 1].c.is_ascii_digit() {
        return !glyphs[open + 1..i].iter().all(|g| g.c.is_ascii_digit());
    }
    let word = word_before(&glyphs[..i]);
    glyphs[i].c != '"' && (word.ends_with(['s', 'x', 'z']) || word.ends_with("in") || ELIDED_END.contains(&word.as_str()))
}

/// The word `glyphs` ends in, in lower case, with the apostrophes inside it.
fn word_before(glyphs: &[Glyph]) -> String {
    let letter = |i: usize| glyphs.get(i).is_some_and(|g| g.c.is_alphanumeric());
    let inner = |i: usize| matches!(glyphs[i].c, '\'' | '\u{2019}') && i > 0 && letter(i - 1) && letter(i + 1);
    let from = (0..glyphs.len()).rfind(|&i| !letter(i) && !inner(i)).map_or(0, |p| p + 1);
    glyphs[from..].iter().map(|g| g.c).collect::<String>().to_lowercase()
}

/// Whether the period `glyphs` ends in belongs to an abbreviation: "Inc.",
/// "a.m.", "J.". "I." and "a." end a sentence as often.
pub(super) fn ends_in_abbreviation(glyphs: &[Glyph]) -> bool {
    let Some((_, body)) = glyphs.split_last() else { return false };
    let from = body.iter().rposition(|g| !g.c.is_alphanumeric() && g.c != '.').map_or(0, |p| p + 1);
    let word = body[from..].iter().map(|g| g.c).collect::<String>().to_lowercase();
    if word.contains('.') {
        return word.split('.').all(|part| (1..=2).contains(&part.chars().count()) && part.chars().all(char::is_alphabetic));
    }
    let initial = word.chars().count() == 1 && word.chars().all(char::is_alphabetic) && word != "i" && word != "a";
    initial || ABBREVIATIONS.contains(&word.as_str())
}
