> **Alpha build for testers.** Many features are missing and crashes are possible. Русская версия — ниже.

## English

### What's new in 0.2.1
**Languages**
- SLAM speaks Simplified Chinese: the interface, the installer, the guide and the documents. Thanks to [realdubi906w](https://github.com/realdubi906w) for the translation. The newest texts, mostly in the frame rate settings, are still in English there.
- Chinese and Japanese song titles are shown properly. To see titles and artists in the original language, turn on **Settings → Layout → Song info in original language**.
- Want SLAM in your language? There is a [guide for translators](https://github.com/sheynor43/SLAM/blob/main/docs/TRANSLATING.md).

**Mods**
- 29 more of lazer's mods, Flashlight, Wind Up, Wind Down and Adaptive Speed among them. All of lazer's osu!standard mods can now be chosen.
- A mod's settings open in a window of their own. The chosen mods stand on a plate over the **Mods** button, with their settings: `DT 1.20x`.

**Results**
- Choose how the results look in **Settings → Layout → Design settings**: SLAM's own screen, as in stable or as in lazer.
- Or build your own in the editor: move, resize and hide parts, add pictures and GIFs. Layouts can be shared as `.slamresults` files.

**Sound**
- If the sound device is lost, SLAM says so, pauses the play and brings the sound back by itself. No restart needed.
- Music gets quieter while SLAM's window is inactive. This can be changed in **Settings → Audio**.

**Frame rate**
- Frame rates are picked from a list that knows your display: 2x, 4x or 8x its refresh rate, 1000 FPS, unlimited or your own number.
- A new **VSync (VRR)** mode for G-Sync and FreeSync displays: no tearing, low delay.

**Small things**
- Hold the right mouse button over the song list to scroll through it quickly.
- **Shift+Tab** hides the interface during a play. F1, F2 and F3 in song select can be rebound.
- A click on the "beatmap imported" notification opens that beatmap.
- Gameplay rules follow osu!lazer 2026.1223.1.
- Fixed: files and the game folder now open in the right place on Windows, the logo no longer jumps on its way back to the main menu, the song details no longer blink when you switch difficulty.

**Playing on Windows? Please check these**

We tested this version on Linux only. If something is wrong, tell us through **Settings → Feedback**:
- the sound comes back after you unplug and plug in your headphones or change the output device;
- **Open folder** after saving a replay or a screenshot shows that file;
- **VSync (VRR)** works on a G-Sync or FreeSync display, with both Direct3D 11 and OpenGL.

**Known limitations**
- Replays are saved and imported, but cannot be watched in the game yet.
- The stable rules profile is experimental: judgement, sliders, spinners and health follow stable, but the score shown is lazer's. Lazer's rules are the default.
- A beatmap's offset is kept only until SLAM is closed.
- Korean text is not shown yet.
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
- **Updating from an older version:** SLAM offers the update itself. Settings, scores and skins stay.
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

### Что нового в 0.2.1
**Языки**
- SLAM переведён на упрощённый китайский: интерфейс, установщик, гайд и документы. Спасибо [realdubi906w](https://github.com/realdubi906w) за перевод. Самые новые тексты, в основном в настройках частоты кадров, там пока на английском.
- Китайские и японские названия песен показываются правильно. Чтобы видеть названия и исполнителей на языке оригинала, включите **Настройки → Экран → Данные песни на языке оригинала**.
- Хотите SLAM на своём языке? Есть [руководство для переводчиков](https://github.com/sheynor43/SLAM/blob/main/docs/TRANSLATING.md) (на английском).

**Моды**
- Ещё 29 модов лазера, среди них Flashlight, Wind Up, Wind Down и Adaptive Speed. Теперь можно выбрать любой мод лазера для osu!standard.
- Настройки мода открываются в отдельном окне. Выбранные моды стоят на плашке над кнопкой модов вместе с настройками: `DT 1.20x`.

**Результаты**
- Вид результатов выбирается в **Настройки → Экран → Дизайн**: собственный экран SLAM, как в stable или как в лазере.
- Или соберите свой в редакторе: двигайте, растягивайте и скрывайте части, добавляйте картинки и GIF. Раскладками можно делиться в файлах `.slamresults`.

**Звук**
- Если звуковое устройство пропало, SLAM сообщит об этом, поставит игру на паузу и сам вернёт звук. Перезапуск не нужен.
- Музыка становится тише, пока окно SLAM неактивно. Это меняется в **Настройки → Звук**.

**Частота кадров**
- Частота выбирается из списка, который знает ваш монитор: 2x, 4x или 8x его частоты, 1000 FPS, без ограничения или своё число.
- Новый режим **VSync (VRR)** для мониторов с G-Sync и FreeSync: без разрывов кадра и с малой задержкой.

**Мелочи**
- Зажмите правую кнопку мыши над списком карт, чтобы быстро его пролистать.
- **Shift+Tab** скрывает интерфейс во время игры. F1, F2 и F3 в выборе песни можно переназначить.
- Щелчок по уведомлению об импорте карты открывает эту карту.
- Правила игры соответствуют osu!lazer 2026.1223.1.
- Исправлено: файлы и папка игры на Windows открываются там, где нужно; логотип не дёргается при возврате в главное меню; сведения о песне не мигают при смене сложности.

**Играете на Windows? Проверьте, пожалуйста**

Эту версию мы проверяли только на Linux. Если что-то не так, напишите через **Настройки → Связь**:
- звук возвращается, если вынуть и вставить наушники или сменить устройство вывода;
- **В папку** после сохранения реплея или скриншота показывает именно этот файл;
- **VSync (VRR)** работает на мониторе с G-Sync или FreeSync, и с Direct3D 11, и с OpenGL.

**Известные ограничения**
- Реплеи сохраняются и импортируются, но посмотреть их в игре пока нельзя.
- Профиль правил stable экспериментальный: судейство, слайдеры, спиннеры и здоровье — как в stable, но счёт показывается лазерный. По умолчанию — правила лазера.
- Смещение карты помнится только до закрытия SLAM.
- Корейский текст пока не показывается.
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
- **Обновление со старой версии:** SLAM предложит его сам. Настройки, рекорды и скины останутся.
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

