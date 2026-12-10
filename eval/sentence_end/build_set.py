"""Builds the sentence-end set: pauses between testers' segments, with audio keys.

The first export (`--main`) gives the rejoin study's pick (`eval/rejoin`,
`segments.pick`, seed 7) and `--extra` more pauses from that install's other
sessions. Every further export (`--other`) gives up to `--per-install` pauses
from its runs. Runs are as `segments.runs` makes them: consecutive segments
of one session and one mode, each with audio, said within 10 s of the one
before.

Installs are written as `A`, `B`, `C` in the order given, never their ids.
Everything goes to the data directory, outside the repo (testers' words):

  pauses.jsonl   id, install, session, a_audio, b_audio, pause_ms, list_mode,
                 wait_setting, before, a_text, b_text, after

Usage: build_set.py --data DIR --main main.jsonl [--extra 400]
                    [--other other.jsonl ...] [--per-install 600] [--seed 7]
"""

from __future__ import annotations

import argparse
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rejoin"))
import segments  # noqa: E402  (eval/rejoin)


def side_info(export: str) -> dict[tuple[str, int], dict]:
    """Each segment's audio key and the sentence wait it was said with."""
    out = {}
    with open(export, encoding="utf-8") as lines:
        for line in lines:
            row = json.loads(line)
            if row.get("segment") is None:
                continue
            settings = row.get("settings") or {}
            out[(row["session"], row["segment"])] = {"audio": row.get("audio"),
                                                    "wait": settings.get("sentence_wait_secs")}
    return out


def pauses(run: list[segments.Seg], info: dict, install: str, prefix: str) -> list[dict]:
    rows = []
    for i in range(len(run) - 1):
        a, b = run[i], run[i + 1]
        ia, ib = info[(a.session, a.segment)], info[(b.session, b.segment)]
        rows.append({
            "id": f"{prefix}.{i}",
            "install": install,
            "session": a.session[:8],
            "a_audio": ia["audio"],
            "b_audio": ib["audio"],
            "pause_ms": b.pause_ms,
            "list_mode": a.list_mode,
            "wait_setting": ia["wait"] or 1.5,
            "before": run[i - 1].text if i > 0 else "",
            "a_text": a.text,
            "b_text": b.text,
            "after": run[i + 2].text if i + 2 < len(run) else "",
        })
    return rows


def take(candidates: list[list[segments.Seg]], want: int, rng: random.Random) -> list[list[segments.Seg]]:
    """Random runs until `want` pauses are covered."""
    rng.shuffle(candidates)
    chosen, have = [], 0
    for run in candidates:
        if have >= want:
            break
        chosen.append(run)
        have += len(run) - 1
    return chosen


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", required=True)
    parser.add_argument("--main", required=True)
    parser.add_argument("--extra", type=int, default=400)
    parser.add_argument("--other", nargs="*", default=[])
    parser.add_argument("--per-install", type=int, default=600)
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()
    data = segments.data_dir(args.data)
    rows: list[dict] = []

    sessions = segments.load_segments(args.main)
    info = side_info(args.main)
    picked = segments.pick(sessions, args.seed)
    for index, run in enumerate(picked):
        rows += pauses(run, info, "A", f"r{index:03d}")
    used = {run[0].session for run in picked if not run[0].list_mode}
    rng = random.Random(args.seed)
    rest = [r for s, segs in sessions.items() if s not in used for r in segments.runs(segs) if not r[0].list_mode]
    for index, run in enumerate(take(rest, args.extra, rng)):
        rows += pauses(run, info, "A", f"x{index:03d}")

    for n, export in enumerate(args.other):
        install = chr(ord("B") + n)
        sessions = segments.load_segments(export)
        info = side_info(export)
        runs = [r for segs in sessions.values() for r in segments.runs(segs)]
        for index, run in enumerate(take(runs, args.per_install, rng)):
            rows += pauses(run, info, install, f"{install.lower()}{index:03d}")

    with open(data / "pauses.jsonl", "w", encoding="utf-8") as out:
        for row in rows:
            out.write(json.dumps(row) + "\n")
    by = {}
    for row in rows:
        key = (row["install"], "list" if row["list_mode"] else "normal")
        by[key] = by.get(key, 0) + 1
    print(f"{len(rows)} pauses: " + ", ".join(f"{i} {m} {n}" for (i, m), n in sorted(by.items())))


if __name__ == "__main__":
    main()
