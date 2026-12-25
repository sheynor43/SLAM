> **Alpha build for testers.** Many features are missing and crashes are possible. Русская версия — ниже.

## English

### What's new in 0.2.0
**A new look**
- Every screen is redrawn in SLAM's own style: main menu, song select, mods, the screen before a play, pause, fail, results, settings, notifications and volume. Screens flow into each other.
- Seven more colour schemes: Gruvbox, Tokyo Night, Catppuccin, Nord, Dracula, Rosé Pine and Everforest.
- A new intro with a voice, and SLAM's own interface sounds. Each sound can be changed or turned off: **Settings → Audio → Sounds**.
- The music player has a queue and playlists. The top bar can be rearranged to your taste.

**Installer and first start**
- An installer for Windows and Linux: shortcuts, updating, moving and removing. No administrator rights needed. The portable zip and the AppImage stay.
- A welcome window with a quick setup and a guide. It can bring settings over from osu!stable or osu!lazer.

**Play**
- Practice (hold **Shift** in a play): jump anywhere, repeat a part, change the speed, play with a metronome.
- Results show timing, health, performance points and every miss with a preview. Local scores keep these details too.
- SLAM can suggest the beatmap's offset from your last play. The general offset is kept for each sound device.
- Mod presets, combo bursts, screen scaling, playfield border, hit animations on or off, a new break display.

**Skins and HUD**
- SLAM has a default skin of its own.
- Skin builder: put a skin together from the parts of others.
- HUD layouts with an editor in the game. A lazer skin's own layout works as it is.
- `.osk` import, and skins reload when their files change.
- SLAM can open `.osz`, `.olz`, `.osk` and `.osr` files with a double click: **Settings → Feedback → Open osu! files with SLAM**.

**Speed**
- About 10 % more frames per second in a play with a skin, measured on Linux.
- Windows now runs on Direct3D 11 by default, whatever renderer was saved before. If something looks wrong, choose OpenGL in **Settings → Layout**.

**Known limitations**
- Replays are saved and imported, but cannot be watched in the game yet.
- The stable rules profile is experimental: judgement, sliders, spinners and health follow stable, but the score shown is lazer's. Lazer's rules are the default.
- Not all of lazer's mods are here yet: Flashlight, for example, is missing.
- A beatmap's offset is kept only until SLAM is closed.
- No accounts, online scores or multiplayer.

### Download
| | Installer | Without installing |
|---|---|---|
| **Windows 10+ x64** | `SLAM-Setup.exe` | `SLAM-windows-x64.zip` |
| **Linux x64** | `SLAM-Setup-x86_64.AppImage` | `SLAM-x86_64.AppImage` |

The files with the version in their names are the same builds: SLAM 0.1.5 needs them to update itself.

### Requirements
- A graphics card with Direct3D 11 (Windows) or OpenGL 3.3 (Linux).
- Linux: X11 or Wayland, glibc 2.35 or newer (Ubuntu 22.04 and later), PipeWire for sound. For the folder picker: xdg-desktop-portal or zenity.

### Running
- **Windows, installer:** run `SLAM-Setup.exe` and follow the steps.
- **Windows, portable:** extract the zip anywhere and run `slam.exe`.
- **Linux, installer:** run this in a terminal, it downloads the installer and opens it:
  ```sh
  curl -fsSL https://raw.githubusercontent.com/sheynor43/SLAM/main/packaging/linux/install.sh | sh
  ```
  Or download `SLAM-Setup-x86_64.AppImage`, make it executable (`chmod +x`) and run it.
- **Linux, AppImage:** `chmod +x SLAM-x86_64.AppImage`, then run the file.
- **Updating from 0.1.5:** SLAM offers the update itself. Settings, scores and skins stay.
- If your beatmap folder was not found automatically, choose it in the settings: osu!stable's `Songs` or any folder with extracted `.osz` files.

### Troubleshooting
- **Windows says "Windows protected your PC".** The build is not signed. Click **More info → Run anyway**.
- **The AppImage does not start and mentions FUSE.** Install `fuse3` (or `fuse2`) with your package manager, or run it with `--appimage-extract-and-run`.
- **The AppImage says a `GLIBC_…` version is not found.** SLAM needs glibc 2.35, as in Ubuntu 22.04, or newer.
- **No sound on Linux.** SLAM plays only through PipeWire: check that it is running (`systemctl --user status pipewire`). Systems with PulseAudio alone, such as a stock Ubuntu 22.04, have no sound.
- **Crackling sound.** Raise `buffer_frames` in the `[audio]` section of `slam.toml` in the settings folder (see below), e.g. to the next power of two.
- **Black screen or an OpenGL error.** Update the graphics driver; on laptops, run SLAM on the discrete GPU.
- **Stutter while recording the screen (OBS) on Linux.** SLAM asks the GPU for high priority, but the kernel grants it only with the `CAP_SYS_NICE` capability, which an AppImage cannot carry. Extract it with `./SLAM-*.AppImage --appimage-extract`, run `sudo setcap cap_sys_nice+ep squashfs-root/usr/bin/slam` and start `squashfs-root/AppRun`. Repeat after each update.
- **Black or broken screen after changing the screen mode or display.** In the `[window]` section of `slam.toml` (see below) set `mode = "windowed"` and `display = 0`, or delete the `[window]` section.
- **Start from clean settings.** Delete (or move away) the settings folder. If you used the installer on Linux, keep `~/.local/share/slam/app`: the game itself is there.
  - Windows: `%APPDATA%\SLAM`
  - Linux: `~/.config/slam` (settings) and `~/.local/share/slam` (replays, cache)
- **Portable mode.** Put an empty file named `portable` next to `slam.exe`: settings and data are then kept next to it.

### Reporting a bug
The quickest way is **Settings → Feedback**: it opens a form with the version and your system filled in. Or open an [issue](https://github.com/sheynor43/SLAM/issues/new) with:
- the SLAM version and your OS;
- what you did, what you expected and what happened;
- the beatmap, if the problem is tied to one (a link or the file);
- the log `slam.log` from the `logs` folder (if SLAM stops with an error, the error window shows where it is):
  - Windows: `%APPDATA%\SLAM\logs` (portable mode: `logs` next to `slam.exe`)
  - Linux: `~/.local/share/slam/logs`

---

## Русский

### Что нового в 0.2.0
**Новый вид**
- Все экраны нарисованы заново в собственном стиле SLAM: главное меню, выбор песни, моды, экран перед игрой, пауза, провал, результаты, настройки, уведомления и громкость. Экраны плавно переходят друг в друга.
- Ещё семь цветовых схем: Gruvbox, Tokyo Night, Catppuccin, Nord, Dracula, Rosé Pine и Everforest.
- Новая заставка с голосом и собственные звуки интерфейса. Каждый звук можно заменить или выключить: **Настройки → Звук → Звуки**.
- В плеере появились очередь и плейлисты. Верхнюю панель можно переставить под себя.

**Установщик и первый запуск**
- Установщик для Windows и Linux: ярлыки, обновление, перенос и удаление. Права администратора не нужны. Портативный архив и AppImage остались.
- Приветственное окно с быстрой настройкой и гайдом. Оно может перенести настройки из osu!stable или osu!lazer.

**Игра**
- Практика (зажмите **Shift** во время игры): переход в любое место, повтор отрезка, скорость, метроном.
- Результаты показывают тайминг, здоровье, pp и каждый промах с предпросмотром. Локальные рекорды тоже хранят эти подробности.
- SLAM может предложить смещение карты по прошлой игре. Общее смещение запоминается для каждого звукового устройства.
- Пресеты модов, комбо-взрывы, масштаб экрана, граница поля, выключатель анимации попаданий, новый вид перерывов.

**Скины и HUD**
- У SLAM есть собственный стандартный скин.
- Сборка скина: соберите свой из частей других.
- Раскладки HUD с редактором прямо в игре. Своя раскладка скина из лазера работает как есть.
- Импорт `.osk`; скин перезагружается, когда меняются его файлы.
- SLAM может открывать `.osz`, `.olz`, `.osk` и `.osr` двойным щелчком: **Настройки → Связь → Открывать файлы osu! в SLAM**.

**Скорость**
- Примерно на 10 % больше кадров в секунду в игре со скином, замерено на Linux.
- На Windows теперь по умолчанию Direct3D 11, какой бы рендер ни был сохранён раньше. Если что-то выглядит не так, выберите OpenGL в **Настройки → Экран**.

**Известные ограничения**
- Реплеи сохраняются и импортируются, но посмотреть их в игре пока нельзя.
- Профиль правил stable экспериментальный: судейство, слайдеры, спиннеры и здоровье — как в stable, но счёт показывается лазерный. По умолчанию — правила лазера.
- Есть ещё не все моды лазера: например, нет Flashlight.
- Смещение карты помнится только до закрытия SLAM.
- Нет аккаунтов, онлайн-рекордов и мультиплеера.

### Скачать
| | Установщик | Без установки |
|---|---|---|
| **Windows 10+ x64** | `SLAM-Setup.exe` | `SLAM-windows-x64.zip` |
| **Linux x64** | `SLAM-Setup-x86_64.AppImage` | `SLAM-x86_64.AppImage` |

Файлы с версией в имени — те же сборки: они нужны SLAM 0.1.5, чтобы обновиться.

### Требования
- Видеокарта с Direct3D 11 (Windows) или OpenGL 3.3 (Linux).
- Linux: X11 или Wayland, glibc 2.35 или новее (Ubuntu 22.04 и позже), PipeWire для звука. Для выбора папки — xdg-desktop-portal или zenity.

### Запуск
- **Windows, установщик:** запустите `SLAM-Setup.exe` и пройдите шаги.
- **Windows, портативно:** распакуйте архив в любую папку и запустите `slam.exe`.
- **Linux, установщик:** выполните в терминале — команда скачает установщик и откроет его:
  ```sh
  curl -fsSL https://raw.githubusercontent.com/sheynor43/SLAM/main/packaging/linux/install.sh | sh
  ```
  Или скачайте `SLAM-Setup-x86_64.AppImage`, сделайте исполняемым (`chmod +x`) и запустите.
- **Linux, AppImage:** `chmod +x SLAM-x86_64.AppImage`, затем запустите файл.
- **Обновление с 0.1.5:** SLAM предложит его сам. Настройки, рекорды и скины останутся.
- Если папка с картами не нашлась сама, укажите её в настройках: `Songs` из osu!stable или любая папка с распакованными `.osz`.

### Если что-то не так
- **Windows пишет «Система Windows защитила ваш компьютер».** Сборка не подписана. Нажмите **Подробнее → Выполнить в любом случае**.
- **AppImage не запускается и упоминает FUSE.** Установите `fuse3` (или `fuse2`) пакетным менеджером или запустите с ключом `--appimage-extract-and-run`.
- **AppImage пишет, что не найдена версия `GLIBC_…`.** SLAM нужна glibc 2.35, как в Ubuntu 22.04, или новее.
- **Нет звука на Linux.** SLAM играет только через PipeWire: проверьте, что он запущен (`systemctl --user status pipewire`). Там, где есть только PulseAudio, например в обычной Ubuntu 22.04, звука не будет.
- **Треск в звуке.** Увеличьте `buffer_frames` в разделе `[audio]` файла `slam.toml` в папке настроек (см. ниже), например до следующей степени двойки.
- **Чёрный экран или ошибка OpenGL.** Обновите драйвер видеокарты; на ноутбуке запускайте SLAM на дискретной видеокарте.
- **Подтормаживания при записи экрана (OBS) на Linux.** SLAM просит у видеокарты высокий приоритет, но ядро даёт его только с правом `CAP_SYS_NICE`, которое AppImage не может нести. Распакуйте его: `./SLAM-*.AppImage --appimage-extract`, выполните `sudo setcap cap_sys_nice+ep squashfs-root/usr/bin/slam` и запускайте `squashfs-root/AppRun`. После каждого обновления — заново.
- **Чёрный или сломанный экран после смены режима экрана или монитора.** В разделе `[window]` файла `slam.toml` (см. ниже) задайте `mode = "windowed"` и `display = 0` или удалите раздел `[window]`.
- **Начать с чистых настроек.** Удалите (или перенесите) папку настроек. Если ставили установщиком на Linux, оставьте `~/.local/share/slam/app`: там сама игра.
  - Windows: `%APPDATA%\SLAM`
  - Linux: `~/.config/slam` (настройки) и `~/.local/share/slam` (реплеи, кэш)
- **Портативный режим.** Положите пустой файл `portable` рядом с `slam.exe` — настройки и данные будут храниться рядом с ним.

### Как сообщить об ошибке
Быстрее всего — **Настройки → Связь**: откроется форма, где уже указаны версия и система. Или создайте [issue](https://github.com/sheynor43/SLAM/issues/new) и укажите:
- версию SLAM и ОС;
- что делали, что ожидали и что произошло;
- карту, если ошибка связана с ней (ссылку или файл);
- лог `slam.log` из папки `logs` (если SLAM остановился с ошибкой, окно ошибки показывает, где он):
  - Windows: `%APPDATA%\SLAM\logs` (портативный режим: `logs` рядом с `slam.exe`)
  - Linux: `~/.local/share/slam/logs`

