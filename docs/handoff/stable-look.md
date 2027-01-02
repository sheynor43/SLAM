# Handoff: stable look (#470, milestone «Stable look»)

Working notes for the stable UI style, kept up to date on the branch so the work can be continued
from any machine or tool (for example Claude Code).

## Branches

- `stable-look/base`: working branch, PR to `main`.
- `stable-look/base-cc`: the same commits, reserved for continuing in Claude Code.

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

## Done

- Branches created.

## Next

- See the PR description and the list below as it grows.
