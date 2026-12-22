# Эталонная версия osu!lazer

SLAM сверяет правила геймплея, формулы и обработку форматов с конкретной версией osu!lazer. 

| Репозиторий | Тег | Коммит | Путь |
|---|---|---|---|
| [ppy/osu](https://github.com/ppy/osu) | `2026.1005.0-lazer` | `9a10d935b05a3b896f4bd811d620f2023331db93` | `../slam-refs/osu` |
| [ppy/osu-framework](https://github.com/ppy/osu-framework) | `2026.921.1` | `37c3e328c8cc7a018234ec78982ea12d3712096a` | `../slam-refs/osu-framework` |
| [ppy/osu-resources](https://github.com/ppy/osu-resources) | `2026.918.0` | `d481bc98f2603348ee81c15174cd72604286310d` | `../slam-refs/osu-resources` |

- Дата фиксации эталона: 2026-10-08.
- Версия `osu-framework` взята из `osu.Game/osu.Game.csproj` (`ppy.osu.Framework` `2026.921.1`), тег совпадает точно.
- Версия `osu-resources` взята оттуда же (`ppy.osu.Game.Resources` `2026.918.0`). Это источник дефолтного скина (`osu.Game.Resources/Skins/Legacy`), лицензия CC-BY-NC 4.0 (`LICENCE.md`).
- Метка в портированном коде: `// Ported from osu!lazer 2026.1005.0-lazer: <path>`.

## Прочие эталоны

| Репозиторий | Тег | Коммит | Путь | Для чего |
|---|---|---|---|---|
| [Chlumsky/msdfgen](https://github.com/Chlumsky/msdfgen) (MIT) | `v1.13` | `1874bcf7d9624ccc85b4bc9a85d78116f690f35b` | `../slam-refs/msdfgen` | генератор MSDF в `slam-text` ([ADR-0062](adr/0062-own-msdf-generator.md)) |
| [McKay42/McOsu](https://github.com/McKay42/McOsu) (GPL-3.0) | — (тегов нет, `master` от 2026-02-20) | `db2add20ea291f6f3b6d022fcd4eba100a5bd161` | `../slam-refs/McOsu` | поведение stable, которого нет в лазере, прежде всего скины ([ADR-0107](adr/0107-license-gpl3-and-mcosu.md)) |
| [g0v0-team/g0v0](https://github.com/g0v0-team/g0v0) (MIT, код) | `v2` от 2026-12-20 | `12930cb1abda59c82b8b72e27b5765e80cab0c5a` | `../slam-refs/g0v0` | дополнительный справочник по stable, особенно по интерфейсу и скинам ([ADR-0250](adr/0250-g0v0-stable-reference.md)) |

- msdfgen: метка в портированном коде `// Ported from msdfgen v1.13: <path>`.
- Восстановление: `git clone --depth 1 --branch v1.13 https://github.com/Chlumsky/msdfgen ../slam-refs/msdfgen`.
- McOsu: метка `// Ported from McOsu db2add2: <path>`, строку `Copyright (c) <год>, PG` из заголовка исходного файла сохраняем. При расхождении с лазером в правилах геймплея прав лазер.
- Восстановление McOsu: `git clone https://github.com/McKay42/McOsu ../slam-refs/McOsu && git -C ../slam-refs/McOsu checkout db2add20ea291f6f3b6d022fcd4eba100a5bd161`.
- g0v0: метка `// Ported from g0v0 12930cb: <path>`. Сохраняем исходные уведомления об авторских правах и атрибуцию портов Torii. Проверяем происхождение фрагмента согласно ADR-0250.
- Восстановление g0v0: `git clone --no-checkout --single-branch --branch v2 https://github.com/g0v0-team/g0v0 ../slam-refs/g0v0 && git -C ../slam-refs/g0v0 checkout --detach 12930cb1abda59c82b8b72e27b5765e80cab0c5a`.

### g0v0: интерфейсы stable

Пути относительно зафиксированной версии g0v0:

| Область | Исходники |
|---|---|
| Главное меню | `osu.Game/Screens/Menu/LegacyButtonSystem.cs`, `LegacyMenuButton.cs`, `LegacyMusicControl.cs` |
| Настройки | `osu.Game/Overlays/Settings/Templates/StableSettingsTemplate.cs`, каталог `Stable/` рядом |
| Выбор карт и модов | `osu.Game/Screens/Select/LegacySongSelectTop.cs`, `LegacyBeatmapPanelContent.cs`, `LegacyModSelectOverlay.cs`, `LegacyLeaderboard.cs` |
| Перед игрой, пауза, перерыв, Skip | `osu.Game/Screens/Play/LegacyPlayerLoaderOverlay.cs`, `LegacyGameplayMenu.cs`, `LegacyBreakOverlay.cs`, `LegacySkipOverlay.cs` |
| Результаты | `osu.Game/Screens/RankingV2/Legacy/`, `osu.Game/Screens/Ranking/LegacyRankingLayout.cs` |
| Нижняя панель | `osu.Game/Screens/Footer/ScreenStackFooter.cs` |
