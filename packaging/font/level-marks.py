#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Makes the Arabic font of the window, Mujam Naskh, from Noto Naskh Arabic.

WebKitGTK ignores how high a font places a mark (https://bugs.webkit.org/show_bug.cgi?id=255972), and even moves a
whole word by the height of its last mark. In Noto Naskh Arabic the dots of the letters are marks as well, so they
float away from their letters.

The changed font needs no heights. It has a copy of each mark for each height at which the mark can stand, and the
feature `mset` puts the right copy after a letter or another mark. This is done for the dots of all letters and for the
vowel marks. Other signs, such as those for reciting the Quran, get one height. `check-marks.py` compares the two fonts.

Usage: level-marks.py noto-naskh-arabic-400.woff2 mujam-naskh-400.woff2
Needs fonttools and brotli.
"""
import sys
from collections import defaultdict

from fontTools.otlLib.builder import buildCoverage, buildLookup, buildSingleSubstSubtable
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables import otTables as ot
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphComponent

NAME = "Mujam Naskh"
STEP = 20  # of 1000 units: at most a third of a pixel off in the largest text of the window
VOWELS = [*range(0x64B, 0x656), 0x670]
LETTERS = [*range(0x620, 0x64B), *range(0x66E, 0x6D4)]
SKIPPED = 2  # how many marks can stand between a mark and what it stands on
LOWEST, HIGHEST = -1100, 1100


def subtables(lookup):
    return [s.ExtSubTable if lookup.LookupType == 9 else s for s in lookup.SubTable]


def round_to_step(height):
    return round(height / STEP) * STEP


def find_marks(font):
    """The marks of ordinary texts: the vowel marks, and the dots into which the font splits the letters."""
    cmap, classes = font.getBestCmap(), font["GDEF"].table.GlyphClassDef.classDefs
    glyphs = {cmap[c] for c in VOWELS + LETTERS if c in cmap}
    while True:
        more = set(glyphs)
        for lookup in font["GSUB"].table.LookupList.Lookup:
            for s in subtables(lookup):
                if s.LookupType == 1:
                    more |= {new for old, new in s.mapping.items() if old in glyphs}
                elif s.LookupType == 2:
                    more |= {g for old, new in s.mapping.items() if old in glyphs for g in new}
                elif s.LookupType == 4:
                    more |= {l.LigGlyph for old, ls in s.ligatures.items() if old in glyphs for l in ls
                             if glyphs.issuperset(l.Component)}
        if more == glyphs:
            break
        glyphs = more
    marks = {g for g in glyphs if classes.get(g) == 3}
    return marks


def read_anchors(font, wanted):
    """For each mark: the heights that it gets on letters, and those that it gets on other marks."""
    on_letter, on_mark = defaultdict(dict), defaultdict(dict)
    for lookup in font["GPOS"].table.LookupList.Lookup:
        for s in subtables(lookup):
            if s.LookupType == 6:
                marks, array = s.Mark1Coverage.glyphs, s.Mark1Array
                rows = zip(s.Mark2Coverage.glyphs, (r.Mark2Anchor for r in s.Mark2Array.Mark2Record))
                found = on_mark
            elif s.LookupType == 5:
                marks, array = s.MarkCoverage.glyphs, s.MarkArray
                last = (a.ComponentRecord[-1].LigatureAnchor for a in s.LigatureArray.LigatureAttach)
                rows = zip(s.LigatureCoverage.glyphs, last)
                found = on_letter
            else:
                marks, array = s.MarkCoverage.glyphs, s.MarkArray
                rows = zip(s.BaseCoverage.glyphs, (r.BaseAnchor for r in s.BaseArray.BaseRecord))
                found = on_letter
            rows = list(rows)
            for mark, record in zip(marks, array.MarkRecord):
                if mark not in wanted:
                    continue
                for other, anchors in rows:
                    if anchor := anchors[record.Class]:
                        found[mark][other] = anchor.YCoordinate - record.MarkAnchor.YCoordinate
    return on_letter, on_mark


def find_heights(on_letter, on_mark):
    """All heights of each mark, also on top of others."""
    heights = {mark: {round_to_step(h) for h in on_letter[mark].values()} for mark in {*on_letter, *on_mark}}
    for _ in range(SKIPPED):
        new = {mark: {round_to_step(below + h) for other, h in on_mark[mark].items() for below in heights.get(other, ())}
               for mark in heights}
        for mark, more in new.items():
            heights[mark] |= {h for h in more if LOWEST < h < HIGHEST}
    return heights


def add_copies(font, heights):
    """Draws the copies. Returns the glyph for each mark and height."""
    glyphs, metrics, classes = font["glyf"], font["hmtx"], font["GDEF"].table.GlyphClassDef.classDefs
    order, copies = list(font.getGlyphOrder()), {}
    for mark in [g for g in order if g in heights]:
        for height in sorted(heights[mark]):
            if height == 0:
                copies[mark, 0] = mark
                continue
            name = f"{mark}.{'m' if height < 0 else 'p'}{abs(height)}"
            part = GlyphComponent()
            part.glyphName, part.x, part.y, part.flags = mark, 0, height, 0x0204
            glyph = Glyph()
            glyph.numberOfContours, glyph.components = -1, [part]
            glyphs.glyphs[name] = glyph
            metrics[name] = metrics[mark]
            classes[name] = 3
            order.append(name)
            copies[mark, height] = name
    font.setGlyphOrder(order)
    glyphs.glyphOrder = order
    font["maxp"].numGlyphs = len(order)
    for name in copies.values():
        glyphs[name].recalcBounds(glyphs)
    return copies


def flatten_positions(font, copies):
    """Takes all heights out of GPOS and gives the copies the places of their marks."""
    of_mark = defaultdict(list)
    for (mark, _), name in copies.items():
        if name != mark:
            of_mark[mark].append(name)

    def extend(coverage, records):
        pairs = list(zip(coverage.glyphs, records))
        pairs += [(name, record) for mark, record in pairs for name in of_mark[mark]]
        pairs.sort(key=lambda pair: font.getGlyphID(pair[0]))
        coverage.glyphs, records[:] = [p[0] for p in pairs], [p[1] for p in pairs]

    for lookup in font["GPOS"].table.LookupList.Lookup:
        for s in subtables(lookup):
            if s.LookupType == 6:
                array, rows = s.Mark1Array, [r.Mark2Anchor for r in s.Mark2Array.Mark2Record]
                extend(s.Mark1Coverage, s.Mark1Array.MarkRecord)
                extend(s.Mark2Coverage, s.Mark2Array.Mark2Record)
            elif s.LookupType == 5:
                array = s.MarkArray
                rows = [c.LigatureAnchor for a in s.LigatureArray.LigatureAttach for c in a.ComponentRecord]
                extend(s.MarkCoverage, s.MarkArray.MarkRecord)
            else:
                array, rows = s.MarkArray, [r.BaseAnchor for r in s.BaseArray.BaseRecord]
                extend(s.MarkCoverage, s.MarkArray.MarkRecord)
            for anchor in [r.MarkAnchor for r in array.MarkRecord] + [a for row in rows for a in row if a]:
                anchor.YCoordinate = 0
            for count in ("MarkCount", "Mark1Count", "Mark2Count"):
                for holder in (s, array):
                    if hasattr(holder, count):
                        delattr(holder, count)
    # Some lookups look only at a set of marks.
    for coverage in font["GDEF"].table.MarkGlyphSetsDef.Coverage:
        glyphs = {*coverage.glyphs} | {name for mark in coverage.glyphs for name in of_mark[mark]}
        coverage.glyphs = sorted(glyphs, key=font.getGlyphID)


def add_feature(font, on_letter, on_mark, copies):
    """Adds `mset`, which replaces each mark with the copy for its height."""
    lookups = font["GSUB"].table.LookupList.Lookup
    ids = font.getReverseGlyphMap()
    of_height = defaultdict(dict)
    for (mark, height), name in copies.items():
        of_height[height][mark] = name
    first = len(lookups)
    height_index = {}
    for height, mapping in sorted(of_height.items()):
        height_index[height] = first + len(height_index)
        lookups.append(buildLookup([buildSingleSubstSubtable(mapping)]))

    # A rule: after these glyphs, with this many others between, the marks get this height.
    rules = defaultdict(set)
    marks = {mark for mark, _ in copies}
    for mark in marks:
        stands_on = {(name, height) for (name, height) in copies if name in on_mark[mark] and LOWEST < height + on_mark[mark][name] < HIGHEST}
        between = frozenset(name for (other, _), name in copies.items() if other not in on_mark[mark])
        before = defaultdict(set)
        for other, height in stands_on:
            before[round_to_step(height + on_mark[mark][other])].add(copies[other, height])
        for letter, height in on_letter[mark].items():
            before[round_to_step(height)].add(letter)
        for height, glyphs in before.items():
            if (mark, height) in copies and height:
                rules[height, frozenset(glyphs), between].add(mark)

    tables = []
    for count in range(SKIPPED + 1):
        for (height, glyphs, between), inputs in sorted(rules.items(), key=lambda r: (r[0][0], min(r[1]))):
            table = ot.ChainContextSubst()
            table.Format = 3
            table.BacktrackCoverage = [buildCoverage(between, ids)] * count + [buildCoverage(glyphs, ids)]
            table.InputCoverage = [buildCoverage(inputs, ids)]
            table.LookAheadCoverage = []
            record = ot.SubstLookupRecord()
            record.SequenceIndex, record.LookupListIndex = 0, height_index[height]
            table.SubstLookupRecord = [record]
            tables.append(table)
    lookups.append(buildLookup(tables))
    font["GSUB"].table.LookupList.LookupCount = len(lookups)

    features = font["GSUB"].table.FeatureList
    record = ot.FeatureRecord()
    record.FeatureTag, record.Feature = "mset", ot.Feature()
    record.Feature.FeatureParams, record.Feature.LookupListIndex = None, [len(lookups) - 1]
    # The features are in the order of their tags, and `mset` comes before `pnum`.
    place = next((i for i, r in enumerate(features.FeatureRecord) if r.FeatureTag > "mset"), len(features.FeatureRecord))
    features.FeatureRecord.insert(place, record)
    for script in font["GSUB"].table.ScriptList.ScriptRecord:
        languages = [script.Script.DefaultLangSys] + [r.LangSys for r in script.Script.LangSysRecord]
        for language in filter(None, languages):
            language.FeatureIndex = sorted([i + (i >= place) for i in language.FeatureIndex] + [place])
    return len(tables)


def rename(font):
    table = font["name"]
    for record in list(table.names):
        text = record.toUnicode()
        if record.nameID == 7:  # the trademark
            table.names.remove(record)
        elif record.nameID not in (0, 13, 14):
            record.string = text.replace("Noto Naskh Arabic", NAME).replace("NotoNaskhArabic", NAME.replace(" ", ""))


def main(source, target):
    font = TTFont(source)
    font.ensureDecompiled()
    on_letter, on_mark = read_anchors(font, find_marks(font))
    copies = add_copies(font, find_heights(on_letter, on_mark))
    flatten_positions(font, copies)
    rules = add_feature(font, on_letter, on_mark, copies)
    rename(font)
    font.save(target)
    sys.stdout.write(f"{target}: {len(copies)} marks, {rules} rules\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
