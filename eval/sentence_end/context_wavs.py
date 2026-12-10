"""Segment A with the utterances the listener still holds before it, as one
WAV per pause, for `nanod`.

In the app, a stopped utterance's stream goes on into the next one when the
speaker speaks again before the sentence wait runs out, so at a pause the
recognizer has the whole held stretch, not A alone (Nano's chain decodes it
whole, up to a 12 s window: docs/research/2026-12-nano-complete.md). This
rebuilds that stretch from the run: going back from A while the pause before
it was shorter than today's deadline (0.6 s + 1.5 s, or 4 s after an
UNFINISHED word) and the stretch stays within 12 s, joining the recordings
with the pause's silence (at most 1.5 s, as `resume()` feeds Nemotron).

Usage: context_wavs.py --data DIR --audio FLAC_DIR --out WAV_DIR
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

import numpy as np
import soundfile as sf

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rejoin"))
import segments  # noqa: E402
from features import flac_name  # noqa: E402

RATE = 16_000
WINDOW = 12.0
MAX_GAP = 1.5


def deadline(a_text: str) -> float:
    """When the listener closes after A, at the default 1.5 s wait (4 s after
    an unfinished word). Testers on another wait are treated as on 1.5 s, as
    the study scores every policy at that default."""
    words = re.sub(r"[.?!,]\s*$", "", a_text.rstrip()).split()
    last = re.sub(r"[^\w']", "", words[-1].lower()) if words else ""
    return 0.6 + (4.0 if last in segments.UNFINISHED else 1.5)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", required=True)
    parser.add_argument("--audio", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    data = segments.data_dir(args.data)
    rows = {r["id"]: r for r in map(json.loads, open(data / "pauses.jsonl", encoding="utf-8"))}
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    held = 0
    for pid, r in rows.items():
        run, i = pid.rsplit(".", 1)
        x, _ = sf.read(Path(args.audio) / flac_name(r["a_audio"]), dtype="float32")
        parts = [x]
        total = len(x) / RATE
        j = int(i)
        while j > 0:
            prev = rows[f"{run}.{j - 1}"]  # its B is this stretch's first utterance
            gap = prev["pause_ms"] / 1000 + 0.4
            if gap >= deadline(prev["a_text"]):
                break
            y, _ = sf.read(Path(args.audio) / flac_name(prev["a_audio"]), dtype="float32")
            # the recordings hold 0.2 s of the pause each side already
            silence = np.zeros(int(min(prev["pause_ms"] / 1000, MAX_GAP) * RATE), np.float32)
            if total + (len(y) + len(silence)) / RATE > WINDOW:
                break
            parts[:0] = [y, silence]
            total += (len(y) + len(silence)) / RATE
            j -= 1
        held += len(parts) > 1
        sf.write(out / f"{pid}.wav", np.concatenate(parts), RATE, subtype="PCM_16")
    print(f"{len(rows)} pauses, {held} with earlier utterances held")


if __name__ == "__main__":
    main()
