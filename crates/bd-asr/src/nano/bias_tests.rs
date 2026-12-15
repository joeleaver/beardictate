use super::*;

/// Tokens with no letter or digit: a bare "▁" (starts a word) and a mark
/// such as "-" (doesn't).
const BARE: u32 = 80;
const MARK: u32 = 8;

fn piece(t: u32, inside: &[u32]) -> Piece {
    Piece { starts_word: !inside.contains(&t), letters: t != BARE && t != MARK }
}

/// Follows `tokens` from the root (every token starts a word unless
/// listed in `inside`), summing the score.
fn walk(trie: &Trie, tokens: &[u32], inside: &[u32]) -> (f32, State) {
    tokens.iter().fold((0.0, State::default()), |(score, s), &t| {
        let (d, next) = trie.advance(&s, t, piece(t, inside));
        (score + d, next)
    })
}

#[test]
fn a_word_earns_its_bonus_shared_over_its_tokens() {
    let trie = Trie::new(&[vec![1, 2, 3]], 9.0);
    let (score, s) = walk(&trie, &[1, 2, 3], &[2, 3]);
    assert!((score - 9.0).abs() < 1e-5 && s.earned == 0.0);
    let (score, s) = walk(&trie, &[1, 2], &[2]);
    assert!((score - 6.0).abs() < 1e-5 && (s.earned - 6.0).abs() < 1e-5);
    // Left before its end: all of it goes back.
    let (score, _) = walk(&trie, &[1, 2, 7], &[2]);
    assert!(score.abs() < 1e-5);
}

#[test]
fn the_word_just_said_earns_nothing_again() {
    let trie = Trie::new(&[vec![5]], 4.0);
    let (score, _) = walk(&trie, &[5, 5, 5], &[]);
    assert!((score - 4.0).abs() < 1e-5, "{score}");
    // After another word, it earns again.
    let (score, _) = walk(&trie, &[5, 9, 5], &[]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
}

#[test]
fn a_prefix_word_and_a_longer_one_both_earn() {
    let trie = Trie::new(&[vec![1], vec![1, 2], vec![1]], 4.0);
    // "1" completes the short word (4) and goes on into the long one,
    // whose second token earns its half of 4.
    let (score, s) = walk(&trie, &[1, 2], &[2]);
    assert!((score - 6.0).abs() < 1e-5 && s.node == 0, "{score}");
    assert_eq!(trie.candidates(&walk(&trie, &[1], &[]).1).len(), 2);
}

/// Takes, for 256 steps, whichever of the trie's candidates earns most
/// (each as a word start, with or without `letters`), with no ordinary
/// token ever between: how many tokens earned, and the total. A bonus
/// that could sustain a run would earn to the end.
fn greedy(trie: &Trie, letters: bool) -> (usize, f32) {
    let mut s = State::default();
    let (mut earning, mut total) = (0, 0.0);
    for _ in 0..256 {
        let (gain, next) = trie
            .candidates(&s)
            .into_iter()
            .map(|t| trie.advance(&s, t, Piece { starts_word: true, letters }))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("the trie has words");
        earning += usize::from(gain > 0.0);
        (total, s) = (total + gain, next);
    }
    (earning, total)
}

/// No run of special words earns past two words, for `trie`, where one
/// word's path earns at most `bonus` and is at most `longest` tokens.
fn holds(trie: &Trie, bonus: f32, longest: usize) {
    for letters in [true, false] {
        let (earning, total) = greedy(trie, letters);
        assert!(earning <= 2 * longest && total <= 2.0 * bonus + 1e-4, "a run: {earning} tokens, {total}");
    }
}

#[test]
fn words_that_share_a_token_cant_take_turns() {
    // "-" and "------" (one token, then that token again inside the
    // other), "." and ".com": before the run cap, each started straight
    // after the other earned again, without end.
    let trie = Trie::new(&[vec![5], vec![5, 6]], 4.0);
    // Said: "5" earns, the next "5" earns as the other word's start, and
    // that's two words.
    let (score, _) = walk(&trie, &[5, 5, 5, 5, 5, 5], &[]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    holds(&trie, 6.0, 2);
    holds(&Trie::new(&[vec![5], vec![5, 5, 5, 5, 5, 5]], 4.0), 4.0 + 5.0 * 4.0 / 6.0, 6);
}

#[test]
fn two_words_back_to_back_earn_and_a_third_doesnt() {
    let trie = Trie::new(&[vec![1], vec![2], vec![3]], 4.0);
    // A first name and a surname both earn.
    let (score, _) = walk(&trie, &[1, 2], &[]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    // Two words can't alternate for ever: "1 2 1 2 …" earns for two.
    let (score, _) = walk(&trie, &[1, 2, 1, 2, 1, 2], &[]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    let (score, _) = walk(&trie, &[1, 2, 3], &[]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    // A mark between them isn't a word said, nor is a bare "▁" and a mark.
    let (score, _) = walk(&trie, &[1, MARK, 2, MARK, 1], &[MARK]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    let (score, _) = walk(&trie, &[1, BARE, MARK, 2, BARE, MARK, 1], &[MARK]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    // A word said that starts with a bare "▁" ("▁" "h" "at") ends the run
    // at its first letter, and lets the same word earn again.
    let (score, _) = walk(&trie, &[1, 2, BARE, 9, 10, 1, 2], &[9, 10]);
    assert!((score - 16.0).abs() < 1e-5, "{score}");
    let (score, _) = walk(&trie, &[1, BARE, 9, 1], &[9]);
    assert!((score - 8.0).abs() < 1e-5, "{score}");
    // An ordinary word between them starts a new run.
    let (score, _) = walk(&trie, &[1, 2, 9, 1, 2], &[]);
    assert!((score - 16.0).abs() < 1e-5, "{score}");
    holds(&trie, 4.0, 1);
    // A word past the cap earns nothing, so left unfinished it gives
    // nothing back.
    let trie = Trie::new(&[vec![1], vec![2], vec![3, 4]], 4.0);
    let (score, s) = walk(&trie, &[1, 2, 3], &[]);
    assert!((score - 8.0).abs() < 1e-5 && s.earned == 0.0, "{score}");
}

#[test]
fn a_path_left_with_nothing_said_counts_for_nothing() {
    // "Kwame" is "▁" "K" "wame". "Ysolde ▁ - Thrane": the "▁" starts
    // Kwame's path, "-" leaves it, and Thrane is still only the second
    // word, so it earns.
    let trie = Trie::new(&[vec![1], vec![2], vec![BARE, 11, 12]], 6.0);
    let (score, _) = walk(&trie, &[1, BARE, MARK, 2], &[MARK, 11, 12]);
    assert!((score - 12.0).abs() < 1e-5, "{score}");
    // Left at a letter ("▁" "h"), it was a word said: the run starts again.
    let (score, _) = walk(&trie, &[1, 2, BARE, 9, 1, 2], &[9, 11, 12]);
    assert!((score - 24.0).abs() < 1e-5, "{score}");
    // Said in full, Kwame is a third word in a row, and earns nothing.
    let (score, _) = walk(&trie, &[1, 2, BARE, 11, 12], &[11, 12]);
    assert!((score - 12.0).abs() < 1e-5, "{score}");
    // Left after a letter ("▁" "K", then "Ysolde"), the bonus put it there:
    // it counts as a word in the run, and the next word earns nothing.
    let (score, _) = walk(&trie, &[1, BARE, 11, 2], &[11, 12]);
    assert!((score - 6.0).abs() < 1e-5, "{score}");
    holds(&trie, 6.0, 3);
}

#[test]
fn the_same_word_over_and_over_earns_once() {
    // "Claude Claude Claude", one token or several.
    for word in [vec![5], vec![5, 6, 7]] {
        let trie = Trie::new(std::slice::from_ref(&word), 6.0);
        let said: Vec<u32> = word.iter().copied().cycle().take(word.len() * 5).collect();
        let (score, _) = walk(&trie, &said, &word[1..]);
        assert!((score - 6.0).abs() < 1e-5, "{word:?}: {score}");
        holds(&trie, 6.0, word.len());
    }
}

#[test]
fn prefix_sharing_words_stop_earning() {
    // "Port", "Port Varrow", "Port Varrow Hall" and "Varrow": one path
    // earns each word it completes along the way (6 + 3 + 2), and then
    // one more word may follow it (6), and that's all.
    let trie = Trie::new(&[vec![1], vec![1, 2], vec![1, 2, 3], vec![2]], 6.0);
    let (score, _) = walk(&trie, &[1, 2, 3], &[2, 3]);
    assert!((score - 11.0).abs() < 1e-5, "{score}");
    let (score, _) = walk(&trie, &[1, 2, 3, 2, 1, 2, 3], &[]);
    assert!((score - 17.0).abs() < 1e-5, "{score}");
    holds(&trie, 11.0, 3);
}

#[test]
fn many_words_fit() {
    // More words than a 64-bit mask could hold.
    let words: Vec<Vec<u32>> = (0..200).map(|w| vec![1000 + w, 7]).collect();
    let trie = Trie::new(&words, 2.0);
    let (score, _) = walk(&trie, &[1150, 7], &[7]);
    assert!((score - 2.0).abs() < 1e-5);
    assert_eq!(trie.candidates(&State::default()).len(), 200);
}
