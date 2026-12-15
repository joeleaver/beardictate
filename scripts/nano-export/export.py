"""Exports Nano to the ONNX files bd_asr::NanoAsr runs: encoder.int8.onnx,
decoder.int8.onnx and vocab.txt (see README.md).

    python export.py <model dir> <out dir>

The fp32 exports (encoder.onnx with its external data, decoder.onnx) are
kept in <out dir> beside the int8 files.
"""
import sys
from pathlib import Path

import torch
from onnxruntime.quantization import QuantType, quantize_dynamic

import nano_torch
import vocab

# The decoder's prompt: ▁ <|startofcontext|> <|startoftranscript|>; only
# its shape matters for tracing.
PROMPT = [13764, 7, 4]


def export(model: Path, out: Path) -> None:
    _, enc, dec = nano_torch.build(str(model))
    wav = torch.randn(1, 16000 * 3) * 0.1
    with torch.inference_mode():
        torch.onnx.export(
            enc, (wav,), out / "encoder.onnx",
            input_names=["wav"], output_names=["cross_k", "cross_v"],
            dynamic_axes={"wav": {1: "n"}, "cross_k": {3: "s"}, "cross_v": {3: "s"}},
            opset_version=17, dynamo=False, external_data=True,
        )
        ck, cv = enc(wav)
        b = 2
        args = (torch.tensor([PROMPT] * b), torch.tensor(3), torch.randn(4, b, 4, 4, 128), torch.randn(4, b, 4, 4, 128), ck, cv)
        torch.onnx.export(
            dec, args, out / "decoder.onnx",
            input_names=["tokens", "offset", "self_k", "self_v", "cross_k", "cross_v"],
            output_names=["logits", "new_self_k", "new_self_v"],
            dynamic_axes={
                "tokens": {0: "b", 1: "t"}, "self_k": {1: "b", 3: "p"}, "self_v": {1: "b", 3: "p"},
                "cross_k": {3: "s"}, "cross_v": {3: "s"}, "logits": {0: "b"},
                "new_self_k": {1: "b", 3: "pt"}, "new_self_v": {1: "b", 3: "pt"},
            },
            opset_version=17, dynamo=False,
        )
    print("exported fp32")


def quantize(out: Path) -> None:
    # Dynamic int8 on the MatMuls, one scale per tensor: per-channel on both
    # files scored the same word error on LibriSpeech
    # (docs/research/2026-12-nano-decoder.md). Unsigned weights (QUInt8), as
    # sherpa-onnx's int8 exports have: onnxruntime then multiplies with its
    # u8u8 kernels, Nemotron's, not the u8s8 ones. With signed weights, one
    # tester's Ryzen 7 7800X3D on Windows (AVX-512 VNNI) typed only ". . ."
    # while Nemotron worked (docs/research/2026-12-nano-dots.md).
    for name in ("encoder", "decoder"):
        quantize_dynamic(
            out / f"{name}.onnx", out / f"{name}.int8.onnx",
            op_types_to_quantize=["MatMul"], weight_type=QuantType.QUInt8,
            per_channel=False, use_external_data_format=False,
        )
        print(name, "quantized")


def main() -> None:
    model, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    export(model, out)
    quantize(out)
    vocab.write(model, out)


if __name__ == "__main__":
    main()
