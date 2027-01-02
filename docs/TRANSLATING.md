# Translating SLAM

Thank you for helping translate SLAM. This page explains where the texts live, how to add a language, and how to check your work.

## How translations work

- Every text of the interface is a message in a [Fluent](https://projectfluent.org/) file (`.ftl`).
- Each language has its own folder: `locales/<language tag>/common.ftl`. English (`locales/en`) is the source; Russian (`locales/ru`) is a complete translation you can use as an example.
- The files are built into the game, so a new language needs a small change in the code (one entry, shown below).
- A message that a language does not have is shown in English. The game never shows an empty string for a missing translation.
- The English file has about 2,300 messages. You do not have to translate them in one go (see [Sending your work](#sending-your-work)).

## Adding a new language

The steps use Simplified Chinese (`zh-CN`) as the example. For another language, use its [BCP 47 tag](https://www.w3.org/International/articles/language-tags/) instead.

1. **Fork and branch.** Fork [sheynor43/SLAM](https://github.com/sheynor43/SLAM) and create a branch from the latest `main`.
2. **Copy the English file.**
   ```sh
   mkdir locales/zh-CN
   cp locales/en/common.ftl locales/zh-CN/common.ftl
   ```
3. **Register the language** in `crates/slam-ui/src/i18n/mod.rs`, at the end of `BUILTIN_LANGUAGES`:
   ```rust
   LanguageSource {
       langid: "zh-CN",
       files: builtin_files!("zh-CN": "common.ftl"),
   },
   ```
   This is the only code change. The language then appears in the settings, the welcome window and the installer.
4. **Name the language** in its own words, near the top of your file:
   ```ftl
   settings-language-name = 简体中文
   ```
   All three language pickers read this name directly from your file. The welcome window and installer use a globe for languages without a flag in `crates/slam-app/src/i18n.rs`.

5. **Translate** the rest of `locales/zh-CN/common.ftl`.

## Fluent in five rules

A message looks like this:

```ftl
play-menu-retry = Retry
```

1. **Translate only the text after `=`.** Never change the message id on the left; the game looks messages up by it.
2. **Keep every placeable exactly as it is.** `{ $offset }`, `{ $count }`, `{ $name }` and the like are filled in by the game. You can move them inside the sentence, but do not translate or remove them.
   ```ftl
   play-offset-earlier = { $offset } ms (hit objects appear earlier)
   ```
3. **Keep attributes.** An indented line starting with a dot (`.tip = ...`) belongs to the message above it. Translate its text and keep its name.
4. **Plurals.** English and Russian choose a form by number:
   ```ftl
   song-select-beatmap-count =
       { $count ->
           [one] { $count } beatmap
          *[other] { $count } beatmaps
       }
   ```
   Chinese has no plural forms, so the whole selector can be one line:
   ```ftl
   song-select-beatmap-count = { $count } 个谱面
   ```
   For a language with plurals, use the categories of that language (see the Russian file for `one`, `few` and `many`). The variant marked with `*` is the default and must stay.
5. **Keep special spacing.** `{ " " }` at the start of a text is a space that must not be trimmed, for example before units:
   ```ftl
   settings-unit-ms = { " " }ms
   ```
   A text that continues on indented lines is one message; keep the indentation.

Lines starting with `#` are comments for translators and developers; you do not need to translate them.

**Names.** Keep `SLAM`, `osu!`, `lazer` and `stable` as they are; they are names of games and versions. Where osu!lazer already has a word for a game term in your language (for example for mods, accuracy or hit windows), prefer it, so players see the words they know.

## Checking your work

### The localization check

From the repository root:

```sh
cargo run -p slam-app -- i18n check
```

It compares every language with English and prints, for each one, `ok` or a list of:

- `parse error`: a line that is not valid Fluent (usually a broken `{ ... }`);
- `missing key`: a message English has and your file does not yet;
- `extra key`: a message your file has and English no longer has (it was renamed or removed; delete it from your file);
- `missing attribute` / `extra attribute`: the same for `.attribute` lines.

Your language is finished when the check prints `zh-CN: ok`.

Building needs the Rust toolchain pinned in `rust-toolchain.toml` (`rustup` installs it on the first build). If you cannot build SLAM, open your pull request anyway: CI runs the same check, and the **Localization check** step of the **fmt, clippy, test** job shows the report.

### In the game

Run SLAM from your branch:

```sh
cargo run -p slam-app --release
```

Then choose your language in **Settings → Layout → Language**. The switch applies at once, so you can go through the screens and look for text that is cut off or does not fit. The welcome window at the first start also lets you choose the language. The choice is saved as `language = "zh-CN"` in the `[general]` section of `slam.toml` (Windows: `%APPDATA%\SLAM`, Linux: `~/.config/slam`).

## Chinese and Japanese characters

SLAM draws Chinese and Japanese text with a built-in font, Noto Sans SC ([ADR-0315](adr/0315-cjk-font-original-metadata-ime.md)). Latin, Cyrillic and digits stay in SLAM's own font, and each character takes the font that has it, so mixed text works.

- **What is in the font:** the 6,763 simplified hanzi of GB2312, the kanji of JIS X 0208, kana, CJK punctuation and full-width forms. It also includes Greek letters and symbols used in song titles, such as ☆, ★, ♪ and ♭. Inter covers symbols such as ❤. Two small Noto Sans Symbols subsets follow Inter for corners (⌜⌝⌞⌟) and ornamental brackets (❮❯).
- **What is not:** a rare character outside that set shows as an empty box, and Korean (Hangul) is not included yet. SLAM does not use the system's fonts.
- **Typing:** input methods such as Pinyin can be used in SLAM's text fields.

To check a UTF-8 file against all six fonts in the UI fallback chain, run this from the repository root with [fontTools](https://pypi.org/project/fonttools/) installed (`pip install fonttools`):

```sh
python3 -c '
import sys
from pathlib import Path
from fontTools.ttLib import TTFont
families = ["onest", "nunito-sans", "noto-sans-sc", "inter", "noto-sans-symbols", "noto-sans-symbols-2"]
cmap = set()
for family in families:
    path = next((Path("assets/fonts") / family).glob("*.ttf"))
    with TTFont(path) as font:
        cmap.update(font.getBestCmap())
text = Path(sys.argv[1]).read_text(encoding="utf-8-sig")
missing = sorted({c for c in text if not c.isspace() and ord(c) not in cmap})
print("".join(missing) or "all characters are covered")
' locales/zh-CN/common.ftl
```

If it prints characters, choose another word where that is natural, or name the characters in your pull request and they will be added. To extend Noto Sans SC, update the character set in `tools/cjk-font/subset.py` and run the script as its header describes. The [built-in font list](../assets/fonts/README.md) gives the source revisions and commands for rebuilding the two symbol subsets. Include any updated font files in your pull request.

## Known limits

- **Guide pictures** are embedded for English, Russian and Simplified Chinese. Other languages see the English versions. After building the release binary, run `python scripts/guide-pictures.py --language zh-CN` to refresh just the Chinese set. This uses a temporary profile with sample beatmaps. It needs FFmpeg and ImageMagick, plus a 1920×1080 display and Mesa EGL on Linux or desktop OpenGL on Windows. Check the ten scenes and five close-ups in `assets/guide/zh-CN/`, then rebuild to embed them. For a new language, add its tag to the script and register the pictures in `crates/slam-app/src/guide_pictures.rs`.
- **Privacy policy and user agreement** are separate Markdown files in `docs/legal/<tag>/`. The game and installer include English, Russian and Simplified Chinese offline. Other languages fall back to English. For a new translation, keep the source version and date, section order, paragraph breaks and list items. Register both files in `crates/slam-app/src/legal.rs`. Check that every section fits in both windows and that the GitHub button leads to a published copy.

## Sending your work

- **One pull request per language.** It contains `locales/<tag>/common.ftl` and the entry in `crates/slam-ui/src/i18n/mod.rs`.
- **Partial translations.** While messages are missing, the localization check in CI fails. Open the pull request as a **draft** and mark it ready once the check is clean, or ask in the pull request if you would like a partial translation merged earlier.
- **Keeping up.** SLAM is in active development and new texts are added in English. After your language is merged, start each update from the latest `main`; the localization check lists the new messages as `missing key`. One pull request per update is fine.
- **Questions.** Ask in your pull request or in an [issue](https://github.com/sheynor43/SLAM/issues). English is fine.
