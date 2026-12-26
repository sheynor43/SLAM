# Эталонная версия osu!lazer

SLAM сверяет правила геймплея, формулы и обработку форматов с конкретной версией osu!lazer. 

| Репозиторий | Тег | Коммит | Путь |
|---|---|---|---|
| [ppy/osu](https://github.com/ppy/osu) | `2026.1223.1-lazer` | `fbbb469a0f91864804a1bd2b1f39a03b020a8add` | `../slam-refs/osu` |
| [ppy/osu-framework](https://github.com/ppy/osu-framework) | `2026.1222.0` | `5b63f685ccf45aaecb2bbd89d49f702ac2ffe022` | `../slam-refs/osu-framework` |
| [ppy/osu-resources](https://github.com/ppy/osu-resources) | `2026.1222.0` | `1559a7073c54fefd127cd12a730562ac0ad851f0` | `../slam-refs/osu-resources` |

- Дата фиксации эталона: 2026-12-26 (прежние эталоны — `2026.1215.0-lazer`, `670af667`, с framework `2026.1117.0` и resources `2026.1112.1`; до него `2026.1005.0-lazer`, `9a10d935`, с framework `2026.921.1` и resources `2026.918.0`).
- Версия `osu-framework` взята из `osu.Game/osu.Game.csproj` (`ppy.osu.Framework` `2026.1222.0`), тег совпадает точно.
- Версия `osu-resources` взята оттуда же (`ppy.osu.Game.Resources` `2026.1222.0`). Это источник дефолтного скина (`osu.Game.Resources/Skins/Legacy`), лицензия CC-BY-NC 4.0 (`LICENCE.md`).
- Метка в портированном коде: `// Ported from osu!lazer 2026.1223.1-lazer: <path>`. Код, сверенный с прежними эталонами, сохраняет их метки (`2026.1005.0-lazer`, `osu-framework 2026.921.1` и т. п.): метку меняют, только сверив код с новой версией (#494). Метки `2026.1215.0-lazer` переведены на `2026.1223.1-lazer` там, где файл лазера между ними не менялся; единственное отличие в перенесённом коде — номер узла слайдера у Target Practice теперь ограничен последним узлом.
- Что изменилось в osu!standard между `2026.1005.0` и `2026.1215.0` и перенесено: координаты объектов ограничены 0–512 до усечения, точки слайдера нет (#495; фикстуры стэкинга и модов карты пересчитаны `tools/lazer-refgen`), размер курсора по размеру круга (#496), график здоровья в `.osr` (#497), мелочи интерфейса stable-скина (#494: нажатие `LegacyKeyCounter`, фон и клавиши `LegacyKeyCounterDisplay`, ширина отметки `LegacyBarHitErrorMeter`). Цвета комбо по умолчанию и их порядок сверены: совпадают, свои цвета скина по-прежнему заменяют их целиком. Формула pp и сложности не изменилась (добавлен только необязательный `FlashlightDifficulty`). Онлайн-офсет (#498) и раскладка экрана результатов (#499) — отдельно.
- Что изменилось между `2026.1215.0` и `2026.1223.1` и ещё не перенесено: настройка Relax «Perfect timing», перемотка реплея по кругу прогресса stable-скина (`LegacySongProgress`), новая раскладка stable-экрана результатов (#499), расчёт legacy-звёзд в `LegacyRulesetExtensions` (float и double вместо decimal; в SLAM — `score_v1.rs`). Формула pp не изменилась: калькулятор только принимает `IScoreInfo`.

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
