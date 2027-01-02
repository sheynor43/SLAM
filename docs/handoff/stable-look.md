# Handoff: stable look (#470, milestone «Stable look»)

Working notes for the stable UI style, kept up to date on the branch so the work can be continued
from any machine.

## Branches

- `stable-look/base`: working branch, PR to `main`.
- `stable-look/base-cc`: the same commits, a second branch to continue from.

Both are kept at the same commit. To continue:

```sh
git fetch origin
git checkout stable-look/base-cc      # or stable-look/base
git pull
just run
```

## Keeping up with main

`main` is merged into the branch regularly (merge, no rebase, no force push), then the `-cc` branch
is moved to the same commit:

```sh
git checkout stable-look/base
git fetch origin
git merge origin/main                 # resolve conflicts if any, then: git commit
just check
git push origin stable-look/base
git push origin stable-look/base:stable-look/base-cc
```

If you work on `stable-look/base-cc` instead, swap the names in the last two lines.

## Goal

Interface style laid out and behaving like osu!stable, drawn with SLAM's own rendering, tokens and
graphics (ADR-0210). No ppy assets (osu-resources is CC-BY-NC), no Torus, no osu! logo.

## Base

g0v0 (`v2`, pinned `12930cb1abda59c82b8b72e27b5765e80cab0c5a`), see ADR-0250 and
`docs/LAZER_REFERENCE.md` («g0v0: интерфейсы stable»). Code is MIT; its resources (from
osu-resources) are CC-BY-NC and are not copied. Fragments whose origin is stable's own closed or
extracted code are not ported. Ported code carries `// Ported from g0v0 12930cb: <path>` and keeps
the original copyright and Torii attribution.

Restore the reference:

```sh
git clone --no-checkout --single-branch --branch v2 https://github.com/g0v0-team/g0v0 ../slam-refs/g0v0
git -C ../slam-refs/g0v0 checkout --detach 12930cb1abda59c82b8b72e27b5765e80cab0c5a
```

## Decisions

ADR-0320 (`docs/adr/0320-stable-ui-style-from-g0v0.md`): what is taken from g0v0 and how, the
`general.ui_style = stable` setting and the stable screen before play. g0v0 files fall into three
groups: without references to stable's code (behaviour may be ported), with references to
`osu-stable-reference` or stable's class names (settings, song select, results: read only, check
against stable itself), resources (never).

## Done

- Branches created.
- `general.ui_style` has `stable`; choosing it (settings or the welcome's first step) also sets the
  main menu, pause/fail menu, skip button and results to their stable look
  (`UiStyle::apply_to`, `crates/slam-app/src/settings/model.rs`).
- Stable screen before play (`PlayerLoader::stable`, `crates/slam-ui/src/player_loader.rs`):
  settings bar along the bottom (dim slider left; beatmap skin, colours, hitsounds right), rises
  open, holds, then shows its top until the pointer goes down to it; loading ring in the middle
  when the play takes long; no card, no logo. Tokens `loader_stable_*` in `theme.rs`. Tests in
  `crates/slam-ui/src/player_loader/tests.rs` (`stables_*`). The background stays sharp under it
  (`crates/slam-app/src/shell/view.rs`, `frame.stable`).
- g0v0's MIT licence in `THIRD_PARTY_NOTICES`.
- The stable bar matched to the user's recording of stable at 1920x1080: blue line, «Visual» /
  «Settings» heading, captions, thin pink slider with a ring, pink dots for toggles (a press
  anywhere on the row turns it). Measurements in `StableLoader::MEASURED` (`theme.rs`), pixels at
  1080 lines. Reference frame and the side-by-side comparison are in the project files
  (`slam-mockups/stable-look/`), not in the repository.
- Stable settings panel (`crates/slam-ui/src/settings_screen/view/stable.rs`, layout in
  `SettingsLayout::stable`, tokens `StableSettings` in `theme.rs`, spec in
  `docs/handoff/stable-settings.md`): icon strip with the pink bar, veil, heading and search,
  cyan section titles, group headers with their line, the changed-row bar, ring checkboxes,
  inline sliders, dropdown strips, buttons and the back button. Screenshot variants `stable-ru`,
  `stable-en`, `stable-ru-audio` in `crates/slam-app/src/screenshot/settings.rs`. Still SLAM's:
  the open dropdown list, tooltips, help marks, hover animations, the other row kinds.
- The stable panel's sections, groups and icons as stable's, SLAM's rows mapped into them in one
  place (`crates/slam-app/src/shell/rows/stable.rs`); its colours from the scheme's palette.

## Next

- Build the game and take screenshots of the stable screen before play (`just run`, or the
  screenshot tool in `crates/slam-app/src/screenshot/loader.rs`: add a stable variant there).
- Recordings received (2027-01-02): startup and intro, main menu, the options panel scrolled
  through, song select (leaderboard, carousel, group/sort lists, beatmap options, collections),
  mods window, the screen before play, gameplay HUD and the pause menu. Still missing: results,
  fail menu, break, skip button. Extract frames
  (`ffmpeg -i rec.mp4 -vf fps=10 frames/%05d.png`) and match each stable screen to them, writing
  new elements and taking sizes, fonts and spacing from the frames (measurements of stable
  itself, allowed by ADR-0250).
- Next screens, all in this branch and PR #585 (merged only once the whole stable look is done):
  main menu (check against g0v0's `LegacyButtonSystem`), song select, mod select, pause menu and
  break, gameplay HUD.
