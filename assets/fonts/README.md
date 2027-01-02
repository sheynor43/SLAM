# Built-in fonts

SLAM embeds variable TrueType fonts from [google/fonts](https://github.com/google/fonts).

| Directory | Font | Source | Upstream commit |
|---|---|---|---|
| `onest/` | Onest (UI text) | `ofl/onest/Onest[wght].ttf` | `4c1db3aec83c67dd223dd82a68c039cab30917a9` |
| `nunito-sans/` | Nunito Sans (fallback after Onest) | `ofl/nunitosans/NunitoSans[YTLC,opsz,wdth,wght].ttf` | `8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5` |
| `noto-sans-sc/` | Noto Sans SC (CJK and symbols) | `ofl/notosanssc/NotoSansSC[wght].ttf` | `2894aab31764f10f29c421bdfd2340d3b382d384` |
| `exo2/` | Exo 2 (headings) | `ofl/exo2/Exo2[wght].ttf` | `1796e34455b893092713d206e7f23e3e07699f00` |
| `comfortaa/` | Comfortaa (HUD layouts, for lazer's Torus) | `ofl/comfortaa/Comfortaa[wght].ttf` | `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9` |
| `nunito/` | Nunito (HUD layouts, for lazer's bold Torus) | `ofl/nunito/Nunito[wght].ttf` | `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9` |
| `inter/` | Inter (HUD layouts and final fallback) | `ofl/inter/Inter[opsz,wght].ttf` | `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9` |
| `michroma/` | Michroma (HUD layouts, for lazer's Venera) | `ofl/michroma/Michroma-Regular.ttf` | `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9` |

- All fonts are licensed under the SIL Open Font License, Version 1.1; the full
  licence text with the copyright notice is in `OFL.txt` next to each font.
- **These fonts are not covered by the GPL-3.0-or-later licence of the SLAM
  source code.**
- The Noto Sans SC subset was generated from the revision above with
  [subset.py](../../tools/cjk-font/subset.py) and fontTools 4.66.1.
  It retains the weight axis and the original glyph outlines.
- The other fonts are unmodified. Their axis lists were replaced with
  `-VariableFont` in file names. `Michroma-Regular` keeps its name.
  Comfortaa retains its reserved font name.
