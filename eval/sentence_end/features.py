"""Audio cues at each pause, from segment A's recording.

A segment's recording is the speech plus the segmenter's padding (0.2 s each
side, `SegmenterConfig::padding`), so its last 0.2 s is the start of the
pause. Everything here is what the app would have when the VAD stops the
utterance (0.6 s into the pause), less the 0.4 s of pause the recording
doesn't hold.

Per pause, written to `<data>/features.jsonl`:
- prosody at the last word (Praat through parselmouth): the pitch slope over
  the last 200 / 300 / 400 ms of voicing (semitones a second), the last
  100 ms's pitch against the speaker's median (the session's) and against
  the utterance's own, the energy slope over the last 300 ms of speech, the
  last voiced stretch's length against the speaker's median stretch (final
  lengthening), and the unvoiced time between the last voicing and the
  speech's end;
- the pause: the 0.2 s tail's level against the speech's, and the
  zipformer-small AudioSet tagger's Breathing, Sigh, Humming, Hum, Gasp and
  highest speech-class scores on the last 0.5 s and 1 s of the recording.

Usage: features.py --data DIR --audio FLAC_DIR --tagger MODEL_DIR [--jobs 8]
FLAC files are named as fetch_audio.sh names them.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
import parselmouth
import soundfile as sf

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rejoin"))
import segments  # noqa: E402

RATE = 16_000
PAD = 0.2  # segmenter padding after the speech
STEP = 0.01  # pitch and intensity frame step
SPEECH_CLASSES = ("Speech", "Male speech, man speaking", "Female speech, woman speaking", "Child speech, kid speaking",
                  "Conversation", "Narration, monologue", "Babbling", "Whispering", "Speech synthesizer")
PAUSE_CLASSES = ("Breathing", "Sigh", "Humming", "Hum", "Gasp")


def flac_name(key: str) -> str:
    """audio/<install>/<session>/<n>.flac → <install[:4]>_<session[:8]>_<n>.flac"""
    _, install, session, name = key.split("/")
    return f"{install[:4]}_{session[:8]}_{name}"


def semitones(hz: np.ndarray) -> np.ndarray:
    return 12 * np.log2(hz / 100.0)


def slope(t: np.ndarray, y: np.ndarray) -> float:
    if len(t) < 4 or np.ptp(t) <= 0:
        return math.nan
    return float(np.polyfit(t, y, 1)[0])


def stretches(voiced: np.ndarray) -> list[tuple[int, int]]:
    """Runs of voiced frames (start, end exclusive), bridging one-frame gaps."""
    out, start, gap = [], None, 0
    for i, v in enumerate(voiced):
        if v:
            if start is None:
                start = i
            gap = 0
            last = i
        elif start is not None:
            gap += 1
            if gap > 1:
                out.append((start, last + 1))
                start = None
    if start is not None:
        out.append((start, last + 1))
    return out


def prosody(path: str) -> dict:
    x, sr = sf.read(path, dtype="float64")
    if x.ndim > 1:
        x = x.mean(1)
    assert sr == RATE, path
    snd = parselmouth.Sound(x, RATE)
    dur = len(x) / RATE
    speech_end = max(dur - PAD, 0.05)
    pitch = snd.to_pitch_ac(time_step=STEP, pitch_floor=60, pitch_ceiling=500)
    f0 = pitch.selected_array["frequency"]
    ts = pitch.xs()
    voiced = f0 > 0
    r: dict = {"dur": dur, "voiced_frames": int(voiced.sum())}
    if voiced.sum() < 5:
        return r
    st = semitones(np.where(voiced, f0, np.nan))
    r["clip_median_st"] = float(np.nanmedian(st))
    runs = stretches(voiced)
    r["stretches"] = [(b - a) * STEP for a, b in runs]
    a, b = runs[-1]
    t_last = ts[b - 1]
    r["last_stretch"] = (b - a) * STEP
    r["unvoiced_tail"] = max(speech_end - t_last, 0.0)
    for w in (0.2, 0.3, 0.4):
        sel = voiced & (ts >= t_last - w) & (ts <= t_last)
        r[f"pitch_slope_{int(w * 1000)}"] = slope(ts[sel], st[sel])
    sel = voiced & (ts >= t_last - 0.1) & (ts <= t_last)
    r["final_st"] = float(np.nanmedian(st[sel]))
    r["final_vs_clip"] = r["final_st"] - r["clip_median_st"]
    inten = snd.to_intensity(minimum_pitch=75, time_step=STEP)
    db = inten.values[0]
    ti = inten.xs()
    sel = (ti >= speech_end - 0.3) & (ti <= speech_end)
    r["energy_slope"] = slope(ti[sel], db[sel])
    speech_db = float(np.quantile(db[ti <= speech_end], 0.9)) if (ti <= speech_end).any() else math.nan
    tail = x[int(speech_end * RATE):]
    tail_db = 10 * math.log10(float(np.mean(tail**2)) + 1e-12) if len(tail) else math.nan
    whole_db = 10 * math.log10(float(np.mean(x[:int(speech_end * RATE)]**2)) + 1e-12)
    r["tail_vs_speech_db"] = tail_db - whole_db
    sel = (ti >= speech_end - 0.1) & (ti <= speech_end)
    r["final_energy_vs_speech"] = float(np.mean(db[sel])) - speech_db if sel.any() else math.nan
    return r


def tagger(model_dir: str, threads: int):
    import sherpa_onnx
    mc = sherpa_onnx.AudioTaggingModelConfig(
        zipformer=sherpa_onnx.OfflineZipformerAudioTaggingModelConfig(model=f"{model_dir}/model.int8.onnx"),
        num_threads=threads)
    labels = [row[2] for row in csv.reader(open(f"{model_dir}/class_labels_indices.csv"))][1:]
    tag = sherpa_onnx.AudioTagging(
        sherpa_onnx.AudioTaggingConfig(model=mc, labels=f"{model_dir}/class_labels_indices.csv", top_k=len(labels)))
    return tag, labels


def tag_scores(tag, labels: list[str], x: np.ndarray) -> dict:
    s = tag.create_stream()
    s.accept_waveform(RATE, np.ascontiguousarray(x, np.float32))
    pr = np.zeros(len(labels))
    for e in tag.compute(s):
        pr[e.index] = e.prob
    out = {c: float(pr[labels.index(c)]) for c in PAUSE_CLASSES}
    out["speech"] = float(max(pr[labels.index(c)] for c in SPEECH_CLASSES))
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", required=True)
    parser.add_argument("--audio", required=True)
    parser.add_argument("--tagger", required=True)
    parser.add_argument("--jobs", type=int, default=8)
    args = parser.parse_args()
    data = segments.data_dir(args.data)
    rows = [json.loads(line) for line in open(data / "pauses.jsonl", encoding="utf-8")]
    paths = {r["id"]: str(Path(args.audio) / flac_name(r["a_audio"])) for r in rows}
    have = {i: p for i, p in paths.items() if Path(p).exists()}
    with ProcessPoolExecutor(args.jobs) as pool:
        pros = dict(zip(have, pool.map(prosody, have.values(), chunksize=8)))

    # The speaker's own medians, from every clip of the session in the set.
    by_session: dict[str, list[dict]] = {}
    for r in rows:
        if r["id"] in pros:
            by_session.setdefault(r["session"], []).append(pros[r["id"]])
    med = {}
    for s, ps in by_session.items():
        sts = [p["clip_median_st"] for p in ps if "clip_median_st" in p]
        strs = [d for p in ps for d in p.get("stretches", [])]
        med[s] = (float(np.median(sts)) if sts else math.nan, float(np.median(strs)) if strs else math.nan)

    tag, labels = tagger(args.tagger, args.jobs)
    with open(data / "features.jsonl", "w", encoding="utf-8") as out:
        for r in rows:
            p = pros.get(r["id"])
            f: dict = {"id": r["id"], "audio": p is not None}
            if p is not None:
                f.update({k: v for k, v in p.items() if k != "stretches"})
                st_med, stretch_med = med[r["session"]]
                if "final_st" in p:
                    f["final_vs_speaker"] = p["final_st"] - st_med
                    f["lengthening"] = p["last_stretch"] / stretch_med
                x, _ = sf.read(have[r["id"]], dtype="float32")
                for w in (0.5, 1.0):
                    for k, v in tag_scores(tag, labels, x[-int(w * RATE):]).items():
                        f[f"tag{int(w * 10)}_{k}"] = v
            out.write(json.dumps(f) + "\n")
    print(f"{len(rows)} pauses, {len(pros)} with audio")


if __name__ == "__main__":
    main()
