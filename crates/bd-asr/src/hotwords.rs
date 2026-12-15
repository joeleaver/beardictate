//! What sherpa-onnx needs for hotword boosting with Nemotron.
//!
//! Hotwords are encoded into model tokens with a SentencePiece vocabulary
//! (`piece<TAB>score` lines). The export ships only `tokens.txt` (`piece
//! id`), so one is derived from it: the tokenizer is BPE, where
//! a lower id is an earlier merge, so `-id` ranks pieces the way the
//! tokenizer would. Checked against invented names: they encode to the
//! pieces the model emits for them.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::AsrError;

/// Writes the vocabulary derived from `tokens` to a cache file and returns
/// its path. The file name hashes the content, so a changed model gets a new
/// file and an unchanged one reuses the old.
pub(crate) fn bpe_vocab(tokens: &Path) -> Result<String, AsrError> {
    let io = |context: String| move |source| AsrError::Io { context, source };
    let text = fs::read_to_string(tokens).map_err(io(format!("reading {}", tokens.display())))?;
    let vocab = vocab_from_tokens(&text)?;
    let mut hasher = DefaultHasher::new();
    vocab.hash(&mut hasher);
    let dir = std::env::temp_dir().join("beardictate");
    let path: PathBuf = dir.join(format!("bpe-{:016x}.vocab", hasher.finish()));
    if fs::read_to_string(&path).ok().as_deref() != Some(vocab.as_str()) {
        fs::create_dir_all(&dir).map_err(io(format!("creating {}", dir.display())))?;
        // Unique per write, not just per process: two recognizers made at
        // once in one process (a reload, parallel tests) would otherwise
        // write the same temporary file, and the second rename would find
        // it gone.
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let tmp = path.with_extension(format!(
            "tmp{}-{}",
            std::process::id(),
            WRITES.fetch_add(1, Ordering::Relaxed)
        ));
        let written = fs::write(&tmp, &vocab)
            .map_err(io(format!("writing {}", tmp.display())))
            .and_then(|()| {
                fs::rename(&tmp, &path).map_err(io(format!("renaming to {}", path.display())))
            });
        if written.is_err() {
            // Each write has its own name, so a failed one would otherwise stay behind.
            let _ = fs::remove_file(&tmp);
        }
        written?;
    }
    path.to_str()
        .map(str::to_owned)
        .ok_or(AsrError::NonUtf8Path(path.clone()))
}

fn vocab_from_tokens(tokens: &str) -> Result<String, AsrError> {
    let mut out = String::with_capacity(tokens.len() + tokens.len() / 4);
    for (n, line) in tokens.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let (piece, id) = line
            .rsplit_once(' ')
            .and_then(|(p, id)| Some((p, id.trim().parse::<i64>().ok()?)))
            .ok_or_else(|| {
                AsrError::InvalidConfig(format!("tokens.txt line {}: expected `piece id`", n + 1))
            })?;
        out.push_str(piece);
        out.push('\t');
        out.push_str(&(-id).to_string());
        out.push('\n');
    }
    Ok(out)
}

/// Whether a special word is worth biasing a recognizer towards: it has a
/// letter or a digit in it, so it is something said. A spelling of marks
/// alone ("-", "------", ">>>") is typed when its heard phrase is said
/// ("list fail"), which the vocabulary pass replaces; the recognizer never
/// hears "-" said, so a bonus for the token only puts it where it wasn't
/// said. In Nano, two such words that share a token made every decode run
/// away (2026-12, docs/research/2026-12-nano-dots.md), and one alone was
/// typed between the words.
pub(crate) fn worth_biasing(word: &str) -> bool {
    word.chars().any(char::is_alphanumeric)
}

/// The per-stream hotword string: one entry per word or phrase, separated
/// by `/`, each ending in ` :boost` (sherpa-onnx's per-hotword score, which
/// overrides the recognizer's). Whitespace is collapsed, `/`, `:` and
/// control characters become spaces, and empty or repeated entries, and
/// those with no letter or digit ([`worth_biasing`]), are dropped. A boost
/// of 0 or less means no hotwords.
pub(crate) fn encode<S: AsRef<str>>(words: &[S], boost: f32) -> String {
    if !(boost.is_finite() && boost > 0.0) {
        return String::new();
    }
    let mut seen: Vec<String> = Vec::new();
    for w in words {
        let cleaned: String = w
            .as_ref()
            .chars()
            .map(|c| {
                if c == '/' || c == ':' || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let word = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if worth_biasing(&word) && !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen.iter()
        .map(|w| format!("{w} :{boost:.2}"))
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_become_a_ranked_vocabulary() {
        let v = vocab_from_tokens("<unk> 0\n▁the 7\nsolde 4021\n").unwrap();
        assert_eq!(v, "<unk>\t0\n▁the\t-7\nsolde\t-4021\n");
        assert!(vocab_from_tokens("broken\n").is_err());
    }

    #[test]
    fn vocabularies_written_at_once_all_succeed() {
        let dir = std::env::temp_dir().join(format!("bd-asr-vocab-race-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let tokens = dir.join("tokens.txt");
        fs::write(&tokens, format!("<unk> 0\n▁race{} 1\n", std::process::id())).unwrap();
        for _ in 0..20 {
            // Every round starts with no cached file, so every thread writes it.
            if let Ok(path) = bpe_vocab(&tokens) {
                let _ = fs::remove_file(path);
            }
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                let handles: Vec<_> = (0..8)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            bpe_vocab(&tokens)
                        })
                    })
                    .collect();
                for h in handles {
                    h.join().unwrap().unwrap();
                }
            });
        }
        let _ = fs::remove_file(bpe_vocab(&tokens).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hotwords_are_cleaned_and_joined() {
        assert_eq!(
            encode(
                &[
                    "Ysolde",
                    " Port  Varrow ",
                    "",
                    "Ysolde",
                    "a/b",
                    "x\ny",
                    "c:d"
                ],
                2.0
            ),
            "Ysolde :2.00/Port Varrow :2.00/a b :2.00/x y :2.00/c d :2.00"
        );
        assert_eq!(encode::<&str>(&[], 2.0), "");
        assert_eq!(encode(&["Ysolde"], 0.0), "");
        // Marks alone are never said: not biased. A word with marks is.
        assert_eq!(encode(&["-", "------", "...", ">>>", ".com", "--KEPT"], 2.0), ".com :2.00/--KEPT :2.00");
    }
}
