"""Property tests for the simulator and segmenter: the target must always be
recoverable by allowed edits (the word guardrail must accept it)."""

from __future__ import annotations

import random
from collections import Counter

import commands
from segment import segments, split_sentences
from simulate import NoiseConfig, simulate
from textnorm import check_edits

PARS = [
    "“I don't know,” she said. “Maybe tomorrow, if the rain stops.”",
    "He laughed—a short, ugly sound—and turned away. The door slammed behind him.",
    "“Where are you going?” asked Mr. Brown.",
    "“To the river.” He folded the map. “Don't wait up, and don't tell your mother, whatever she asks you.”",
    "It was a long, long way down, and the rope was old; nobody spoke.",
    "“Well!” cried the old woman. “Of all the things to say to me, in my own kitchen, on a Sunday!”",
]


def test_guardrail_accepts_every_simulated_pair() -> None:
    rng = random.Random(0)
    stats: Counter[str] = Counter()
    noisy = NoiseConfig.scaled(4.0)
    noisy.command_span = noisy.command_para = 0.3
    for _ in range(300):
        for seg in segments(PARS, rng):
            raw = simulate(seg.expected, rng, noisy, stats)
            model_in = commands.apply(raw, seg.in_quote_at_start).text
            chk = check_edits(model_in, seg.expected)
            assert not chk.added, (seg.expected, raw, model_in, chk.added)
    assert stats["fillers"] and stats["repeats"] and stats["cmd_quote"] and stats["merges"]


def test_simulator_removes_quotes_and_breaks() -> None:
    rng = random.Random(1)
    for _ in range(50):
        raw = simulate("\n\n“Go.” He went.\n\n“Fine.”", rng, NoiseConfig(command_span=0, command_para=0), Counter())
        assert "“" not in raw and "\n" not in raw


def test_seeded_is_deterministic() -> None:
    a = simulate(PARS[3], random.Random(5), NoiseConfig(), Counter())
    b = simulate(PARS[3], random.Random(5), NoiseConfig(), Counter())
    assert a == b


def test_segments_close_quotes_at_sentence_boundaries() -> None:
    for seed in range(30):
        for seg in segments(PARS, random.Random(seed)):
            text = seg.expected
            depth = 1 if seg.in_quote_at_start else 0
            depth += text.count("“") - text.count("”")
            if not text.rstrip().endswith((",", "—", ";", ":")):
                assert depth == 0, text


def test_split_sentences_respects_abbreviations() -> None:
    assert split_sentences("Mr. Brown came. He sat.") == ["Mr. Brown came.", "He sat."]
    assert split_sentences("“Go!” He went.") == ["“Go!”", "He went."]


def test_special_word_pairs_pass_guardrail_with_sound_alike_fixes() -> None:
    import argparse
    import re

    import make_pairs
    import special_words as sw

    lex = {"books": {"1": {"names": ["Brown"], "renames": {"Brown": "Teskar"}, "extra": ["Kael", "Port Varrow"]}},
           "vocab": {"desk": 50, "car": 80, "kale": 5, "port": 20, "barrow": 3, "the": 900, "brown": 30}}
    bank = {"Teskar": {"usable": ["desk car", "Tesker"]}, "Kael": {"usable": ["kale"]}}
    args = argparse.Namespace(sw_empty=0.1, sw_miss=0.8, sw_decoy=0.5)
    swords = make_pairs.SpecialWords(lex, bank, args)
    renames, pool, invented = swords.book(1)
    pars = [make_pairs.rename(p, renames) for p in PARS]
    rng = random.Random(3)
    stats: Counter[str] = Counter()
    fixes_seen = decoys_seen = 0
    noisy = NoiseConfig.scaled(3.0)
    for _ in range(200):
        for seg in segments(pars, rng):
            listed, ph, heard, fixes, decoys = swords.plan(seg.expected, pool, invented, rng, stats)
            raw = make_pairs.resolve_placeholders(simulate(ph, rng, noisy, stats), fixes)
            assert "⟦" not in raw
            model_in = commands.apply(raw, seg.in_quote_at_start).text
            assert not check_edits(model_in, heard).added, (heard, model_in)
            for m, w in fixes:
                assert w in listed and sw.sounds_like(m, w)
                assert re.search(re.escape(m), raw, re.I) and w in seg.expected
            for span, d in decoys:
                assert d in listed and sw.sounds_like(span, d) and span in seg.expected
            fixes_seen += len(fixes)
            decoys_seen += len(decoys)
    assert fixes_seen > 50 and decoys_seen > 10


def test_sounds_like() -> None:
    import special_words as sw

    assert sw.sounds_like("desk car", "Teskar")
    assert sw.sounds_like("Hollen Reach", "Hollin Reach")
    assert not sw.sounds_like("at the", "Oduya")
    assert not sw.sounds_like("Teskar", "Teskar")
    assert not sw.sounds_like("Neve", "Niamh")
