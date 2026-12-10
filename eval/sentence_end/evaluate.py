"""Scores cues for "the sentence ended here" at a pause, and the variable wait
built from them, against today's fixed sentence wait.

Reads from the data directory: pauses.jsonl (build_set.py), labels.jsonl
(`mid`/`end`/`unsure`, label_prompt.md in eval/rejoin), features.jsonl
(features.py) and asr.jsonl (asr_cues.py).

Pauses labelled `unsure`, and those after which the speaker only said a mark
("question mark") or began with a command, aren't scored, as in eval/rejoin.

Clock: seconds after the speech ended. The VAD stops the utterance 0.6 s in;
a wait of w closes the sentence at 0.6 + w; the speaker went on at
pause_ms + 0.4 (the recordings' 0.2 s padding each side). Today's listener
waits 8/3 of its wait after an UNFINISHED word; every policy here keeps that.

- A real end closes at min(deadline, went on): when the speaker goes on
  first, Nemotron ends it as the next words come.
- A mid-sentence pause is wrongly closed when the deadline comes first.

Models are fitted and their thresholds chosen on training folds only:
held out by session (10 folds grouped by session) and by install (each
install in turn). A variable wait around a base wait W (1.5 s
or 3 s) closes 0.6 s after the VAD when the model's p(end) reaches t_hi,
waits max(4 s, W) when it is under t_lo, and W otherwise. The thresholds
are the pair that, on the training folds, closes real ends soonest on
average with no more wrongly closed mid-sentence pauses than the fixed W
there ("as safe as 1.5 s", "as safe as 3 s"). A patient wait keeps 1.5 s
and waits 4 s only where p(end) is under the training folds' highest
threshold that delays at most 3 % (or 10 %) of the real ends 1.5 s closes.
`tradeoff` and `patience` are descriptive curves on the held-out p(end).

Usage: evaluate.py --data DIR [--json results.json]
Prints aggregates only (no ids, no text).
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path

import numpy as np
from sklearn.linear_model import LogisticRegression
from sklearn.metrics import roc_auc_score
from sklearn.model_selection import GroupKFold

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rejoin"))
import segments  # noqa: E402
from score import COMMANDS, DANGLING, MARKS  # noqa: E402  (eval/rejoin/score.py)

VAD = 0.6
PAD = 0.4
FAST, SLOW = 0.6, 4.0
# Patience: the share of real ends the 1.5 s wait closes that waiting 4 s at
# a likely mid-sentence pause may delay, on the training folds.
PATIENCE = (0.03, 0.1)
FILLERS = {"um", "uh", "uhm", "umm", "hmm", "hm", "er", "erm", "ah", "mm", "mhm"}

AUDIO = ["pitch_slope_200", "pitch_slope_300", "pitch_slope_400", "final_vs_speaker", "final_vs_clip", "energy_slope",
         "final_energy_vs_speech", "lengthening", "last_stretch", "unvoiced_tail"]
PAUSE = ["tail_vs_speech_db"] + [f"tag{w}_{c}" for w in (5, 10)
                                 for c in ("Breathing", "Sigh", "Humming", "Hum", "Gasp", "speech")]
# Nemotron's own mark on the last word isn't here: it wrote none at any pause,
# at hold() or at finish() (asr_cues.py), so there is nothing to learn from.
TEXT = ["unfinished", "dangling", "filler_end", "a_words_log"]
NANO = ["nano_held_logit"]
GROUPS = {"prosody": AUDIO, "pause": PAUSE, "text": TEXT, "nano": NANO}


def bare(word: str) -> str:
    return re.sub(r"[^\w']", "", word.lower())


def text_features(p: dict, asr: dict) -> dict:
    """Only what the listener has at the pause: A's words, without the mark
    (Nemotron doesn't punctuate the last word before it hears more)."""
    words = re.sub(r"[.?!,]\s*$", "", p["a_text"].rstrip()).split()
    last = bare(words[-1]) if words else ""
    return {"unfinished": float(last in segments.UNFINISHED), "dangling": float(last in DANGLING),
            "filler_end": float(last in FILLERS), "a_words_log": math.log1p(len(words)),
            "nemotron_marked": float(asr.get("nemotron_mark", "") in (".", "?", "!")),
            "nemotron_finish_marked": float(asr.get("nemotron_finish_mark", "") in (".", "?", "!"))}


def logit(pe: float | None) -> float:
    if pe is None:
        return math.nan
    pe = min(max(pe, 1e-6), 1 - 1e-6)
    return math.log(pe / (1 - pe))


def load(data: Path) -> list[dict]:
    read = lambda name: [json.loads(line) for line in open(data / name, encoding="utf-8")]
    labels = {r["id"]: r["label"] for r in read("labels.jsonl")}
    feats = {r["id"]: r for r in read("features.jsonl")}
    asr = {r["id"]: r for r in read("asr.jsonl")}
    rows = []
    for p in read("pauses.jsonl"):
        b = p["b_text"].strip()
        row = dict(p)
        row["label"] = labels.get(p["id"])
        row["left_out"] = ("unsure" if row["label"] not in ("mid", "end") else
                           "mark" if MARKS.match(b) else "command" if COMMANDS.match(b) else None)
        a = asr.get(p["id"], {})
        f = {k: feats[p["id"]].get(k, math.nan) for k in AUDIO + PAUSE}
        f.update(text_features(p, a))
        f["nano_logit"] = logit(a.get("p_end_nano"))
        f["nano_held_logit"] = logit(a.get("p_end_nano_held"))
        row["f"] = f
        row["gap"] = p["pause_ms"] / 1000 + PAD
        row["y"] = 1 if row["label"] == "end" else 0
        f["_label"] = float(row["y"])  # only for the "perfect cue" reference line
        rows.append(row)
    return rows


def matrix(rows: list[dict], names: list[str]) -> np.ndarray:
    return np.array([[r["f"].get(n, math.nan) for n in names] for r in rows], dtype=float)


class Model:
    """Standardized logistic regression; a missing value becomes the training
    median plus a missing flag. sklearn's default L2 strength (nothing tuned)."""

    def __init__(self, names: list[str]):
        self.names = names

    def fit(self, x: np.ndarray, y: np.ndarray) -> "Model":
        self.med = np.nanmedian(x, axis=0)
        self.med = np.where(np.isnan(self.med), 0.0, self.med)
        z = self._fill(x)
        self.mu, self.sd = z.mean(0), z.std(0) + 1e-9
        self.lr = LogisticRegression(max_iter=2000).fit((z - self.mu) / self.sd, y)
        return self

    def _fill(self, x: np.ndarray) -> np.ndarray:
        miss = np.isnan(x)
        return np.hstack([np.where(miss, self.med, x), miss.astype(float)])

    def p(self, x: np.ndarray) -> np.ndarray:
        return self.lr.predict_proba((self._fill(x) - self.mu) / self.sd)[:, 1]


def deadline_fixed(r: dict, wait: float) -> float:
    return VAD + (wait * 8 / 3 if r["f"]["unfinished"] else wait)


def deadlines_var(unfinished: np.ndarray, p: np.ndarray, wait: float, t_hi: float, t_lo: float) -> np.ndarray:
    """The variable wait around the user's own: 0.6 s when p(end) reaches
    t_hi, at least 4 s when it is under t_lo, else the user's wait; after an
    UNFINISHED word, today's longer wait whatever p says."""
    d = np.where(p >= t_hi, FAST, np.where(p < t_lo, max(SLOW, wait), wait))
    return VAD + np.where(unfinished, wait * 8 / 3, d)


def outcome(rows: list[dict], deadlines, base_wait: float = 1.5) -> dict:
    """Against the fixed `base_wait`: "sooner" and "later" count real ends."""
    deadlines = np.asarray(deadlines, dtype=float)
    ends = [(r, d) for r, d in zip(rows, deadlines) if r["y"] == 1]
    mids = [(r, d) for r, d in zip(rows, deadlines) if r["y"] == 0]
    base = [min(deadline_fixed(r, base_wait), r["gap"]) for r, _ in ends]
    close = [min(d, r["gap"]) for r, d in ends]
    # The real ends this policy or the fixed wait closes itself (its deadline
    # before the speaker went on): where the wait shows.
    decided = [c for c, (r, d) in zip(close, ends) if d < r["gap"] or deadline_fixed(r, base_wait) < r["gap"]]
    return {
        "ends": len(ends),
        "mids": len(mids),
        "wrongly_closed": sum(1 for r, d in mids if d < r["gap"]),
        "median_close": float(np.median(close)) if close else math.nan,
        "decided": len(decided),
        "median_close_decided": float(np.median(decided)) if decided else math.nan,
        "mean_close_decided": float(np.mean(decided)) if decided else math.nan,
        "sooner": sum(1 for c, b in zip(close, base) if c < b - 1e-9),
        "later": sum(1 for c, b in zip(close, base) if c > b + 1e-9),
    }


def pick_thresholds(rows: list[dict], p: np.ndarray, wait: float) -> tuple[float, float]:
    """On training pauses: the (t_hi, t_lo) with the lowest mean time to close
    a real end, among those whose wrongly closed mid-sentence pauses are no
    more than the fixed wait's own there. Candidates are p's 2.5 % quantiles."""
    y = np.array([r["y"] for r in rows])
    gap = np.array([r["gap"] for r in rows])
    unf = np.array([bool(r["f"]["unfinished"]) for r in rows])
    budget = int(((y == 0) & (np.array([deadline_fixed(r, wait) for r in rows]) < gap)).sum())
    qs = np.unique(np.concatenate([np.quantile(p, np.linspace(0, 1, 41)), [1.01]]))
    best = (math.inf, 1.01, -1.0)
    for t_hi in qs:
        for t_lo in qs[qs <= t_hi]:
            d = deadlines_var(unf, p, wait, t_hi, t_lo)
            if ((y == 0) & (d < gap)).sum() > budget:
                continue
            mean_close = float(np.minimum(d, gap)[y == 1].mean())
            if mean_close < best[0] - 1e-12:
                best = (mean_close, float(t_hi), float(t_lo))
    return best[1], best[2]


def pick_patience(rows: list[dict], p: np.ndarray, share: float) -> float:
    """On training pauses: the highest t_lo (wait 4 s under it, else 1.5 s)
    that delays at most `share` of the real ends the 1.5 s wait closes."""
    y = np.array([r["y"] for r in rows])
    gap = np.array([r["gap"] for r in rows])
    unf = np.array([bool(r["f"]["unfinished"]) for r in rows])
    fixed = np.array([deadline_fixed(r, 1.5) for r in rows])
    allowed = share * int(((y == 1) & (fixed < gap)).sum())
    best = -1.0
    for t in np.unique(p):
        d = deadlines_var(unf, p, 1.5, 2.0, t)
        if ((y == 1) & (np.minimum(d, gap) > np.minimum(fixed, gap) + 1e-9)).sum() <= allowed:
            best = max(best, float(t))
    return best


def cross_val(rows: list[dict], names: list[str], folds) -> dict:
    """Out-of-fold p(end) and, per fixed wait, the variable wait's deadlines."""
    x, y = matrix(rows, names), np.array([r["y"] for r in rows])
    unf = np.array([bool(r["f"]["unfinished"]) for r in rows])
    p = np.full(len(rows), np.nan)
    dl = {1.5: np.full(len(rows), np.nan), 3.0: np.full(len(rows), np.nan)}
    patient = {share: np.full(len(rows), np.nan) for share in PATIENCE}
    for train, test in folds:
        tr = [rows[i] for i in train]
        m = Model(names).fit(x[train], y[train])
        p[test] = m.p(x[test])
        ptr = m.p(x[train])
        for wait in dl:
            t_hi, t_lo = pick_thresholds(tr, ptr, wait)
            dl[wait][test] = deadlines_var(unf[test], p[test], wait, t_hi, t_lo)
        for share in PATIENCE:
            t_lo = pick_patience(tr, ptr, share)
            patient[share][test] = deadlines_var(unf[test], p[test], 1.5, 2.0, t_lo)
    assert not np.isnan(p).any(), "every pause is tested once"
    return {"p": p, "deadlines": dl, "patient": patient}


def tradeoff(rows: list[dict], p: np.ndarray, wait: float, extra: tuple[int, ...] = (0, 3, 6, 12)) -> dict:
    """Descriptive, on out-of-fold p(end): with one threshold over all the
    pauses (0.6 s when p reaches it, else the fixed wait), the most real ends
    closed sooner for at most `extra` more wrongly closed mid-sentence pauses
    than the fixed wait. Picking the threshold here sees the test pauses, so
    this is what a cue could do at best, not what a shipped one would."""
    y = np.array([r["y"] for r in rows])
    gap = np.array([r["gap"] for r in rows])
    unf = np.array([bool(r["f"]["unfinished"]) for r in rows])
    fixed = np.array([deadline_fixed(r, wait) for r in rows])
    base_wrong = int(((y == 0) & (fixed < gap)).sum())
    out = {}
    for k in extra:
        best = 0
        for t in np.unique(p):
            d = deadlines_var(unf, p, wait, t, -1.0)
            if ((y == 0) & (d < gap)).sum() <= base_wrong + k:
                best = max(best, int(((y == 1) & (np.minimum(d, gap) < np.minimum(fixed, gap) - 1e-9)).sum()))
        out[f"+{k}"] = best
    return out


def patience(rows: list[dict], p: np.ndarray, delayed: tuple[int, ...] = (10, 25, 50, 100, 150)) -> dict:
    """Descriptive, on out-of-fold p(end): with the 1.5 s wait, waiting 4 s
    instead when p is under one threshold; of the mid-sentence pauses 1.5 s
    closes wrongly, the most it saves while delaying at most `delayed` of the
    real ends 1.5 s closes itself. (A fixed 3 s saves most of them and delays
    all of those ends.) Same caveat as `tradeoff`."""
    y = np.array([r["y"] for r in rows])
    gap = np.array([r["gap"] for r in rows])
    unf = np.array([bool(r["f"]["unfinished"]) for r in rows])
    fixed = np.array([deadline_fixed(r, 1.5) for r in rows])
    wrong = (y == 0) & (fixed < gap)
    out = {"wrong at 1.5 s": int(wrong.sum()), "ends 1.5 s closes": int(((y == 1) & (fixed < gap)).sum())}
    for k in delayed:
        best = 0
        for t in np.unique(p):
            d = deadlines_var(unf, p, 1.5, 2.0, t)
            later = int(((y == 1) & (np.minimum(d, gap) > np.minimum(fixed, gap) + 1e-9)).sum())
            if later <= k:
                best = max(best, int((wrong & (d >= gap)).sum()))
        out[f"saved, <= {k} ends later"] = best
    return out


def auc(y: np.ndarray, s: np.ndarray) -> float:
    ok = ~np.isnan(s)
    if ok.sum() < 10 or len(set(y[ok])) < 2:
        return math.nan
    return float(roc_auc_score(y[ok], s[ok]))


def session_folds(rows: list[dict], k: int = 10):
    groups = [f"{r['install']}:{r['session']}" for r in rows]
    return list(GroupKFold(n_splits=k).split(rows, groups=groups))


def install_folds(rows: list[dict]):
    """Each install in turn, against all the others."""
    out = []
    for held in sorted({r["install"] for r in rows}):
        test = [i for i, r in enumerate(rows) if r["install"] == held]
        train = [i for i, r in enumerate(rows) if r["install"] != held]
        out.append((np.array(train), np.array(test)))
    return out


def report(name: str, rows: list[dict], res: dict | None, out: dict) -> None:
    line = {"fixed 1.5 s": outcome(rows, [deadline_fixed(r, 1.5) for r in rows]),
            "fixed 3.0 s": outcome(rows, [deadline_fixed(r, 3.0) for r in rows])}
    if res is not None:
        y = np.array([r["y"] for r in rows])
        line["auc"] = auc(y, res["p"])
        line["var, as safe as 1.5 s"] = outcome(rows, res["deadlines"][1.5])
        line["var, as safe as 3.0 s"] = outcome(rows, res["deadlines"][3.0], 3.0)
        for share in PATIENCE:
            line[f"patient, delays <= {share:.0%}"] = outcome(rows, res["patient"][share])
        line["best one threshold, around 1.5 s"] = tradeoff(rows, res["p"], 1.5)
        line["best one threshold, around 3.0 s"] = tradeoff(rows, res["p"], 3.0)
        line["best patience threshold"] = patience(rows, res["p"])
    out[name] = line


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", required=True)
    parser.add_argument("--json")
    args = parser.parse_args()
    data = segments.data_dir(args.data)
    allrows = load(data)
    results: dict = {"counts": {}}
    for r in allrows:
        key = f"{r['install']} {'list' if r['list_mode'] else 'normal'} {r['left_out'] or r['label']}"
        results["counts"][key] = results["counts"].get(key, 0) + 1
    rows = [r for r in allrows if r["left_out"] is None]
    normal = [r for r in rows if not r["list_mode"]]
    listed = [r for r in rows if r["list_mode"]]

    # Each cue alone: AUC over the scored normal-mode pauses (> 0.5 = higher
    # means a sentence end), and the "decision" pauses (gap past 1.2 s, where
    # a fast close could be wrong).
    y = np.array([r["y"] for r in normal])
    decision = np.array([r["gap"] > VAD + FAST for r in normal])
    results["single"] = {}
    for n in AUDIO + PAUSE + TEXT + ["nemotron_marked", "nemotron_finish_marked", "nano_logit"] + NANO:
        s = matrix(normal, [n])[:, 0]
        results["single"][n] = {"auc": auc(y, s), "auc_decision": auc(y[decision], s[decision]),
                                "missing": int(np.isnan(s).sum())}

    sets = {"all": AUDIO + PAUSE + TEXT + NANO, "no nano": AUDIO + PAUSE + TEXT, "audio only": AUDIO + PAUSE,
            "prosody": AUDIO, "pause": PAUSE, "text": TEXT, "nano": NANO, "nano + text": NANO + TEXT,
            "nano, A alone": ["nano_logit"], "perfect cue (the label)": ["_label"]}
    for n in ("pitch_slope_300", "final_vs_speaker", "lengthening", "energy_slope", "tag10_Breathing"):
        sets[n] = [n]
    for split, folds_of in (("by session", session_folds), ("by install", install_folds)):
        results[split] = {}
        for mode, subset in (("normal", normal), ("list", listed)):
            if mode == "list" and split == "by install":
                continue  # one install has list mode
            k = min(10, len({r["session"] for r in subset}))
            folds = folds_of(subset) if split == "by install" else list(
                GroupKFold(n_splits=k).split(subset, groups=[f"{r['install']}:{r['session']}" for r in subset]))
            results[split][mode] = {}
            report("baseline", subset, None, results[split][mode])
            for name, names in sets.items():
                report(name, subset, cross_val(subset, names, folds), results[split][mode])
            if mode == "normal":
                # coefficients of the full model fitted on everything (for reading only)
                m = Model(sets["all"]).fit(matrix(subset, sets["all"]), np.array([r["y"] for r in subset]))
                coef = dict(zip(sets["all"], m.lr.coef_[0][:len(sets["all"])]))
                results[split][mode]["coef_all"] = {k: round(float(v), 3) for k, v in coef.items()}
    text = json.dumps(results, indent=1, default=float)
    if args.json:
        Path(args.json).write_text(text)
    print(text)


if __name__ == "__main__":
    main()
