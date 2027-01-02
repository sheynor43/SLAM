<p align="center">
  <img src="docs/images/logo.png" width="160" alt="SLAM logo">
</p>

<h1 align="center">SLAM</h1>

<p align="center"><b>Stable Lazer Always Mythical</b></p>

<p align="center">A standalone open-source osu!standard client — low latency, stable and lazer beatmaps, skins and replays, Luau plugins.</p>

<p align="center">
  <a href="https://github.com/sheynor43/SLAM/releases"><img src="https://img.shields.io/github/v/release/sheynor43/SLAM?include_prereleases&label=release&color=b65ae6" alt="release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-7034c8" alt="license"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-e070e4" alt="platforms">
</p>

<p align="center"><b>English</b> · <a href="README.ru.md">Русский</a> · <a href="https://github.com/sheynor43/SLAM/releases">Download</a> · <a href="docs/legal/en/privacy.md">Privacy policy</a> · <a href="docs/legal/en/agreement.md">User agreement</a></p>

## Screenshots

<table>
<tr>
<td><img src="docs/images/en/menu.jpg" alt="Main menu: the logo beats to the music"><br><sub>Main menu: the logo beats to the music</sub></td>
<td><img src="docs/images/en/menu-open.jpg" alt="The menu open, with the music player on top"><br><sub>The menu open, with the music player on top</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/song-select.jpg" alt="Song select: details, scores, search and filters"><br><sub>Song select: details, scores, search and filters</sub></td>
<td><img src="docs/images/en/mods.jpg" alt="Mod select with your own presets"><br><sub>Mod select with your own presets</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/gameplay.jpg" alt="Gameplay with SLAM's own default skin"><br><sub>Gameplay with SLAM's own default skin</sub></td>
<td><img src="docs/images/en/break.jpg" alt="A break: a thin line shows how long is left"><br><sub>A break: a thin line shows how long is left</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/practice.jpg" alt="Practice: loops, speed, metronome and beat ticks"><br><sub>Practice: loops, speed, metronome and beat ticks</sub></td>
<td><img src="docs/images/en/results.jpg" alt="Results: judgements, timing, health and performance"><br><sub>Results: judgements, timing, health and performance</sub></td>
</tr>
</table>

**Settings, skins and first start**

<table>
<tr>
<td><img src="docs/images/en/settings.jpg" alt="Settings slide out over any screen"><br><sub>Settings slide out over any screen</sub></td>
<td><img src="docs/images/en/skins.jpg" alt="Skin settings with a live preview"><br><sub>Skin settings with a live preview</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/skin-builder.jpg" alt="Skin builder: a skin out of the parts of others"><br><sub>Skin builder: a skin out of the parts of others</sub></td>
<td><img src="docs/images/en/hud.jpg" alt="HUD layouts, with an editor in the game"><br><sub>HUD layouts, with an editor in the game</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/welcome.jpg" alt="First start: language and size of the interface"><br><sub>First start: language and size of the interface</sub></td>
<td><img src="docs/images/en/documents.jpg" alt="The privacy policy and the agreement, in the game"><br><sub>The privacy policy and the agreement, in the game</sub></td>
</tr>
<tr>
<td><img src="docs/images/en/look.jpg" alt="Interface style and colour schemes"><br><sub>Interface style and colour schemes</sub></td>
<td><img src="docs/images/en/guide.jpg" alt="A guide that shows where things are, step by step"><br><sub>A guide that shows where things are, step by step</sub></td>
</tr>
</table>

## Features

- **Low latency**: separate input, update, draw and audio threads; frame limiter and 1000 Hz+ updates.
- **Two rule profiles**: lazer's by default, stable's as an experiment.
- **Your stuff as is**: stable `Songs`, `.osz`/`.olz`, stable and lazer skins; plays are saved as `.osr` replays.
- **All of lazer's osu!standard mods**, with their settings and your own presets.
- **SLAM's own interface**: screens that flow into each other, 13 colour schemes, a player with playlists, sounds you can change.
- **Your own look**: skin builder, HUD layouts with an editor, a default skin of SLAM's own.
- **Practice**: loops, speed, metronome.
- **Detailed results**: timing, health, performance and every miss with a preview; the screen can be rearranged in an editor.
- **Three languages**: English, Russian and Simplified Chinese.
- **OpenTabletDriver settings** right in the game; Linux and Windows.

> SLAM is an independent project and is not affiliated with ppy Pty Ltd. "osu!" is a trademark of ppy.

## Alpha for testers

Builds are published under [Releases](https://github.com/sheynor43/SLAM/releases) as pre-releases. This is an early alpha: a lot is missing and crashes are possible. Fixes for common problems are in the release notes.

**System requirements**
- Windows 10+ x64 or Linux x64 (X11 or Wayland, glibc 2.35 or newer, as in Ubuntu 22.04).
- A graphics card with Direct3D 11 on Windows, with OpenGL 3.3 on Linux. On Windows, OpenGL can be chosen in the settings instead; SLAM also switches to it when Direct3D 11 fails to start.
- Linux: PipeWire for sound (without it SLAM starts silent); xdg-desktop-portal or zenity for the folder picker.

**Installing**
- Windows: download `SLAM-Setup.exe` from [Releases](https://github.com/sheynor43/SLAM/releases) and run it. No administrator rights are needed.
- Linux: this downloads the installer and opens it:
  ```sh
  curl -fsSL https://raw.githubusercontent.com/sheynor43/SLAM/main/packaging/linux/install.sh | sh
  ```

The same installer updates, moves and removes the game. SLAM also updates itself.

**Without installing**
- Windows: extract `SLAM-windows-x64.zip` anywhere and run `slam.exe`.
- Linux: `chmod +x SLAM-x86_64.AppImage`, then run the file.

**First start**
- A welcome window helps with the language, the look, the keys and the beatmap folder.
- If your beatmap folder was not found automatically, choose it in the settings: osu!stable's `Songs` or any folder with extracted `.osz` files.

**Where the settings live**
- Windows: `%APPDATA%\SLAM`; Linux: `~/.config/slam` (settings) and `~/.local/share/slam` (replays, cache).
- Portable mode: put an empty file named `portable` next to `slam.exe`, and settings and data are kept next to it.

**Reporting a bug**
The quickest way is Settings → Feedback → Report a bug in the game: it opens a pre-filled issue form with your version, OS and GPU.

Or open an [issue](https://github.com/sheynor43/SLAM/issues/new) with:
- the SLAM version and your OS;
- what you did, what you expected and what happened;
- the beatmap, if the bug is related to one (an osu.ppy.sh link or the file);
- the log `slam.log` (the previous runs are `slam.1.log`…`slam.4.log`) from the `logs` folder: Windows — `%APPDATA%\SLAM\logs`, Linux — `~/.local/share/slam/logs`, portable mode — `logs` next to `slam.exe`. If SLAM stops with an error, the error window shows where the log is.

Issues are welcome in English or Russian.

## Privacy and agreement
SLAM has no accounts and no telemetry. The texts are short:
- [Privacy policy](docs/legal/en/privacy.md)
- [User agreement](docs/legal/en/agreement.md)
- [Licence](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES)

The game shows the first two at the first start and keeps them in its settings.

## Documentation
The design documents are written in Russian.
- [Translating SLAM](docs/TRANSLATING.md) (in English)
- [Architecture](docs/ARCHITECTURE.md)
- [Roadmap](docs/ROADMAP.md)
- [Architecture decision records (ADR)](docs/adr/README.md)
- [Reference osu!lazer version](docs/LAZER_REFERENCE.md)
- [Current work](https://github.com/sheynor43/SLAM/milestones)

## How it is made
SLAM is developed with AI coding agents — [Claude Code](https://claude.com/claude-code) and [Codex](https://openai.com/codex) — under human direction and review. Their commits carry co-author lines.

## License
SLAM is free software, licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`), see [`LICENSE`](LICENSE). Releases up to and including `v0.1.0-alpha` were published under MIT or Apache-2.0.

The default skin in `assets/default-skin/` is SLAM's own, images and sounds, under the same licence.

Parts of the gameplay logic are ported from [osu!lazer](https://github.com/ppy/osu) (MIT), see `THIRD_PARTY_NOTICES`. Behaviour of osu!stable that lazer does not reproduce is taken from [McOsu](https://github.com/McKay42/McOsu) (GPL-3.0).
