use super::*;

/// Tokens 50 to 59 join on to the word before them ("theval" after
/// "Kor"); the rest start a word or are marks.
fn joins(t: u32) -> bool {
    (50..60).contains(&t)
}

/// Follows `tokens` from `s`, summing the score.
fn walk_from(trie: &Trie, s: State, tokens: &[u32]) -> (f32, State) {
    tokens.iter().fold((0.0, s), |(score, s), &t| {
        let (d, next) = trie.advance(&s, t, joins(t));
        (score + d, next)
    })
}

/// Follows `tokens` from the root, summing the score.
fn walk(trie: &Trie, tokens: &[u32]) -> (f32, State) {
    walk_from(trie, State::default(), tokens)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_word_earns_its_bonus_shared_over_its_tokens() {
    let trie = Trie::new(&[vec![1, 2, 3]], |_| 9.0);
    let (score, s) = walk(&trie, &[1, 2, 3, 9]);
    assert!(near(score, 9.0) && s.earned == 0.0 && s.said == [0]);
    let (score, s) = walk(&trie, &[1, 2]);
    assert!(near(score, 6.0) && near(s.earned, 6.0));
    // Left before its end: all of it goes back.
    let (score, _) = walk(&trie, &[1, 2, 7]);
    assert!(near(score, 0.0));
}

#[test]
fn the_same_word_over_and_over_earns_once() {
    // "Claude Claude Claude", one token or several.
    for word in [vec![5], vec![5, 6, 7]] {
        let trie = Trie::new(std::slice::from_ref(&word), |_| 6.0);
        let said: Vec<u32> = word.iter().copied().cycle().take(word.len() * 5).collect();
        let (score, _) = walk(&trie, &said);
        assert!(near(score, 6.0), "{word:?}: {score}");
    }
}

#[test]
fn a_special_word_and_an_ordinary_one_taking_turns_earn_once() {
    // "Gud morning Gud morning …" and "Claude a Claude a …": in 0.1.28 the
    // ordinary word between them ended the run of special words, so each
    // round earned again and the decode typed it dozens of times.
    let trie = Trie::new(&[vec![1, 2]], |_| 6.0);
    for ordinary in [&[9][..], &[9, 10], &[9, 10, 11, 12]] {
        let round: Vec<u32> = [1, 2].iter().chain(ordinary).copied().collect();
        let said: Vec<u32> = round.iter().copied().cycle().take(round.len() * 20).collect();
        let (score, _) = walk(&trie, &said);
        assert!(near(score, 6.0), "{ordinary:?}: {score}");
    }
}

#[test]
fn words_taking_turns_earn_once_each() {
    // "Ysolde Thrane Ysolde Thrane …", with or without a word between.
    let trie = Trie::new(&[vec![1], vec![2, 3], vec![4]], |_| 6.0);
    let (score, _) = walk(&trie, &[1, 2, 3, 1, 2, 3, 1, 2, 3]);
    assert!(near(score, 12.0), "{score}");
    let (score, _) = walk(&trie, &[1, 9, 2, 3, 9, 1, 9, 2, 3, 9, 4, 1, 4]);
    assert!(near(score, 18.0), "{score}");
}

#[test]
fn every_word_listed_earns_wherever_it_falls() {
    // A first name and a surname both earn, and a third straight after
    // (in 0.1.28 the third earned nothing). An ordinary word that starts
    // like a special one ("Kate", with "Kwame" listed) changes nothing.
    let trie = Trie::new(&[vec![1], vec![2], vec![3], vec![20, 21]], |_| 4.0);
    let (score, _) = walk(&trie, &[1, 2, 3]);
    assert!(near(score, 12.0), "{score}");
    let (score, _) = walk(&trie, &[20, 22, 1, 2, 3]);
    assert!(near(score, 12.0), "{score}");
}

#[test]
fn a_prefix_word_and_a_longer_one_both_earn() {
    let trie = Trie::new(&[vec![1], vec![1, 2], vec![1]], |_| 4.0);
    // "1" completes the short word (4) and goes on into the long one,
    // whose second token earns its half of 4.
    let (score, s) = walk(&trie, &[1, 2, 9]);
    assert!(near(score, 6.0) && s.node == 0 && s.said == [0, 1], "{score}");
    assert_eq!(trie.candidates(&walk(&trie, &[1]).1).len(), 2);
}

#[test]
fn prefix_sharing_words_earn_once_each() {
    // "Port", "Port Varrow", "Port Varrow Hall" and "Varrow": one path
    // earns each word it completes along the way (6 + 3 + 2), "Varrow"
    // earns as itself (6), and nothing earns again.
    let trie = Trie::new(&[vec![1], vec![1, 2], vec![1, 2, 3], vec![2]], |_| 6.0);
    let (score, _) = walk(&trie, &[1, 2, 3]);
    assert!(near(score, 11.0), "{score}");
    let (score, _) = walk(&trie, &[1, 2, 3, 2, 1, 2, 3, 9, 1, 2, 3, 2]);
    assert!(near(score, 17.0), "{score}");
}

#[test]
fn a_word_said_earns_again_only_as_a_longer_ones_start() {
    // "Port" and "Port Varrow": "Port Port" earns once; the second "Port"
    // earns only as the longer word's start, given back unless "Varrow"
    // follows it.
    let trie = Trie::new(&[vec![1], vec![1, 2, 3]], |_| 6.0);
    let (score, s) = walk(&trie, &[1, 1]);
    assert!(near(score, 8.0) && near(s.earned, 2.0), "{score}");
    let (score, _) = walk(&trie, &[1, 1, 9]);
    assert!(near(score, 6.0), "{score}");
    // Said, "Port Varrow" earns its bonus over its three tokens.
    let (score, _) = walk(&trie, &[1, 1, 2, 3]);
    assert!(near(score, 12.0), "{score}");
    // ".com .com": the second passes through ".", already said, and earns
    // nothing.
    let trie = Trie::new(&[vec![1], vec![1, 2]], |_| 6.0);
    let (score, _) = walk(&trie, &[1, 2, 1, 2, 1, 2]);
    assert!(near(score, 9.0), "{score}");
    // The shorter word is two tokens and the longer one parts from it
    // before its end: "5 6" then "5 6" banks nothing.
    let trie = Trie::new(&[vec![5, 6], vec![5, 7]], |_| 6.0);
    let (score, _) = walk(&trie, &[5, 6, 5, 6, 5, 6]);
    assert!(near(score, 6.0), "{score}");
}

#[test]
fn the_prefix_counts_words_said() {
    let trie = Trie::new(&[vec![1, 2], vec![4]], |_| 6.0);
    // The prefix said the first word: the decode after it earns nothing
    // for it again, with an ordinary word between or not, but the other
    // word still earns.
    let s = trie.after(&[8, 1, 2, 9], joins);
    assert_eq!(s, State { node: 0, earned: 0.0, said: vec![0], done: None });
    let (score, _) = walk_from(&trie, s.clone(), &[1, 2, 9, 1, 2, 9, 1, 2]);
    assert!(near(score, 0.0), "{score}");
    let (score, _) = walk_from(&trie, s, &[1, 2, 4, 4]);
    assert!(near(score, 6.0), "{score}");
    // A prefix that ends partway into a word isn't that word said, and
    // owes nothing: its tokens were never scored. The decode earns the
    // rest of it.
    let s = trie.after(&[8, 1], joins);
    assert_eq!((s.earned, s.said.len()), (0.0, 0));
    let (score, _) = walk_from(&trie, s.clone(), &[2]);
    assert!(near(score, 3.0), "{score}");
    let (score, _) = walk_from(&trie, s, &[9]);
    assert!(near(score, 0.0), "{score}");
    // A prefix that ends on a word's last token: whether it was said waits
    // on the decode's first token, and costs nothing either way. Said, it
    // earns nothing again; joined on to, it was never said and earns later.
    let s = trie.after(&[8, 1, 2], joins);
    assert_eq!((s.earned, s.done), (0.0, Some(0)));
    let (score, said) = walk_from(&trie, s.clone(), &[9, 1, 2, 9]);
    assert!(near(score, 0.0) && said.said == [0], "{score} {said:?}");
    let (score, joined) = walk_from(&trie, s, &[50, 9]);
    assert!(near(score, 0.0) && joined.said.is_empty(), "{score} {joined:?}");
    let (score, _) = walk_from(&trie, joined, &[1, 2, 9]);
    assert!(near(score, 6.0), "{score}");
}

#[test]
fn no_sequence_earns_more_than_each_word_once() {
    // Random lists and random token sequences that favour the trie's own
    // tokens: whatever is said, in whatever order, what's banked (all
    // earned but what's pending on an unfinished path) is never more than
    // each word said, once.
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    for _ in 0..300 {
        let words: Vec<Vec<u32>> = (0..1 + next(5)).map(|_| (0..1 + next(4)).map(|_| 1 + next(6) as u32).collect()).collect();
        let distinct = {
            let mut d = words.clone();
            d.sort();
            d.dedup();
            d.len()
        };
        let trie = Trie::new(&words, |_| 5.0);
        let (mut total, mut s) = (0.0, State::default());
        for _ in 0..400 {
            let options = trie.candidates(&s);
            let t = if next(4) == 0 || options.is_empty() { 1 + next(8) as u32 } else { options[next(options.len() as u64) as usize] };
            let t = if next(5) == 0 { 50 + next(3) as u32 } else { t };
            let (d, n) = trie.advance(&s, t, joins(t));
            total += d;
            s = n;
            let banked = total - trie.pending(&s);
            let said = s.said.len() + usize::from(s.done.is_some());
            assert!(banked <= 5.0 * said as f32 + 1e-3, "{words:?}: {banked} for {:?} {:?}", s.said, s.done);
        }
        assert!(s.said.len() + usize::from(s.done.is_some()) <= distinct);
    }
}

#[test]
fn a_word_is_said_only_where_it_ends() {
    // "Kor" is 1 2. Written "Kor" "theval", it went on as a longer word,
    // not listed: what it earned goes back, and it isn't said, so a "Kor"
    // later earns.
    let trie = Trie::new(&[vec![1, 2]], |_| 6.0);
    let (score, s) = walk(&trie, &[1, 2, 50]);
    assert!(near(score, 0.0) && s.said.is_empty(), "{score}");
    let (score, _) = walk(&trie, &[1, 2, 50, 9, 1, 2, 9]);
    assert!(near(score, 6.0), "{score}");
    // Followed by a new word or a mark (not joining), it's said; at the
    // end of the text it keeps its bonus.
    let (score, s) = walk(&trie, &[1, 2, 9]);
    assert!(near(score, 6.0) && s.said == [0], "{score}");
    let (score, s) = walk(&trie, &[1, 2]);
    assert!(near(score - trie.pending(&s), 6.0), "{score}");
    // Many times over, a word it goes on into earns nothing:
    // "Kortheval Kortheval …".
    let said: Vec<u32> = [1, 2, 50, 51].iter().copied().cycle().take(80).collect();
    let (score, s) = walk(&trie, &said);
    assert!(near(score - trie.pending(&s), 0.0), "{score}");
    // A longer word listed that it goes on into earns as itself.
    let trie = Trie::new(&[vec![1, 2], vec![1, 2, 50]], |_| 6.0);
    let (score, s) = walk(&trie, &[1, 2, 50, 9]);
    assert!(near(score, 6.0) && s.said == [1], "{score}");
}

#[test]
fn a_word_banks_its_bonus_and_no_more() {
    // "1 2" and "1 3 4 5 6": the long word's first token earns at the
    // short one's rate, so its path earns past its bonus; completed, it
    // banks the bonus. Then the short one earns its own.
    let trie = Trie::new(&[vec![1, 2], vec![1, 3, 4, 5, 6]], |_| 5.0);
    let (score, _) = walk(&trie, &[1, 3, 4, 5]);
    assert!(near(score, 5.5), "{score}");
    let (score, _) = walk(&trie, &[1, 3, 4, 5, 6, 1, 2]);
    assert!(near(score, 10.0), "{score}");
}

#[test]
fn many_words_fit() {
    let words: Vec<Vec<u32>> = (0..200).map(|w| vec![1000 + w, 7]).collect();
    let trie = Trie::new(&words, |_| 2.0);
    let (score, _) = walk(&trie, &[1150, 7]);
    assert!(near(score, 2.0));
    assert_eq!(trie.candidates(&State::default()).len(), 200);
}

/// A bonus that grows with the word: 2 a token, at most 4 tokens' worth.
fn scaled(n: usize) -> f32 {
    2.0 * n.min(4) as f32
}

#[test]
fn a_words_bonus_grows_with_its_tokens_up_to_a_cap() {
    // Two, three and six tokens: 4, 6 and 8, the six-token word's tokens
    // earning a third each.
    let trie = Trie::new(&[vec![1, 2], vec![3, 4, 5], vec![6, 7, 8, 9, 10, 11]], scaled);
    for (said, bonus) in [(&[1, 2][..], 4.0), (&[3, 4, 5], 6.0), (&[6, 7, 8, 9, 10, 11], 8.0)] {
        let (score, s) = walk(&trie, &[said, &[20]].concat());
        assert!(near(score, bonus) && s.said.len() == 1, "{said:?}: {score}");
        // Left before its end, it gives back what it earned.
        let (score, _) = walk(&trie, &[&said[..said.len() - 1], &[20]].concat());
        assert!(near(score, 0.0), "{said:?}: {score}");
    }
}

#[test]
fn no_token_is_pushed_more_than_a_tokens_bonus() {
    // Random lists and sequences, with the bonus growing with the word:
    // no step earns more than one token's bonus (2), whatever the words
    // share, and what's banked is never more than the bonuses of the words
    // said, each once.
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    for _ in 0..300 {
        let words: Vec<Vec<u32>> = (0..1 + next(5)).map(|_| (0..1 + next(6)).map(|_| 1 + next(6) as u32).collect()).collect();
        let trie = Trie::new(&words, scaled);
        let (mut total, mut s) = (0.0, State::default());
        for _ in 0..400 {
            let options = trie.candidates(&s);
            let t = if next(4) == 0 || options.is_empty() { 1 + next(8) as u32 } else { options[next(options.len() as u64) as usize] };
            let t = if next(5) == 0 { 50 + next(3) as u32 } else { t };
            let (d, n) = trie.advance(&s, t, joins(t));
            assert!(d <= 2.0 + 1e-4, "{words:?}: a step earned {d}");
            total += d;
            s = n;
            let banked = total - trie.pending(&s);
            let most: f32 = s.said.iter().chain(&s.done).map(|&w| trie.bonus[w]).sum();
            assert!(banked <= most + 1e-3, "{words:?}: {banked} for {:?} {:?}", s.said, s.done);
        }
    }
}
