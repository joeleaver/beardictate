"""Cohere Transcribe 2 Nano re-expressed as two exportable modules, reusing
the transformers weights and layer classes:

- Encoder (with the frontend): waveform [1, N] -> cross-attention K/V for
  each decoder layer [L, 1, 8, S, 128] (S = the valid encoder frames).
- DecoderStep: tokens [B, T] + offset + self-attention cache -> the last
  position's logits [B, V] and the cache grown by T.

Batch 1 per utterance (no padding), so masks are only the frontend's last
frame and whatever the subsampler drops. The feature extractor's dither
(1e-5, seeded) is left out. check.py compares these against transformers.
"""
import math, numpy as np, torch, torch.nn as nn, torch.nn.functional as F
from transformers.models.cohere_asr_v2 import modeling_cohere_asr_v2 as M

LOG_GUARD = 2 ** -24
EPS = 1e-5  # feature_extraction_cohere_asr.EPSILON


def load(mdir):
    from transformers import AutoModelForSpeechSeq2Seq
    m = AutoModelForSpeechSeq2Seq.from_pretrained(mdir, dtype=torch.float32, attn_implementation="eager").eval()
    return m


class Frontend(nn.Module):
    def __init__(self, mel_filters):  # mel_filters [128, 257]
        super().__init__()
        n_fft, win = 512, 400
        w = torch.hann_window(win, periodic=False, dtype=torch.float64)
        wp = torch.zeros(n_fft, dtype=torch.float64)
        off = (n_fft - win) // 2
        wp[off:off + win] = w
        k = torch.arange(n_fft // 2 + 1, dtype=torch.float64)[:, None]
        n = torch.arange(n_fft, dtype=torch.float64)[None, :]
        ang = 2 * math.pi * k * n / n_fft
        # rfft as two conv1d kernels with the window folded in: [257, 1, 512]
        self.register_buffer("cos_k", (torch.cos(ang) * wp).float()[:, None, :])
        self.register_buffer("sin_k", (-torch.sin(ang) * wp).float()[:, None, :])
        self.register_buffer("mel", mel_filters.float())

    def forward(self, wav):  # [1, N]
        n = wav.shape[1]
        x = torch.cat([wav[:, :1], wav[:, 1:] - 0.97 * wav[:, :-1]], dim=1)
        x = F.pad(x[:, None, :], (256, 256))  # center, constant
        re = F.conv1d(x, self.cos_k, stride=160)
        im = F.conv1d(x, self.sin_k, stride=160)
        pw = re * re + im * im  # [1, 257, T]
        mel = torch.log(torch.matmul(self.mel, pw) + LOG_GUARD).transpose(1, 2)  # [1, T, 128]
        T = mel.shape[1]
        L = n // 160
        mask = (torch.arange(T)[None, :] < L).to(mel.dtype)[..., None]  # [1, T, 1]
        Lf = mask.sum(1, keepdim=True)
        mean = (mel * mask).sum(1, keepdim=True) / Lf
        var = (((mel * mask) - mean) ** 2 * mask).sum(1, keepdim=True) / (Lf - 1)
        feats = (mel - mean) / (torch.sqrt(var) + EPS) * mask
        return feats, mask[..., 0]


class Encoder(nn.Module):
    def __init__(self, m):
        super().__init__()
        cfg = m.config
        self.fe = None
        self.enc = m.model.encoder
        self.proj = m.model.multi_modal_projector
        self.xattn = nn.ModuleList([l.encoder_attn for l in m.model.decoder.layers])

    def set_frontend(self, fe):
        self.fe = fe

    def forward(self, wav):
        feats, mask = self.fe(wav)
        enc = self.enc
        h = enc.subsampler(feats, mask)
        T = h.shape[1]
        lens = enc._get_subsampling_output_length(mask.sum(-1))  # [1]
        valid = torch.arange(T)[None, :] < lens[:, None]  # [1, T]
        pos = torch.arange(T)[None]
        pe = enc.rotary_emb(h, pos)
        add = torch.zeros(1, 1, T, T, dtype=h.dtype).masked_fill(~valid[:, None, None, :], torch.finfo(h.dtype).min)
        conv_mask = valid[:, None, None, :]
        for layer in enc.layers:
            h = layer(h, attention_mask=add, conv_mask=conv_mask, position_embeddings=pe)
        h = enc.out_norm(h)
        S = lens[0].long()
        h = h[:, :S]
        h = self.proj(h)  # [1, S, 1024]
        ks, vs = [], []
        for xa in self.xattn:
            k = xa.k_norm(xa.k_proj(h).view(1, -1, 8, 128)).transpose(1, 2)
            v = xa.v_proj(h).view(1, -1, 8, 128).transpose(1, 2)
            ks.append(k); vs.append(v)
        return torch.stack(ks), torch.stack(vs)  # [L, 1, 8, S, 128]


def rope(x, cos, sin):  # x [B, H, T, D]; cos/sin [T, D]
    d = x.shape[-1] // 2
    rot = torch.cat([-x[..., d:], x[..., :d]], dim=-1)
    return x * cos + rot * sin


class DecoderStep(nn.Module):
    def __init__(self, m):
        super().__init__()
        d = m.model.decoder
        self.emb = d.embed_tokens
        self.layers = d.layers
        self.norm = d.norm
        self.register_buffer("inv_freq", d.rotary_emb.inv_freq.clone())
        self.proj = m.proj_out

    def forward(self, tokens, offset, self_k, self_v, cross_k, cross_v):
        # tokens [B, T] int64; offset [] int64 (= past length P); self_k/v [L, B, 4, P, 128]
        # The cache's slot 0 is a dummy (ORT can't take a zero-length tensor):
        # always masked, and positions count from slot 1 (offset = P - 1).
        B, T = tokens.shape
        h = self.emb(tokens)
        pos = (torch.arange(T) + offset).float()
        fr = pos[:, None] * self.inv_freq[None, :]
        e = torch.cat([fr, fr], -1)
        cos, sin = e.cos(), e.sin()
        P = self_k.shape[3]
        qi = torch.arange(T)[:, None] + P
        kj = torch.arange(P + T)[None, :]
        causal = torch.zeros(T, P + T).masked_fill((kj > qi) | (kj == 0), torch.finfo(torch.float32).min)
        nk, nv = [], []
        for i, layer in enumerate(self.layers):
            sa = layer.self_attn
            r = h
            x = layer.input_layernorm(h)
            q = sa.q_norm(sa.q_proj(x).view(B, T, 8, 128)).transpose(1, 2)
            k = sa.k_norm(sa.k_proj(x).view(B, T, 4, 128)).transpose(1, 2)
            v = sa.v_proj(x).view(B, T, 4, 128).transpose(1, 2)
            q = rope(q, cos, sin); k = rope(k, cos, sin)
            k = torch.cat([self_k[i], k], 2); v = torch.cat([self_v[i], v], 2)
            nk.append(k); nv.append(v)
            kk = k.repeat_interleave(2, dim=1); vv = v.repeat_interleave(2, dim=1)
            a = torch.softmax(q @ kk.transpose(2, 3) * (128 ** -0.5) + causal, -1) @ vv
            h = r + sa.o_proj(a.transpose(1, 2).reshape(B, T, 1024))
            xa = layer.encoder_attn
            r = h
            x = layer.post_attention_layernorm(h)
            q = xa.q_norm(xa.q_proj(x).view(B, T, 8, 128)).transpose(1, 2)
            a = torch.softmax(q @ cross_k[i].transpose(2, 3) * (128 ** -0.5), -1) @ cross_v[i]
            h = r + xa.o_proj(a.transpose(1, 2).reshape(B, T, 1024))
            r = h
            h = r + layer.mlp(layer.final_layernorm(h))
        h = self.norm(h[:, -1])
        return self.proj(h), torch.stack(nk), torch.stack(nv)


class PointwiseAsLinear(nn.Module):
    """A kernel-1 Conv1d on [B, C, T] as a MatMul, so dynamic int8 covers it."""
    def __init__(self, conv):
        super().__init__()
        self.lin = nn.Linear(conv.in_channels, conv.out_channels, bias=conv.bias is not None)
        self.lin.weight.data = conv.weight.data[:, :, 0].clone()
        if conv.bias is not None:
            self.lin.bias.data = conv.bias.data.clone()

    def forward(self, x):
        return self.lin(x.transpose(1, 2)).transpose(1, 2)


def mel_filters():
    from transformers.models.cohere_asr.feature_extraction_cohere_asr import CohereAsrFeatureExtractor
    fe = CohereAsrFeatureExtractor(feature_size=128, sampling_rate=16000, n_fft=512, win_length=400, hop_length=160)
    return fe.mel_filters.contiguous()  # [128, 257]


def build(mdir):
    m = load(mdir)
    for layer in m.model.encoder.layers:
        layer.conv.pointwise_conv1 = PointwiseAsLinear(layer.conv.pointwise_conv1)
        layer.conv.pointwise_conv2 = PointwiseAsLinear(layer.conv.pointwise_conv2)
    enc = Encoder(m); enc.set_frontend(Frontend(mel_filters())); enc.eval()
    dec = DecoderStep(m).eval()
    return m, enc, dec
