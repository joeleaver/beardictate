"""Checks the re-expressed modules (nano_torch.py) against transformers on
16 kHz mono WAV files: the frontend's features, then the greedy text.

    python check.py <model dir> <file.wav>...

Each line: the file, the largest feature difference, and `same` or `DIFF`
with both texts.
"""
import sys

import soundfile as sf
import torch
from transformers import AutoProcessor

import nano_torch

# ▁ <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|en|>
PROMPT = [13764, 7, 4, 5, 221, 62]
END = 3  # <|endoftext|>


def greedy(enc, dec, wav):
    with torch.inference_mode():
        ck, cv = enc(torch.from_numpy(wav)[None])
        # One dummy slot: ONNX Runtime refuses zero-length tensors.
        sk = torch.zeros(4, 1, 4, 1, 128)
        sv = sk.clone()
        tokens, offset, out = torch.tensor([PROMPT]), 0, []
        for _ in range(200):
            logits, sk, sv = dec(tokens, torch.tensor(offset), sk, sv, ck, cv)
            offset = sk.shape[3] - 1
            t = int(logits[0].argmax())
            if t == END:
                break
            out.append(t)
            tokens = torch.tensor([[t]])
    return out


def main() -> None:
    model, files = sys.argv[1], sys.argv[2:]
    proc = AutoProcessor.from_pretrained(model)
    proc.feature_extractor.dither = 0.0
    m, enc, dec = nano_torch.build(model)
    for f in files:
        wav, sr = sf.read(f, dtype="float32")
        if sr != 16000 or wav.ndim != 1:
            sys.exit(f"{f}: needs 16 kHz mono")
        inputs = proc.apply_transcription_request(wav, language="en")
        with torch.inference_mode():
            ref = proc.decode(m.generate(**inputs)[0], skip_special_tokens=True).strip()
            feats, _ = enc.fe(torch.from_numpy(wav)[None])
        want = inputs["input_features"]
        diff = (feats[0, : want.shape[1]] - want[0]).abs().max().item()
        got = proc.tokenizer.decode(greedy(enc, dec, wav), skip_special_tokens=True).strip()
        print(f, "featdiff", round(diff, 5), "same" if got == ref else "DIFF", "|", ref, "|", got)


if __name__ == "__main__":
    main()
