"""What the recognizers say at each pause, from segment A's recording alone.

- `nemotron`: the app's Nemotron (sherpa-onnx, greedy, int8) as the listener
  runs it: 0.3 s of silence ahead, the recording, then `hold()`'s 0.6 s of
  silence, and the text decoded then. Its last mark is what Nemotron says
  at the pause before any next words (`crates/bd-asr/src/nemotron.rs`).
- `nemotron_finish_mark`: the mark Nemotron writes when the stream is then
  finished (`finish()`: 0.8 s more silence and the input's end).
- `nano`: Nano's p(. ? !) at the step after the last word, from `nanod`
  (`docs/research/2026-12-nano-decoder.md`), given its output jsonl; and
  `nano_held`, the same on A with the utterances held before it
  (context_wavs.py).

The stream here starts at A; in the app it may hold earlier utterances of
the same sentence too.

Writes `<data>/asr.jsonl`: id, nemotron_text, nemotron_mark, nemotron_finish_mark,
p_end_nano, p_end_nano_held.
Usage: asr_cues.py --data DIR --audio FLAC_DIR --nemotron MODEL_DIR
                   [--wav-out DIR] [--nano nanod.jsonl] [--nano-held nanod.jsonl]
--wav-out writes each recording as 16 kHz WAV for nanod first.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np
import soundfile as sf

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rejoin"))
import segments  # noqa: E402
from features import flac_name  # noqa: E402

RATE = 16_000
LEAD, HOLD, TAIL = int(0.3 * RATE), int(0.6 * RATE), int(0.8 * RATE)


def nemotron(model_dir: str):
    import sherpa_onnx
    return sherpa_onnx.OnlineRecognizer.from_transducer(
        encoder=f"{model_dir}/encoder.int8.onnx", decoder=f"{model_dir}/decoder.int8.onnx",
        joiner=f"{model_dir}/joiner.int8.onnx", tokens=f"{model_dir}/tokens.txt", num_threads=4,
        decoding_method="greedy_search")


def held_text(rec, x: np.ndarray) -> tuple[str, str]:
    s = rec.create_stream()
    s.accept_waveform(RATE, np.zeros(LEAD, np.float32))
    for i in range(0, len(x), RATE // 10):  # 100 ms chunks, as live audio comes
        s.accept_waveform(RATE, x[i:i + RATE // 10])
        while rec.is_ready(s):
            rec.decode_stream(s)
    s.accept_waveform(RATE, np.zeros(HOLD, np.float32))
    while rec.is_ready(s):
        rec.decode_stream(s)
    held = rec.get_result(s).strip()
    # What the listener's close would give: `finish()`'s 0.8 s more, then the end.
    s.accept_waveform(RATE, np.zeros(TAIL, np.float32))
    s.input_finished()
    while rec.is_ready(s):
        rec.decode_stream(s)
    return held, rec.get_result(s).strip()


def mark(text: str) -> str:
    t = text.rstrip().rstrip("\"'”’)")
    return t[-1] if t and t[-1] in ".?!," else ""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", required=True)
    parser.add_argument("--audio", required=True)
    parser.add_argument("--nemotron", required=True)
    parser.add_argument("--wav-out")
    parser.add_argument("--nano")
    parser.add_argument("--nano-held", help="nanod's output on context_wavs.py's WAVs")
    args = parser.parse_args()
    data = segments.data_dir(args.data)
    rows = [json.loads(line) for line in open(data / "pauses.jsonl", encoding="utf-8")]
    def p_end(path: str | None) -> dict:
        out = {}
        for d in map(json.loads, open(path, encoding="utf-8")) if path else []:
            out[d["id"]] = sum(math.exp(d["end"][k]) for k in ("period", "question", "exclaim"))
        return out

    nano, nano_held = p_end(args.nano), p_end(args.nano_held)
    rec = nemotron(args.nemotron)
    if args.wav_out:
        Path(args.wav_out).mkdir(parents=True, exist_ok=True)
    with open(data / "asr.jsonl", "w", encoding="utf-8") as out:
        for r in rows:
            x, sr = sf.read(Path(args.audio) / flac_name(r["a_audio"]), dtype="float32")
            assert sr == RATE
            if args.wav_out:
                sf.write(Path(args.wav_out) / f"{r['id']}.wav", x, RATE, subtype="PCM_16")
            text, finished = held_text(rec, x)
            out.write(json.dumps({"id": r["id"], "nemotron_text": text, "nemotron_mark": mark(text),
                                  "nemotron_finish_mark": mark(finished),
                                  "p_end_nano": nano.get(r["id"]), "p_end_nano_held": nano_held.get(r["id"])}) + "\n")
    print(f"{len(rows)} pauses, nano for {len(nano)}")


if __name__ == "__main__":
    main()
