#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Compares a font of `level-marks.py` with its source: every mark must stand where it stood, without a height in GPOS.

Usage: check-marks.py noto-naskh-arabic-400.woff2 mujam-naskh-400.woff2 WORDS
WORDS is a text file. The letters are also tried in all their forms, with every vowel mark. Needs uharfbuzz.
"""
import io
import sys

import uharfbuzz as hb
from fontTools.ttLib import TTFont

ALLOWED = 30  # of 1000 units: each of two marks is rounded to a step


def load(path):
    font = TTFont(path)
    font.flavor = None
    data = io.BytesIO()
    font.save(data)
    return hb.Font(hb.Face(data.getvalue())), [font["glyf"][name] for name in font.getGlyphOrder()]


def shape(font, glyphs, text):
    """The place of each glyph, the height of its lowest point, and the height that GPOS gave it."""
    buffer = hb.Buffer()
    buffer.add_str(text)
    buffer.direction, buffer.script = "rtl", "Arab"
    hb.shape(font, buffer)
    for info, position in zip(buffer.glyph_infos, buffer.glyph_positions):
        lowest = getattr(glyphs[info.codepoint], "yMin", 0)
        yield (position.x_offset, position.x_advance), lowest + position.y_offset, position.y_offset


def samples():
    joiner = "\u200d"
    vowels = [chr(c) for c in range(0x64B, 0x653)] + ["\u0670"]
    vowels += ["\u0651" + v for v in vowels if v not in "\u0651\u0652"]
    for letter in map(chr, [*range(0x621, 0x63B), *range(0x641, 0x64B), *map(ord, "پچژگڤکیٱ")]):
        for before in ("", joiner, "ل", "ب"):
            for after in ("", joiner, "ا", "م"):
                for vowel in ["", *vowels]:
                    yield before + letter + vowel + after


def main(source, target, words):
    old, new = load(source), load(target)
    with open(words, encoding="utf-8") as file:
        texts = dict.fromkeys([*samples(), *file.read().split()])
    bad = 0
    for text in texts:
        for (place, height, _), (other, now, placed) in zip(shape(*old, text), shape(*new, text), strict=True):
            if place != other or abs(height - now) > ALLOWED or placed:
                bad += 1
                if bad <= 20:
                    sys.stdout.write(f"{text}: {place} at {height}, now {other} at {now}, of which {placed} by GPOS\n")
    sys.stdout.write(f"{len(texts)} texts, {bad} marks out of place\n")
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
