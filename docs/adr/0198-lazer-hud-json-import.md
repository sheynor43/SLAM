# ADR-0198: Импорт HUD JSON лазерного скина — разбор, таблица компонентов, предложение при выборе скина

- Статус: Принято
- Дата: 2026-12-03
- Уточняет [ADR-0109](0109-hud-layout-scope-and-format.md), [ADR-0061](0061-hud-layout-presets.md)

## Контекст
ADR-0109 решил: смена скина раскладку не меняет, а при выборе скина с JSON-раскладкой лазера игроку предлагается импортировать её в свою раскладку; разбор JSON — в `slam-formats`. Не решено: какие файлы и разделы читаются, как компоненты лазера переводятся в виды SLAM, как пересчитываются позиция и масштаб, как выглядит предложение и что происходит после импорта.

Формат лазера (эталон `2026.1005.0-lazer`, `osu.Game/Skinning/Skin.cs`, `SkinLayoutInfo.cs`, `SerialisedDrawableInfo.cs`): файл `MainHUDComponents.json` в корне скина. Версия 0 — голый массив элементов; версия 1 — объект `{"Version": 1, "DrawableInfo": {"global": [...], "osu": [...]}}` с разделами по короткому имени рулсета. Элемент: `Type` (имя типа .NET со сборкой), `Position`, `Rotation` (градусы), `Scale`, `Width`/`Height`, `Anchor`/`Origin` (флаги osu-framework числом: `TopLeft = 9` … `BottomRight = 36`), `UsesFixedAnchor`, `Settings` (ключи snake_case), `Children`.

## Решение
- **Разбор** (`slam_formats::lazer_hud`): `MainHUDComponents.json`, версии 0 и 1 (новее — читается как 1 с предупреждением). Перед разбором имена типов проходят те же замены старых пространств имён, что в `Skin.parseLayoutInfo` лазера. Берутся разделы `global` и `osu` (в этом порядке); остальные рулсеты пропускаются. Миграция лазера v1 (перенос комбо из `global` в разделы рулсетов) при таком объединении ничего не меняет. `SongSelect.json` и `Playfield.json` не читаются. Вложенные элементы (`Children`) пропускаются с предупреждением. Битый JSON — ошибка; битый элемент — пропуск с предупреждением.
- **Перевод** (`slam-app`, т. к. `slam-ui` не зависит от `slam-formats`): позиция — пиксели лазера 1024×768 × 0,625 в единицы 640×480 (как пресет lazer); `Width`/`Height` — в свойства `lazer_width`/`lazer_height` как есть (у компонентов с относительным размером, например `ArgonSongProgress`, это доля родителя, а не пиксели — решит компонент, когда научится их читать); числа вне диапазона `f32` считаются отсутствующими; поворот — как есть; anchor и origin — по таблице флагов (неизвестное значение — `top_left` с предупреждением); видимость и непрозрачность в лазере не хранятся — `visible: true`, `alpha: 1`. `UsesFixedAnchor: false` не пересчитывается: лазер пересчитывает ближайшую привязку только в редакторе, при игре берёт записанную.
- **Масштаб.** Масштаб 1 в SLAM — родной размер элемента скина. Компоненты `LegacySkin` лазера задают свой масштаб по умолчанию: `LegacyScoreCounter` 0,96, `LegacyAccuracyCounter` 0,576, `LegacyDefaultComboCounter` 1,28 — масштаб этих типов делится на него. Остальные типы переносятся как есть (так собран пресет lazer из `ArgonSkin`).
- **Таблица компонентов** (по имени класса без пространства имён):
  - счёт — `LegacyScoreCounter`, `DefaultScoreCounter`, `ArgonScoreCounter`;
  - точность — `LegacyAccuracyCounter`, `DefaultAccuracyCounter`, `ArgonAccuracyCounter`;
  - комбо — `LegacyDefaultComboCounter`, `DefaultComboCounter`, `ArgonComboCounter`;
  - здоровье — `LegacyHealthDisplay`, `DefaultHealthDisplay`, `ArgonHealthDisplay`;
  - прогресс песни — `LegacySongProgress`, `DefaultSongProgress`, `ArgonSongProgress`;
  - шкала ошибок — `LegacyBarHitErrorMeter` (`style: legacy`), `BarHitErrorMeter` (`bar`), `ColourHitErrorMeter` (`colour`; пока рисуется как `legacy`);
  - unstable rate — `UnstableRateCounter`, `TrianglesUnstableRateCounter`, `ArgonUnstableRateCounter`;
  - счётчик клавиш — `LegacyKeyCounterDisplay`, `DefaultKeyCounterDisplay`, `ArgonKeyCounterDisplay`;
  - pp — `TrianglesPerformancePointsCounter`, `ArgonPerformancePointsCounter`, `LegacyPerformancePointsCounter`;
  - моды — `SkinnableModDisplay`.

  Прочие типы (`BoxElement`, `ArgonWedgePiece`, `PlayerName`, `SkinnableSprite`, лидерборд и т. п.) сохраняются видом `Unknown` с полным именем типа без сборки (например `osu.Game.Skinning.Components.BoxElement`) и предупреждением в лог: HUD их не рисует, но раскладка их не теряет. `Settings` лазера переносятся в `properties` элемента (ключ `style` шкалы ошибок задаёт таблица). Порядок элементов — как в файле: лазер при миграции версии 0 переносит комбо в конец раздела рулсета, SLAM — нет; разница только в порядке отрисовки.
- **Кнопка пропуска** в JSON лазера не входит (это `SkipOverlay` игрока). Если после перевода её нет, добавляется элемент `skip_button` пресета lazer.
- **Предложение.** При смене скина в настройках поток `slam-hud-layouts` проверяет, есть ли в папке скина `MainHUDComponents.json` (без учёта регистра имени). Если есть — уведомление «У скина своя раскладка HUD — щёлкните, чтобы импортировать». Щелчок импортирует её в новую свою раскладку с именем скина (занятое — «<имя> (2)»), и она **становится активной**: игрок прямо попросил HUD этого скина. Без щелчка ничего не меняется (ADR-0061). Спрайты не копируются: элементы берут текстуры из скина, как и в лазере.

## Последствия
- `slam-formats`: модуль `lazer_hud` без зависимостей от UI. `slam-app`: перевод, запросы `OfferLazer`/`ImportLazer` у потока раскладок, вариант уведомления. Строки — ключи Fluent.
- Импорт повторяется при каждом щелчке; повторный выбор того же скина снова предлагает импорт.
- Шкала `colour` и элементы `Unknown` появятся на экране вместе со своими компонентами; редактор покажет их уже сейчас.

## Отвергнутые варианты
- **Переносить разделы всех рулсетов.** SLAM — только osu!standard; лишние элементы мешали бы.
- **Пересчитывать ближайшую привязку при `UsesFixedAnchor: false`.** Лазер так делает только в редакторе; при игре позиция та же.
- **Импорт без активации, как `.slamhud`.** Щелчок по предложению скина означает «хочу HUD скина»; ещё один шаг в экране раскладок ничего не даёт.
- **Отбрасывать неизвестные компоненты.** Раскладка теряла бы данные, которые пригодятся, когда SLAM научится их рисовать.
