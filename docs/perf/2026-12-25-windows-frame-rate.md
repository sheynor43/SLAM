# Частота кадров на Windows: откуда потолок и что с ним можно сделать

- Даты замеров: 2026-12-24 и 2026-12-25
- Итог:
  - На Windows SLAM выдаёт в игре примерно 4–4,5 тыс. FPS против 8–12 тыс. на Linux на той же машине. Разница возникает не в коде SLAM: на Windows дороже обходится каждый вывод кадра на экран. Пустой кадр без единого спрайта упирается в ~7400 FPS на D3D11 и в ~5000 на OpenGL.
  - Высокий FPS OpenGL в режиме borderless ненастоящий: кадры уходят копией в композитор, на экран попадает около 79 в секунду с задержкой ~11 мс.
  - Vulkan на этой машине потолок не поднимает, а снижает: драйвер AMD выводит его через тот же DXGI с лишней копией.
  - Правки по итогам: очистка промежуточной текстуры слайдера только по рамке тела (+4 % FPS), флаг D3D11 `PREVENT_INTERNAL_THREADING_OPTIMIZATIONS` (+4,5 % FPS, задержка до экрана 0,41 → 0,31 мс), подстройка запаса лимитера под таймер Windows ([ADR-0292](../adr/0292-adaptive-limiter-spin-windows.md)), компиляция шейдеров D3D11 один раз на устройство (убран фриз ~1,5 с в начале каждой карты).
  - Лучший режим на Windows — D3D11 в режиме «Полный экран».

## Машина и сценарий
Windows 11 Pro 10.0.26300, Ryzen 7 5700X, Radeon RX 6700 XT (драйвер 26.10.1; Chill, Anti-Lag, Enhanced Sync, FRTC и тройная буферизация OpenGL выключены, HDR выключен), два монитора 1920×1080, основной на 180 Гц. Release-сборка `x86_64-pc-windows-msvc`. Тот же ПК на Linux: 8–12 тыс. FPS в игре ([2026-12-24-play-frame-rate.md](2026-12-24-play-frame-rate.md)).

Игра: `SLAM_TOUR_SCRIPT=frames` (автоигрок, Victorius — Age of Tyranny [Revolt], средний FPS за 10 с), скин vaxei-bacon, update 8000 Гц, отрисовка без лимита, счётчик FPS выключен. Режим вывода и задержка до экрана — PresentMon 2.6.1. При ~4000 FPS PresentMon теряет часть событий, поэтому FPS берётся из лога SLAM, а из PresentMon — режим вывода и время на кадр.

## Как мерили
Ниже — всё, чем мерили, в том виде, чтобы замер можно было повторить на другой машине.

### Сборка
Release-сборка `slam-app` под `x86_64-pc-windows-msvc`. На этой машине нет Visual Studio Build Tools, поэтому C/C++-зависимости собирались через `cargo-xwin` 0.23.1 с LLVM 23 (`clang-cl`, `lld-link`, `llvm-rc`) и CRT/SDK из кэша `xwin`. Сборка CI (MSVC) может отличаться по скорости на единицы процентов; сравнения ниже всегда внутри одной сборочной схемы.

```sh
cargo xwin build --release -p slam-app --locked --target x86_64-pc-windows-msvc
```

Тесты `cargo xwin test` пытается запустить через `wine`, поэтому их собирали с `--no-run` и запускали получившиеся `.exe` из `target/x86_64-pc-windows-msvc/release/deps/` напрямую, проверяя строку `running N tests` с N > 0.

Для каждого замера — отдельная портативная копия игры (файл `portable` рядом с `slam.exe`), в библиотеке одна карта, один скин. Данные игрока в `%APPDATA%\SLAM` не участвуют.

### 1. FPS в настоящей игре: тур `frames`
Игра сама проходит экраны по сценарию: меню → выбор карт → мод Autoplay → старт карты; с 9-й по 19-ю секунду считает нарисованные кадры и пишет в лог `tour: N frames per second`. Это та же игра, что у игрока, со всеми слоями, HUD и скином, а не отдельная сцена.

```sh
SLAM_TOUR=<папка для кадра> SLAM_TOUR_SCRIPT=frames slam.exe --songs <папка с одной картой>
```

Настройки копии: `intro = false`, `frame.draw = "unlimited"`, `frame.update_hz = 8000`, `frame.show_fps = false`, `window.mode` и `window.renderer` — по замеру. Кадр в конце тура (`frames.png`) проверяется глазами: что карта действительно играется и рисуется верно.

Разброс между прогонами — до ±5 %, изредка один прогон выбивается сильнее (в серии 3900/3903/4500 последний — выброс). Поэтому правки сравнивались **вперемежку**: старая и новая сборки (или переменная окружения «вкл/выкл») чередуются, по три пары, сравниваются медианы. Если хотя бы одна пара шла против общего вывода, это записано.

### 2. Синтетика: `slam bench`
Встроенная сцена из N спрайтов без игры. Даёт отдельно время отрисовки (`draw`), время в `present`, опоздание лимитера и долгие кадры.

```sh
slam.exe bench --renderer d3d11|opengl --hz 0|1000|3000 --seconds 15 --warmup 2 [--fullscreen] [--sprites 0] [--spin-us US] --dump frames.csv
```

- `--sprites 0 --fullscreen --hz 0` — пустой кадр на весь экран: потолок вывода кадра без всякой работы сцены.
- `--hz 1000` и `--hz 3000` — проверка лимитера: «limiter lateness» — насколько позже дедлайна лимитер вернул управление (p50/p99/p99.9/max). Бюджет ARCHITECTURE §18 — p99 < 50 мкс.
- `--spin-us` — фиксированный запас активного ожидания (сравнение 200/500/1000 мкс).

### 3. Этапы кадра: временные пробы
Чтобы понять, где тратится время кадра в настоящей игре, в функцию кадра потока отрисовки временно вставлялись отметки `Instant::now()` до и после подготовки кадра, сборки и отрисовки, и вызова `present`. Медианы за каждые 4 с писались в лог. Пробы в репозиторий не попали.

Так же временно отключались части сцены переменными окружения, чтобы увидеть их цену: тела слайдеров целиком; очистка промежуточной текстуры слайдера; эффекты (вспышки, след курсора, всплески комбо); скин (без скина); затемнение фона 100 %. Результаты — в разделе «Что стоит сцена».

Время старта карты мерилось так же: отметки в `Scene::start` по шагам (создание рендереров спрайтов, рендерера слайдеров, загрузка тел слайдеров, ожидание глифов, фон паузы). Отсюда найдены 1,36 с на 21 вызов `D3DCompile`.

### 4. PresentMon: режим вывода и задержка до экрана
[PresentMon](https://github.com/GameTechDev/PresentMon) от Intel (2.6.1, консольная версия, подпись Intel) записывает события вывода кадров из ETW. Запуск во время тура, через 10 с после старта игры, на 6–10 с:

```sh
PresentMon-2.6.1-x64.exe --process_name slam.exe --timed 6 --terminate_after_timed \
    --no_console_stats --stop_existing_session --output_file out.csv
```

Какие столбцы смотрели:

| Столбец | Что значит |
|---|---|
| `PresentMode` | Как Windows вывела кадр. `Hardware: Independent Flip` — буфер игры показан напрямую, без композитора. `Composed: Flip` и `Composed: Copy with GPU GDI` — кадр прошёл через композитор DWM (копия, задержка, часть кадров не показана). |
| `PresentRuntime` | Через что вывели: `DXGI` или `Other`. Для Vulkan и OpenGL на AMD здесь тоже `DXGI` — значит, драйвер выводит их через свой DXGI-swapchain. |
| `AllowsTearing` | Разрешён ли разрыв кадра (вывод без ожидания вертикальной развёртки). |
| `MsUntilDisplayed` | От вызова `present` до появления кадра на экране — главный показатель задержки вывода. |
| `MsBetweenDisplayChange` | Промежуток между кадрами, которые действительно сменились на экране. По нему видно, сколько кадров показано: у OpenGL в borderless — каждые ~12,7 мс. |
| `MsGPUTime` | Время работы видеокарты над кадром. |
| `MsInPresentAPI` | Сколько поток провёл внутри `present`. |
| `MsCPUBusy` | Работа процессора над кадром между выводами. |

Оговорки:
- При частоте больше ~1500 кадров в секунду PresentMon теряет события ETW: при 3933 FPS в логе SLAM он записал около 1500 кадров в секунду. Поэтому FPS из PresentMon не используется, а паузы в его CSV — не доказательство фриза. Время на кадр и режим вывода по записанным кадрам верны.
- PresentMon без прав администратора видит только процессы текущего пользователя, этого хватает.

### 5. Опыт с Vulkan
Отдельная программа вне репозитория SLAM (Rust, [`ash`](https://crates.io/crates/ash) 0.38), чтобы проверить потолок Vulkan без переписывания рендера:
- окно без рамки на весь основной монитор (WinAPI `WS_POPUP`);
- swapchain из 3 изображений `B8G8R8A8_UNORM`, режим `VK_PRESENT_MODE_IMMEDIATE_KHR` (поддерживались `IMMEDIATE`, `FIFO`, `FIFO_RELAXED`; `MAILBOX` драйвер не предлагает);
- на каждое изображение заранее записан буфер команд: барьер → `vkCmdClearColorImage` → барьер в `PRESENT_SRC_KHR`; два кадра в полёте (забор + семафоры), как задержка кадра 2 у D3D11;
- второй прогон — с `VK_EXT_full_screen_exclusive` в режиме `APPLICATION_CONTROLLED` и `vkAcquireFullScreenExclusiveModeEXT` (вызов вернул `VK_SUCCESS`);
- 10 с, FPS по секундам и p50/p99 времени `vkQueuePresentKHR`; параллельно PresentMon.

Это сравнимо с `slam bench --sprites 0 --fullscreen --hz 0` на D3D11: тоже пустой кадр, только очистка и вывод.

### 6. Сравнение с другим клиентом
[mosu](https://github.com/morasooma/mosu) собран из исходников (`dotnet build osu.Desktop/osu.Desktop.csproj -c Release`, .NET SDK 10.0.405), отдельная папка данных. Настройки как у SLAM: Direct3D 11, полный экран, без ограничения кадров, тот же скин и та же карта с автоигроком. FPS — по счётчику mosu, время на кадр и задержка — PresentMon за 10 с игры.

### 7. Окружение, которое проверили до замеров
- Драйвер AMD: Radeon Chill, Anti-Lag, Enhanced Sync, ограничение кадров FRTC, тройная буферизация OpenGL — выключены. Anti-Lag 1 сам вставляет задержку в обработку команд ([GPUOpen](https://gpuopen.com/learn/integrating-amd-radeon-anti-lag-2-sdk-in-your-game/)), а тройная буферизация OpenGL и HDR, по данным [PCGamingWiki](https://www.pcgamingwiki.com/wiki/Topic:Xxtxh91tem0bcfe1), переводят вывод OpenGL на AMD на DXGI-swapchain.
- HDR в Windows выключен.
- Во время замеров не было записи экрана и оверлеев.

## Лимитер кадров
`slam bench`, окно, 15 с, опоздание лимитера в мкс (p50 / p99 / max). Высокоточный таймер Windows (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) иногда просыпается на 100–300 мкс позже, чем просили; запас в 200 мкс этого не покрывает.

| | Запас | 1000 Гц | 3000 Гц |
|---|---|---|---|
| D3D11 | 200 мкс (было) | 10 / 87 / 310 | — |
| D3D11 | 500 мкс | 0 / 0 / 213 | — |
| D3D11 | 1000 мкс | 0 / 2 / 103 | — |
| D3D11 | адаптивный | 0 / 0 / 320 | 0 / 9 / 434 |
| OpenGL | 200 мкс (было) | 0 / 20 / 133 | — |
| OpenGL | 500 мкс | 0 / 11 / 110 | — |
| OpenGL | адаптивный | 0 / 39 / 352 | 0 / 57 / 472 |

У OpenGL разброс между прогонами большой (p99 при 3000 Гц — 14 и 57 мкс в двух прогонах). Устройство адаптивного запаса — в [ADR-0292](../adr/0292-adaptive-limiter-spin-windows.md).

## Куда уходит время кадра
Временные замеры этапов кадра в игре (медианы):

| | Подготовка кадра | Сборка и отрисовка | `present` |
|---|---|---|---|
| D3D11 | 3 мкс | ~45 мкс | ~160 мкс |
| OpenGL | 0,6 мкс | ~55 мкс | 150–190 мкс |

Работа SLAM на процессоре (~50 мкс) примерно та же, что на Linux. Остальное время поток ждёт в `present`, пока видеокарта и система выведут кадр.

Пустой кадр (`slam bench --sprites 0 --fullscreen --hz 0`):

| | FPS | `present`, p50 |
|---|---|---|
| D3D11 | 7389 | 105 мкс |
| OpenGL | 4952 | 208 мкс |
| D3D11, 500 спрайтов | 4896 | 145 мкс |

Даже без единого спрайта вывод кадра на D3D11 стоит около 0,1 мс. Это и есть потолок.

### Что стоит сцена
Отключение частей сцены в настоящей игре, D3D11, полный экран:

| Вариант | FPS |
|---|---|
| Как есть (два прогона) | 4206, 4127 |
| Без скина (встроенный) | 3533 |
| Затемнение фона 100 % | 3980 |
| Без вспышек, следа курсора и всплесков комбо | 3933 |
| Без тел слайдеров (две пары) | 4002 → 4275, 3846 → 4178 (+7 %) |
| Без очистки промежуточной текстуры слайдера (две пары) | 3936 → 4154, 4000 → 4233 (+5,6 %) |

Скин, фон и эффекты в пределах разброса. Заметно стоят только тела слайдеров, и основная их цена — полная очистка промежуточной текстуры на каждое тело. Её и убрали.

## Почему вывод кадра дороже, чем на Linux
На Windows всё взаимодействие с видеокартой идёт через WDDM (Windows Display Driver Model). Каждый `Present` проходит путь из программы в ядро (dxgkrnl), планировщик видеокарты и драйвер, и только затем буфер переключается. Это фиксированная плата за каждый кадр, не зависящая от того, что в нём нарисовано. На Linux (Mesa, KMS) путь от программы до переключения буфера короче. Microsoft пишет, что в режиме Independent Flip кадр идёт на экран «с той же эффективностью, что exclusive fullscreen» ([For best performance, use DXGI flip model](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model)). Значит, флагами DXGI эту плату не снять.

Задержка при этом не страдает: в полном экране на D3D11 каждый кадр попадает на экран через ~0,3 мс после `present`.

## Режимы окна: что на самом деле видно

| | Режим вывода (PresentMon) | Разрыв кадра | Показано кадров | До экрана | FPS в игре |
|---|---|---|---|---|---|
| OpenGL, «Полный экран» | Hardware: Independent Flip | да | все | 0,58 мс | 3727 |
| OpenGL, borderless | Composed: Copy with GPU GDI | нет | **439 из 18006** | **11,2 мс** | 7434 |
| D3D11, «Полный экран» | Hardware: Independent Flip | да | все | 0,43 мс | 3813 |
| D3D11, borderless | Hardware: Independent Flip | да | все | 0,44 мс | 3744 |

OpenGL на Windows — не родной API системы вывода. Драйвер AMD либо копирует кадр из буфера OpenGL в свой DXGI-swapchain (полный экран: отсюда ~0,2 мс на пустой кадр против ~0,1 у D3D11), либо отдаёт его через GDI в композитор Windows (borderless). Во втором случае счётчик считает нарисованные кадры, а не показанные. Поэтому borderless на OpenGL не годится как режим по умолчанию, хотя FPS в нём выше.

## Vulkan
Опыт: отдельная программа на Vulkan (`ash`), окно на весь экран, только очистка и вывод, `VK_PRESENT_MODE_IMMEDIATE_KHR`.

| | FPS пустого кадра | Режим вывода | До экрана | Время видеокарты |
|---|---|---|---|---|
| D3D11 (SLAM) | 7389 | Hardware: Independent Flip | ~0,3 мс | — |
| Vulkan | 3018 | Composed: Flip, через DXGI | 11,9 мс | 0,31 мс |
| Vulkan, `VK_EXT_full_screen_exclusive` | 2972 | Hardware: Independent Flip, через DXGI | 0,78 мс | 0,31 мс |

Драйвер AMD на Windows выводит Vulkan через внутренний DXGI-swapchain, с копией кадра. Об этом пишут разработчики DXVK и wgpu ([dxvk#3854](https://github.com/doitsujin/dxvk/issues/3854), [wgpu#8354](https://github.com/gfx-rs/wgpu/issues/8354)). Главный выигрыш Vulkan — меньше работы процессора на тысячи вызовов отрисовки, а у SLAM эта часть кадра и так ~50 мкс. Бэкенд Vulkan ради частоты кадров на Windows с AMD не нужен. На NVIDIA вывод Vulkan устроен иначе (настройка «Native / Layered on DXGI»), это не проверялось.

## Сравнение с mosu
[mosu](https://github.com/morasooma/mosu) — форк osu!lazer на собственном фреймворке и Veldrid. Тот же ПК, D3D11, полный экран, без лимита, тот же скин и карта с автоигроком:

| | mosu | SLAM |
|---|---|---|
| FPS (счётчик игры) | ~2000 | ~4100–4500 |
| Время видеокарты на кадр | 0,39 мс | 0,19–0,21 мс |
| От `present` до экрана | 1,63 мс | 0,31 мс |
| Режим вывода | Hardware: Independent Flip | то же |

На Linux у mosu 4–5 тыс. FPS, у SLAM 8–12 тыс. Оба теряют на Windows примерно в 2–2,5 раза, то есть это свойство платформы. mosu выводит кадры тем же путём, что и SLAM. Очередь DXGI у него глубже (до 3 кадров), отсюда большая задержка до экрана.

## Что сделано
- **Шейдеры D3D11 компилируются один раз на устройство.** Каждый спрайт-рендерер создаёт конвейер на каждый из 7 режимов смешивания, и каждый вызывал `D3DCompile` заново: 21 компиляция, ~1,36 с из 1,47 с старта каждой карты. После правки старт занимает 37–51 мс.
- **Очистка промежуточной текстуры слайдера — только по рамке тела** (с запасом в 2 пикселя), а не всей текстуры на каждое тело. Замер вперемежку, D3D11: медиана 3903 → 4066 FPS. Идея — из mosu (`MOSU_PATH_TIGHT_BLIT`). Только для D3D11 (`Device::WHOLE_CLEAR_IS_CHEAP`): на OpenGL под Linux (Mesa, та же машина) очистка всей текстуры не дороже — четыре круга вперемежку дали медиану 9878 FPS с ней и 9784 с очисткой по рамке.
- **`D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS`** на настоящей видеокарте. Три пары замеров, все лучше: 4266 → 4460 FPS; PresentMon: до экрана 0,409 → 0,314 мс, время видеокарты 0,209 → 0,194 мс. Флаг использует и Firefox ([bug 1092260](https://bugzilla.mozilla.org/show_bug.cgi?id=1092260)). Замерено только на AMD.
- **Запас активного ожидания лимитера подстраивается под таймер Windows** ([ADR-0292](../adr/0292-adaptive-limiter-spin-windows.md)): опоздание кадра p99 на D3D11 при 1000 Гц 87 → 0 мкс.

## Что не помогает
- Эксклюзивный полноэкранный режим (`SetFullscreenState`): Independent Flip ему равноценен (Microsoft, ссылка выше).
- `DXGI_PRESENT_DO_NOT_WAIT` при waitable-swapchain, больше буферов или более глубокая очередь кадров: последнее поднимает FPS, но добавляет задержку.
- MPO, `DXGI_SCALING`, приоритеты потоков и GPU, `DwmEnableMMCSS`: подтверждённого влияния на стоимость вывода нет.

## Что осталось
- Проверить флаг D3D11 и подстройку лимитера на NVIDIA и Intel.
- Сцена добавляет к пустому кадру ~0,1 мс работы видеокарты: время по проходам (timestamp-запросы) покажет, что ещё можно сократить.
- Готовить следующий кадр, пока выводится предыдущий: выигрыш ограничен временем видеокарты на кадр, не больше ~10 %, переделка большая.

## Источники
Уровень доверия указан там, где источник слабый. Замеры на этой машине важнее любого из них.

**Вывод кадров в Windows (DXGI, WDDM)**
- Microsoft — [For best performance, use DXGI flip model](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/for-best-performance--use-dxgi-flip-model): режимы вывода, Independent Flip «с той же эффективностью, что exclusive fullscreen», MPO, путь через DWM.
- Microsoft — [D3D11_CREATE_DEVICE_FLAG](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_create_device_flag): `PREVENT_INTERNAL_THREADING_OPTIMIZATIONS` («not recommended for general use»).
- Intel — [Sample application for Direct3D 12 flip model swap chains](https://www.intel.com/content/www/us/en/developer/articles/code-sample/sample-application-for-direct3d-12-flip-model-swap-chains.html): waitable-объект swapchain и задержка кадров.
- J. Pownby — [записи о графике и выводе кадров](https://www.jpownby.com/index.php/category/graphics/): как работает waitable-объект, `DXGI_PRESENT_DO_NOT_WAIT` не возвращает `WAS_STILL_DRAWING` на waitable-swapchain.
- NVIDIA — [Advanced API Performance: Swap Chains](https://developer.nvidia.com/blog/advanced-api-performance-swap-chains): рекомендации NVIDIA по swapchain (для D3D12 на NVIDIA; к D3D11 на AMD не относится).
- Форум разработчиков NVIDIA — [Present1 блокирует, когда не должен](https://forums.developer.nvidia.com/t/bug-report-nvidia-geforce-drivers-cause-idxgiswapchain4-present1-to-block-when-it-should-not/250115).
- Blur Busters — [сравнение fullscreen-режимов в CS2](https://forums.blurbusters.com/viewtopic.php?t=10673&start=10): разница в пределах погрешности.
- Special K — [SwapChain](https://wiki.special-k.info/en/SwapChain): глубина очереди и буферов — ради плавности, ценой задержки.
- gHacks — [Optimizations for windowed games](https://www.ghacks.net/2022/08/25/how-to-optimize-windows-11-for-windowed-games/): настройка переводит blt-игры на flip; SLAM уже на flip.

**Флаг D3D11 и драйвер AMD**
- Mozilla — [bug 1092260](https://bugzilla.mozilla.org/show_bug.cgi?id=1092260): Firefox создаёт устройство D3D11 с `PREVENT_INTERNAL_THREADING_OPTIMIZATIONS`.
- OpenSmash Ultimate — [PR #682](https://github.com/OpenSmash-Ultimate/OpenSmash-Ultimate/pull/682): сообщение, что с флагом драйвер AMD не пользуется кэшем шейдеров (слабый источник, не проверялось).
- AMD GPUOpen — [Integrating AMD Radeon Anti-Lag 2 SDK](https://gpuopen.com/learn/integrating-amd-radeon-anti-lag-2-sdk-in-your-game/): что делает Anti-Lag 1 и 2.
- PCGamingWiki — [OpenGL и Vulkan на AMD через DXGI](https://www.pcgamingwiki.com/wiki/Topic:Xxtxh91tem0bcfe1) (любительский источник).

**Vulkan на Windows**
- AMD — исходный код драйвера [xgl: vk_swapchain.cpp](https://github.com/GPUOpen-Drivers/xgl/blob/2f28502c5e6e4f059a014ab30001a191328f7a5d/icd/api/vk_swapchain.cpp): управление полноэкранным режимом и выбор пути вывода.
- DXVK — [#3854](https://github.com/doitsujin/dxvk/issues/3854) (вывод Vulkan/OpenGL на AMD через DXGI), [#5895](https://github.com/doitsujin/dxvk/issues/5895) (`vkQueuePresentKHR` на AMD блокирует ~100 мс), выпуски [2.5.2](https://github.com/doitsujin/dxvk/releases/tag/v2.5.2) и [2.5.3](https://github.com/doitsujin/dxvk/releases/tag/v2.5.3) (неявный эксклюзивный режим у драйверов).
- wgpu — [#8354](https://github.com/gfx-rs/wgpu/issues/8354): неровные кадры Vulkan на Windows, когда драйвер неявно использует D3D-swapchain.
- Godot — [proposal #5692](https://github.com/godotengine/godot-proposals/issues/5692): DXGI flip как путь с наименьшей задержкой на Windows.
- s&box — [PR #13021](https://github.com/Facepunch/sbox-public/pull/13021): режимы вывода Vulkan на NVIDIA в PresentMon.
- Khronos community — [Native vs Layered on DXGI Swapchain](https://community.khronos.org/t/vulkan-present-mode-preferred-native-vs-layered-on-dxgi-swapchain/112055): настройка NVIDIA и её цена.
- AMD GPUOpen — [New Vulkan extensions in driver 19.6.2](https://gpuopen.com/news/new-vulkan-extensions-driver-19-6-2/): `VK_EXT_full_screen_exclusive`.
- AMD — примечания к драйверам [25.10.2](https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-25-10-2.html) (`present_id2`/`present_wait2`) и [24.9.1](https://www.amd.com/en/resources/support-articles/release-notes/RN-RAD-WIN-24-9-1.html) (Anti-Lag 2 для Vulkan); Phoronix — [Vulkan 1.3.291](https://www.phoronix.com/news/Vulkan-1.3.291-Released), [Anti-Lag в RADV](https://www.phoronix.com/news/Mesa-Vulkan-AMD-Anti-Lag).
- Игровые сравнения Vulkan и DX11 (CS2 и другие): [cybersportscore](https://cybersportscore.com/news/50857-dx11-and-vulkan-best-fps-comparison-for-cs2-beta-how-to-switch-from-directx-to-vulkan), [GamersNexus](https://gamersnexus.net/guides/2319-initial-vulkan-vs-dx11-benchmark-amd-v-nvidia) — упор в процессор, к стоимости вывода кадра не относятся.

**OpenGL через DXGI**
- [OpenGL-on-DXGI1.3](https://github.com/pmttavara/OpenGL-on-DXGI1.3) и [OpenGL-on-DXGI](https://github.com/nlguillemot/OpenGL-on-DXGI): вывод OpenGL в flip-swapchain через `WGL_NV_DX_interop2` и его ограничения.

**Другие клиенты osu!**
- osu!lazer — [выпуск 2023.326.0](https://github.com/ppy/osu/releases/tag/2023.326.0) (D3D11 по умолчанию), обсуждения [#23027](https://github.com/ppy/osu/discussions/23027), [#22962](https://github.com/ppy/osu/issues/22962), [#30349](https://github.com/ppy/osu/discussions/30349); osu-framework — [PR #6813](https://github.com/ppy/osu-framework/pull/6813) (VRR), [обсуждение #6719](https://github.com/ppy/osu-framework/discussions/6719) (таймер).
- McOsu — [обсуждение FPS](https://steamcommunity.com/app/607260/discussions/0/3104641620177693969/).
- [mosu](https://github.com/morasooma/mosu): `external/mosu-framework/osu.Framework/Graphics/Veldrid/DxgiInterop.cs` (очередь кадров, `MOSU_DXGI_MAX_FRAME_LATENCY`), `osu.Framework/Graphics/Lines/Path.cs` (`MOSU_PATH_TIGHT_BLIT`).
