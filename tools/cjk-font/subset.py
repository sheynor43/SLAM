#!/usr/bin/env python3
"""Cuts Noto Sans SC down to the characters SLAM embeds (ADR-0315).

    python3 tools/cjk-font/subset.py NotoSansSC[wght].ttf [output]

The source is the variable font of google/fonts (ofl/notosanssc/NotoSansSC[wght].ttf).
Kept: the 6763 hanzi of GB2312 (simplified Chinese), the 6355 kanji of JIS X 0208
(Japanese song titles), kana, CJK symbols and punctuation, full-width forms and general
punctuation; about 10 400 characters. Latin, Cyrillic and digits come from Onest (the
fallback chain picks a font per grapheme), but ASCII and Latin-1 stay in: the layout keeps
a space in the run it is in, so a space between two hanzi is the CJK font's. The `wght` axis and all
layout features stay, glyph outlines are not changed.

Needs fontTools (pip install fonttools). The output is the same for the same source
and fontTools version.
"""
import pathlib, sys
from fontTools import subset
from fontTools.ttLib import TTFont

def decode(encoding, leads):
    chars = set()
    for lead in leads:
        for trail in range(0xA1, 0xFF):
            try:
                text = bytes([lead, trail]).decode(encoding)
            except UnicodeDecodeError:
                continue
            if len(text) == 1:
                chars.add(ord(text))
    return chars

HAN = range(0x4E00, 0xA000)
gb2312 = decode("gb2312", range(0xB0, 0xF8))
jis = {c for c in decode("euc_jp", range(0xB0, 0xF5)) if c in HAN}
ranges = [
    (0x0020, 0x007F),  # ASCII: spaces and punctuation inside CJK runs
    (0x00A0, 0x0100),  # Latin-1 (no-break space)
    (0x2000, 0x2070),  # general punctuation
    (0x3000, 0x3100),  # CJK symbols and punctuation, hiragana, katakana
    (0x31F0, 0x3200),  # katakana phonetic extensions
    (0xFF00, 0xFFF0),  # half-width and full-width forms
]
wanted = gb2312 | jis | {c for lo, hi in ranges for c in range(lo, hi)}

src = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else "assets/fonts/noto-sans-sc/NotoSansSC-Subset.ttf")
font = TTFont(src)
cmap = set(font.getBestCmap())
options = subset.Options()
options.layout_features = ["*"]
options.name_IDs = ["*"]
options.name_languages = ["*"]
options.notdef_outline = True
options.recalc_timestamp = False
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=wanted & cmap)
subsetter.subset(font)
font.save(out)
print(f"{out}: {len(wanted & cmap)} characters, {out.stat().st_size} bytes")
