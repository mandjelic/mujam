#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Makes the Arabic font of the window, Mujam Naskh, from Scheherazade New.

WebKitGTK ignores how high the font places a vowel mark (https://bugs.webkit.org/show_bug.cgi?id=255972). It even
moves a whole word by the height of its last mark, so the words of a sentence do not stand on one line. Here every
mark gets one fixed height instead: that of its own drawing. Kasra is drawn a little higher, closer to its letter.

The licence of Scheherazade New reserves its name, so the changed font has another one.

Usage: level-marks.py scheherazade-new-arabic-400-normal.woff2 mujam-naskh-400.woff2
The sources are in the npm package @fontsource/scheherazade-new. Needs fonttools and brotli.
"""
import sys

from fontTools.ttLib import TTFont

KASRA_UP = 150  # of 2048 units
NAME = "Mujam Naskh"


def anchors(table):
    """All anchors of a lookup that places marks."""
    if table.LookupType == 4:
        marks, others = table.MarkArray, [r.BaseAnchor for r in table.BaseArray.BaseRecord]
    elif table.LookupType == 5:
        marks = table.MarkArray
        others = [c.LigatureAnchor for a in table.LigatureArray.LigatureAttach for c in a.ComponentRecord]
    elif table.LookupType == 6:
        marks, others = table.Mark1Array, [r.Mark2Anchor for r in table.Mark2Array.Mark2Record]
    else:
        return
    yield from (record.MarkAnchor for record in marks.MarkRecord)
    yield from (anchor for row in others for anchor in row if anchor)


def main(source, target):
    font = TTFont(source)
    for lookup in font["GPOS"].table.LookupList.Lookup:
        for table in lookup.SubTable:
            for anchor in anchors(table.ExtSubTable if table.LookupType == 9 else table):
                anchor.YCoordinate = 0

    glyphs, names = font["glyf"], font.getBestCmap()
    for character in "\N{ARABIC KASRA}\N{ARABIC KASRATAN}":
        glyph = glyphs[names[ord(character)]]
        if glyph.isComposite():
            for part in glyph.components:
                part.y += KASRA_UP
        else:
            glyph.coordinates.translate((0, KASRA_UP))
        glyph.recalcBounds(glyphs)

    table = font["name"]
    for record in list(table.names):
        text = record.toUnicode()
        if record.nameID == 7:  # the trademark
            table.names.remove(record)
        elif record.nameID not in (0, 13, 14) and "Scheherazade" in text:
            text = text.replace("Scheherazade New", NAME).replace("ScheherazadeNew", NAME.replace(" ", ""))
            record.string = text
    font.save(target)


if __name__ == "__main__":
    main(*sys.argv[1:])
