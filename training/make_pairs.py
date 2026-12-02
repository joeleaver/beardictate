#!/usr/bin/env python3
"""Build synthetic cleanup training pairs from the public-domain corpus.

For each book (corpus/clean/pg<ID>.txt, one paragraph per line):
  1. cut it into dictation segments with running context (segment.py)
  2. simulate Parakeet output for each segment (simulate.py)
  3. run the simulated ASR text through the command pass (eval/commands.py,
     a mirror of crates/bd-commands), exactly as the runtime does
  4. verify the word guardrail: every expected word is in the model input,
     in order (otherwise the example is dropped and counted)

Whole books are held out for validation. Output (default
/mnt/data/beardictate-dev/pairs):
  train.jsonl / val.jsonl          chat format for SFT:
      {"messages": [system, user, assistant], "id", "book", "style"}
  train_pairs.jsonl / val_pairs.jsonl
      eval format {id, category, context, raw, expected, style}; the val
      file can be scored directly with eval/score.py
  report.md                        counts, noise stats, random examples

Special words (special_words.py, mishear_bank.py): each book gets a list of
its names, with some characters renamed to invented names. A segment's
prompt lists some of them (or none). Some listed names in the segment are
replaced in the raw by a sound-alike mishearing (real Parakeet output when
there is one) and the target restores the name. Decoys list an invented word
that sounds like an ordinary word in the segment, and the target keeps the
ordinary word. Every restored span passes special_words.sounds_like, the test
the runtime guardrail would use to allow it.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import re
import sys
from collections import Counter
from dataclasses import asdict, fields
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "eval"))

import commands  # noqa: E402
from prompt import Prompt  # noqa: E402
from segment import Segment, segments  # noqa: E402
from simulate import NoiseConfig, simulate  # noqa: E402
from textnorm import check_edits  # noqa: E402
import special_words as sw  # noqa: E402

MARKS = {"us": ("“", "”"), "uk": ("‘", "’")}
BEAR_PROMPT = HERE.parent / "eval" / "prompts" / "bear-v1.txt"
PH_RE = re.compile(r"\u27e6([xX])swq(\d+)\u27e7")
TO_UK = str.maketrans({"“": "‘", "”": "’", "‘": "“", "’": "”"})


def category(seg: Segment) -> str:
    has_quote = "“" in seg.expected or seg.in_quote_at_start
    if seg.in_quote_at_start:
        return "continuation"
    if seg.crosses_paragraph and has_quote:
        return "dialog_multi"
    if has_quote:
        return "dialog"
    return "narration"


def modernize(par: str, rng: random.Random) -> str:
    """Replace punctuation a dictating author never speaks and the model
    cannot recover: semicolons become a comma or a sentence break, and a
    colon before a lowercase word becomes a comma. Done on the source text,
    so contexts and targets agree."""
    def semi(m: re.Match[str]) -> str:
        nxt = m.group(1)
        return f", {nxt}" if rng.random() < 0.5 else f". {nxt[:1].upper()}{nxt[1:]}"

    par = re.sub(r";\s+([\u201c\u2018]?\w)", semi, par)
    par = re.sub(r":\s+(?=[a-z])", ", ", par)
    return par.replace(";", ",")


# Narration that reads like speech out of context: the narrator's own I/you/we,
# questions and imperatives. Gutenberg has few, so they are oversampled.
SPEECHLIKE = re.compile(r"\b(I|I'm|I'd|I've|me|my|you|your|we|us|our)\b|\?|^\W*(Let|Imagine|Picture|Take|Walk|Never|"
                        r"Don't|Remember|Think|Consider|Look|Listen|Go|Come|See|Suppose|Say)\b")
# Things an author says to the dictation app or to themself, typed as narration.
# Deliberately unlike the eval's narration cases.
ASIDES = ["Right, back to the scene.", "Okay, where were we.", "Hold on.", "Alright, next part.", "So, moving on.",
          "Okay, from the top.", "Right.", "Now then.", "Okay, chapter three.", "Let's see.", "One moment.",
          "Okay, picking up from yesterday.", "Fine, keep going.", "Right, the storm scene.", "Okay, here goes.",
          "Hang on, let me think.", "Okay, again.", "Where was I going with this.", "Right, the ending."]


def rename(par: str, renames: dict[str, str]) -> str:
    for old, new in renames.items():
        par = re.sub(rf"\b{re.escape(old)}\b", new, par)
    return par


def name_re(word: str) -> re.Pattern[str]:
    return re.compile(rf"(?<![\w'’]){re.escape(word)}(?![\w])")


class SpecialWords:
    """Per-segment special-words lists, mishearings and decoys."""

    def __init__(self, lexicon: dict, bank: dict, args: argparse.Namespace):
        self.lex, self.bank, self.args = lexicon, bank, args
        self.vocab = sw.Vocab(lexicon["vocab"])
        self.fallback: dict[str, list[str]] = {}
        self.too_common = frozenset(sorted(lexicon["vocab"], key=lexicon["vocab"].get, reverse=True)[:500])
        # "erin" -> ["Aaron"]: ordinary words Parakeet wrote for a name, for decoys
        self.reverse: dict[str, list[str]] = {}
        for name, b in bank.items():
            for h in b.get("usable", []):
                if " " not in h and h.lower() in sw.ENGLISH and h.lower() not in sw.COMMON:
                    self.reverse.setdefault(h.lower(), []).append(name)

    def book(self, book_id: int) -> tuple[dict[str, str], list[str], set[str]]:
        b = self.lex["books"].get(str(book_id))
        if not b:
            return {}, [], set()
        renames = b["renames"]
        names = [renames.get(n, n) for n in b["names"]]
        invented = set(renames.values()) | set(b["extra"])
        return renames, names + b["extra"], invented

    def mishearing(self, word: str, invented: bool, rng: random.Random) -> str | None:
        real = self.bank.get(word, {}).get("usable", [])
        if real and (rng.random() < 0.8 or not invented):
            return rng.choice(real)
        if not invented and rng.random() < 0.5:
            return None
        if word not in self.fallback:
            self.fallback[word] = sw.fallback_mishearings(word, self.vocab, random.Random(f"fb-{word}"),
                                                          respellings=invented)
        fb = self.fallback[word]
        return rng.choice(fb) if fb else None

    def plan(self, expected: str, pool: list[str], invented: set[str], rng: random.Random, stats: Counter[str]
             ) -> tuple[list[str], str, str, list[tuple[str, str]], list[tuple[str, str]]]:
        """-> (listed words, expected with placeholders, expected as heard, fixes, decoys)."""
        a = self.args
        if not pool or rng.random() < a.sw_empty:
            return [], expected, expected, [], []
        present = [w for w in pool if name_re(w).search(expected)]
        listed = [w for w in present if rng.random() < 0.9]
        others = [w for w in pool if w not in present]
        listed += rng.sample(others, min(len(others), rng.randint(1, 8)))
        if rng.random() < 0.15:
            listed.append(rng.choice(sw.IRISH))
        ph_text, heard_text, fixes, decoys = expected, expected, [], []
        lowered = {w.lower() for w in listed}
        for w in sorted({w for w in listed if w in present}, key=len, reverse=True):
            if rng.random() >= a.sw_miss:
                continue
            m = self.mishearing(w, w in invented, rng)
            if not m or any(t in lowered for t in sw.span_words(m)) or not sw.sounds_like(m, w):
                continue
            k = len(fixes)
            def sub(mt: re.Match[str], k: int = k) -> str:
                return mt.group(0) if rng.random() > 0.85 else f"\u27e6xswq{k}\u27e7"
            new_ph = name_re(w).sub(sub, ph_text)
            if new_ph == ph_text:
                continue
            ph_text = new_ph
            fixes.append((m, w))
        if rng.random() < a.sw_decoy:
            real = [(m.group(), n) for m in re.finditer(r"(?<![\w'’])[A-Za-z]{3,}(?![\w'’])", ph_text)
                    for n in self.reverse.get(m.group().lower(), []) if n.lower() not in lowered]
            if real:
                span, d = rng.choice(real)
                listed.append(d)
                decoys.append((span, d))
            cands = [] if real else [m for m in re.finditer(r"(?<![\w'’])[a-z]{3,}(?: [a-z]{3,})?(?![\w'’])", ph_text)
                     if not all(t in sw.COMMON for t in m.group().split())]
            rng.shuffle(cands)
            for m in cands[:6]:
                span = m.group() if rng.random() < 0.3 else m.group().split()[0]
                if span.split()[0] in sw.COMMON:
                    continue
                d = sw.decoy_for(span, rng, too_common=self.too_common)
                if d and d.lower() not in lowered:
                    listed.append(d)
                    decoys.append((span, d))
                    break
        heard_text = PH_RE.sub(lambda mt: fixes[int(mt.group(2))][0], ph_text)
        rng.shuffle(listed)
        stats["sw_listed"] += 1
        stats["sw_fixes"] += len(fixes)
        stats["sw_decoys"] += len(decoys)
        return listed, ph_text, heard_text, fixes, decoys


def resolve_placeholders(raw: str, fixes: list[tuple[str, str]]) -> str:
    def sub(m: re.Match[str]) -> str:
        heard = fixes[int(m.group(2))][0]
        return heard[:1].upper() + heard[1:] if m.group(1) == "X" else heard
    return PH_RE.sub(sub, raw)


def make_example(args: argparse.Namespace, seg: Segment, cat: str, style: str, rng: random.Random,
                 swords: "SpecialWords | None", pool: list[str], invented: set[str], cfg: NoiseConfig,
                 clean_cfg: NoiseConfig, stats: Counter[str], counts: Counter[str], seen: set[str],
                 copy: int = 0) -> dict | None:
    """One training example for `seg`, or None if it is dropped."""
    context, expected = seg.context, seg.expected
    if rng.random() < args.no_context_rate:
        context, expected = "", expected.lstrip("\n")
        if cat != "narration" and args.no_context_dialog_keep < 1 and rng.random() > args.no_context_dialog_keep:
            return None
    if args.aside_rate and cat == "narration" and rng.random() < args.aside_rate:
        lead = expected[: len(expected) - len(expected.lstrip("\n"))]
        expected = f"{lead}{rng.choice(ASIDES)} {expected.lstrip(chr(10))}"
        stats["asides"] += 1
    if style == "uk":
        context, expected = context.translate(TO_UK), expected.translate(TO_UK)
    listed, ph_text, heard_text, fixes, decoys = (
        swords.plan(expected, pool, invented, rng, stats) if swords else ([], expected, expected, [], []))
    noise = clean_cfg if rng.random() < args.clean_fraction else cfg
    raw = resolve_placeholders(simulate(ph_text, rng, noise, stats, MARKS[style]), fixes)
    model_in = commands.apply(raw, seg.in_quote_at_start, MARKS[style]).text
    chk = check_edits(model_in, heard_text)
    if chk.added:
        counts["dropped_guardrail"] += 1
        return None
    if swords:
        cat = cat + (":sw-miss" if fixes else ":sw-decoy" if decoys else ":sw-listed" if listed else ":sw-none")
    key = hashlib.sha1(f"{model_in}\x00{expected}\x00{listed}".encode()).hexdigest()
    if key in seen:
        counts["dropped_duplicate"] += 1
        return None
    seen.add(key)
    if copy:
        counts["speechlike_extra"] += 1
    return {"category": cat, "style": style, "context": context, "raw": raw,
            "model_input": model_in, "expected": expected, "special_words": listed, "sw_fixes": fixes,
            "sw_decoys": decoys}


def load_books(corpus: Path, include_uk_books: bool) -> list[tuple[int, str, list[str]]]:
    books = []
    for line in (corpus / "manifest.jsonl").read_text(encoding="utf-8").splitlines():
        row = json.loads(line)
        if row["status"] not in ("ok",) or (row["style"] != "us" and not include_uk_books):
            continue
        pars = (corpus / "clean" / f"pg{row['id']}.txt").read_text(encoding="utf-8").splitlines()
        books.append((int(row["id"]), str(row["title"]), [p for p in pars if p.strip()]))
    return books


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--corpus", type=Path, default=Path("/mnt/data/beardictate-dev/corpus"))
    ap.add_argument("--out", type=Path, default=Path("/mnt/data/beardictate-dev/pairs"))
    ap.add_argument("--prompt", type=Path, default=None, help="prompt file (default: runtime prompt if present)")
    ap.add_argument("--seed", type=int, default=1234)
    ap.add_argument("--per-book", type=int, default=1500, help="max examples kept per book")
    ap.add_argument("--val-books", type=int, default=5, help="whole books held out for validation")
    ap.add_argument("--val-ids", type=int, nargs="*", default=None, help="explicit Gutenberg ids to hold out")
    ap.add_argument("--narration-keep", type=float, default=0.5, help="keep-probability for narration-only segments")
    ap.add_argument("--uk-fraction", type=float, default=0.1, help="fraction of books rendered in UK quote style")
    ap.add_argument("--noise-scale", type=float, default=1.0, help="multiply all disfluency rates")
    ap.add_argument("--clean-fraction", type=float, default=0.05, help="examples with no disfluencies at all")
    ap.add_argument("--clause-rate", type=float, default=0.08)
    ap.add_argument("--cross-rate", type=float, default=0.35)
    ap.add_argument("--no-context-rate", type=float, default=0.03, help="drop context (start of a session)")
    ap.add_argument("--no-context-dialog-keep", type=float, default=1.0,
                    help="keep-probability for dialog segments whose context was dropped")
    ap.add_argument("--speechlike-extra", type=int, default=0,
                    help="extra noisy copies of narration that reads like speech (I/you/questions/imperatives)")
    ap.add_argument("--aside-rate", type=float, default=0.0, help="narration segments that start with an author aside")
    ap.add_argument("--keep-old-punct", action="store_true", help="keep semicolons/colons from the source text")
    ap.add_argument("--include-uk-books", action="store_true", help="also use single-quote (UK-typeset) books as-is")
    ap.add_argument("--lexicon", type=Path, default=Path("/mnt/data/beardictate-dev/specialwords/lexicon.json"))
    ap.add_argument("--mishearings", type=Path, default=Path("/mnt/data/beardictate-dev/specialwords/mishearings.json"))
    ap.add_argument("--no-special-words", action="store_true", help="no special-words lists, renames or mishearings")
    ap.add_argument("--sw-empty", type=float, default=0.3, help="segments with no special-words list")
    ap.add_argument("--sw-miss", type=float, default=0.5, help="per listed name in the segment: mishear it")
    ap.add_argument("--sw-decoy", type=float, default=0.3, help="per listed segment: add a sound-alike decoy")
    for f in fields(NoiseConfig):
        ap.add_argument(f"--noise-{f.name.replace('_', '-')}", type=float, default=None, dest=f"noise_{f.name}")
    args = ap.parse_args()

    cfg = NoiseConfig.scaled(args.noise_scale)
    for f in fields(NoiseConfig):
        v = getattr(args, f"noise_{f.name}")
        if v is not None:
            setattr(cfg, f.name, v)
    clean_cfg = NoiseConfig(**{f.name: 0.0 for f in fields(NoiseConfig)})
    clean_cfg.trailing_period = cfg.trailing_period
    if args.prompt is None and not args.no_special_words:
        args.prompt = BEAR_PROMPT
    prompt = Prompt.load(args.prompt)
    swords = None
    if not args.no_special_words:
        if not any(slot in "".join(t for _, t in prompt.sections) for slot in ("{special_words}", "{names}")):
            ap.error(f"{args.prompt} has no {{special_words}} slot (or pass --no-special-words)")
        bank = json.loads(args.mishearings.read_text(encoding="utf-8")) if args.mishearings.exists() else {}
        if not bank:
            print(f"warning: no mishearing bank at {args.mishearings}; using fallback mishearings only", flush=True)
        swords = SpecialWords(json.loads(args.lexicon.read_text(encoding="utf-8")), bank, args)

    books = load_books(args.corpus, args.include_uk_books)
    order = sorted(b[0] for b in books)
    rng0 = random.Random(args.seed)
    val_ids = set(args.val_ids) if args.val_ids else set(rng0.sample(order, min(args.val_books, len(order) - 1)))
    uk_ids = {b for b in order if b not in val_ids and rng0.random() < args.uk_fraction}
    uk_ids |= set(sorted(val_ids)[:1]) if args.uk_fraction > 0 else set()

    args.out.mkdir(parents=True, exist_ok=True)
    files = {name: (args.out / name).open("w", encoding="utf-8")
             for name in ("train.jsonl", "val.jsonl", "train_pairs.jsonl", "val_pairs.jsonl")}
    stats: Counter[str] = Counter()
    counts: Counter[str] = Counter()
    seen: set[str] = set()
    examples: list[dict[str, str]] = []

    for book_id, title, pars in books:
        rng = random.Random(f"{args.seed}-{book_id}")
        if not args.keep_old_punct:
            pars = [modernize(p, rng) for p in pars]
        renames, pool, invented = swords.book(book_id) if swords else ({}, [], set())
        if renames:
            pars = [rename(p, renames) for p in pars]
        split = "val" if book_id in val_ids else "train"
        style = "uk" if book_id in uk_ids else "us"
        kept: list[dict[str, str]] = []
        for n, seg in enumerate(segments(pars, rng, clause_rate=args.clause_rate, cross_rate=args.cross_rate)):
            cat = category(seg)
            if cat == "narration" and rng.random() > args.narration_keep:
                continue
            copies = 1 + (args.speechlike_extra if cat == "narration" and SPEECHLIKE.search(seg.expected) else 0)
            for copy in range(copies):
                ex = make_example(args, seg, cat, style, rng, swords, pool, invented, cfg, clean_cfg, stats, counts,
                                  seen, copy=copy)
                if ex:
                    ex["id"] = f"pg{book_id}-{n}" + (f"x{copy}" if copy else "")
                    ex["book"] = str(book_id)
                    kept.append(ex)
        rng.shuffle(kept)
        kept = kept[: args.per_book]
        for ex in kept:
            msgs = prompt.messages(ex["context"], ex["model_input"], ex["style"], ex["special_words"])
            msgs.append({"role": "assistant", "content": ex["expected"]})
            files[f"{split}.jsonl"].write(json.dumps({"id": ex["id"], "book": ex["book"], "style": ex["style"],
                                                      "messages": msgs}, ensure_ascii=False) + "\n")
            pair = {k: ex[k] for k in ("id", "category", "context", "raw", "expected", "style")}
            if swords:
                pair.update({k: ex[k] for k in ("special_words", "sw_fixes", "sw_decoys")})
            files[f"{split}_pairs.jsonl"].write(json.dumps(pair, ensure_ascii=False) + "\n")
            counts[f"{split}"] += 1
            counts[f"{split}:{ex['category']}"] += 1
            counts[f"{split}:{ex['style']}"] += 1
        examples.extend(kept[:20])
        print(f"pg{book_id:<6} {split:<5} {style} {len(kept):>5}  {title}", flush=True)
    for f in files.values():
        f.close()

    sample = random.Random(args.seed).sample(examples, min(10, len(examples)))
    report = render_report(args, cfg, counts, stats, sample, val_ids, uk_ids, prompt.path)
    (args.out / "report.md").write_text(report, encoding="utf-8")
    print(report)
    return 0


def render_report(args: argparse.Namespace, cfg: NoiseConfig, counts: Counter[str], stats: Counter[str],
                  sample: list[dict[str, str]], val_ids: set[int], uk_ids: set[int], prompt_path: Path) -> str:
    words = max(1, stats["words"])
    lines = ["# Synthetic pair generation report", "",
             f"seed {args.seed}, prompt `{prompt_path}`, noise scale {args.noise_scale}", "",
             f"- train examples: {counts['train']}", f"- val examples: {counts['val']} (held-out books: {sorted(val_ids)})",
             f"- UK-style books: {sorted(uk_ids)}",
             f"- dropped by guardrail check: {counts['dropped_guardrail']}, duplicates: {counts['dropped_duplicate']}", "",
             "| split:category/style | count |", "|---|---:|"]
    lines += [f"| {k} | {v} |" for k, v in sorted(counts.items()) if ":" in k]
    lines += ["", "## Noise (over all simulated segments, before sampling)", "",
              f"segments {stats['segments']}, words {stats['words']}", "", "| event | count | per 100 words |", "|---|---:|---:|"]
    lines += [f"| {k} | {v} | {100 * v / words:.2f} |" for k, v in sorted(stats.items()) if k not in ("segments", "words")]
    lines += ["", "## Noise config", "", "```", json.dumps(asdict(cfg), indent=1), "```", "", "## 10 random examples", ""]
    for ex in sample:
        lines += [f"**{ex['id']}** ({ex['category']}, {ex['style']})", "", "```",
                  "context:  " + ex["context"][-300:].replace("\n", "⏎"),
                  "raw:      " + ex["raw"].replace("\n", "⏎"),
                  "input:    " + ex["model_input"].replace("\n", "⏎"),
                  "words:    " + ", ".join(ex.get("special_words", [])) + "  fixes " + str(ex.get("sw_fixes", []))
                  + " decoys " + str(ex.get("sw_decoys", [])),
                  "expected: " + ex["expected"].replace("\n", "⏎"), "```", ""]
    return "\n".join(lines)


if __name__ == "__main__":
    sys.exit(main())
