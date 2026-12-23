# Основные команды SLAM. Список: just --list

# Сборка и тесты не занимают всю машину: два потока свободны, память ограничена,
# низкий приоритет CPU и диска (scripts/lowprio.sh; отключить — SLAM_LOWPRIO=0)
lp := "./scripts/lowprio.sh"

default: check

# Локальная проверка: fmt + clippy под Linux + тесты
check: fmt-check clippy-linux test

# Всё, что гоняет CI (плюс clippy с Tracy и под Windows)
check-full: fmt-check clippy test

# Любая команда cargo с ограничением нагрузки: just cargo test -p slam-osu
cargo *ARGS:
    {{lp}} cargo {{ARGS}}

fmt:
    {{lp}} cargo fmt --all

fmt-check:
    {{lp}} cargo fmt --all -- --check

clippy-linux:
    {{lp}} cargo clippy --workspace --all-targets -- -D warnings

clippy: clippy-linux
    {{lp}} cargo clippy -p slam-engine --all-targets --features tracy -- -D warnings
    {{lp}} cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings

# Тесты с коротким выводом
test *ARGS:
    ./scripts/test-summary.sh {{ARGS}}

# Лицензии и уязвимости зависимостей
deny:
    {{lp}} cargo deny check

bench *ARGS:
    {{lp}} cargo bench --workspace {{ARGS}}

# Удалить сборочные артефакты из target/, кроме базы бенчмарков (target/criterion)
clean:
    find target -mindepth 1 -maxdepth 1 ! -name criterion -exec rm -rf {} +

[positional-arguments]
run *ARGS:
    {{lp}} cargo build -p slam-audio-pw --release
    {{lp}} cargo build -p slam-app --release
    SLAM_BUILD_LOCK=0 {{lp}} cargo run -p slam-app --release -- "$@"

# Тестовый тон 440 Гц через аудио-HAL: just tone [--backend ИМЯ] [секунды] [кадры_буфера] [устройство]
tone *ARGS:
    {{lp}} cargo build -p slam-audio-pw --release
    {{lp}} cargo run -p slam-audio --release --example tone -- {{ARGS}}

# Хитсаунд через микшер по Enter: just hitsound [файл] [кадры_буфера]
hitsound *ARGS:
    {{lp}} cargo build -p slam-audio-pw --release
    {{lp}} cargo run -p slam-audio --release --example hitsound -- {{ARGS}}

# Скриншот-тесты скинов на программном рендере Mesa llvmpipe (ADR-0111); при расхождении кадры и разница - в target/tmp/screenshots
screenshots:
    {{lp}} cargo test -p slam-app --test screenshots -- --ignored

# Панель настроек в разных состояниях, 1920x1080, для сравнения с макетами: PNG в target/tmp/settings-shots (без эталонов)
settings-shots:
    {{lp}} cargo test -p slam-app --test settings_shots -- --ignored

# Выбор песни в вариантах (по умолчанию, обложка слева, ru, длинные названия, подсказки клавиш, кадры раскадровок входа и ухода), 1920x1080: PNG в target/tmp/song-select-shots (без эталонов)
song-select-shots:
    {{lp}} cargo test -p slam-app --test song_select_shots -- --ignored

# Плеер верхней панели (кнопка, карточка, пилюля), 1920x1080, en и ru: PNG в target/tmp/player-shots (без эталонов)
player-shots:
    {{lp}} cargo test -p slam-app --test player_shots -- --ignored

# Заставка при запуске на экранах разных форм и в другой теме: PNG в target/tmp/intro-shots (без эталонов)
intro-shots:
    {{lp}} cargo test -p slam-app --test intro_shots -- --ignored

# Перезаписать эталоны скриншотов; каждый изменённый эталон просмотреть перед коммитом
screenshots-update:
    SLAM_UPDATE_SCREENSHOTS=1 {{lp}} cargo test -p slam-app --test screenshots -- --ignored

# Скриншоты локального корпуса сторонних скинов (вне репозитория); FILTER - подстрока имени скина; путь к корпусу: SLAM_SKIN_CORPUS, по умолчанию ../slam-skins
skin-corpus FILTER="":
    SLAM_SKIN_CORPUS_FILTER={{quote(FILTER)}} {{lp}} cargo test -p slam-app --test skin_corpus -- --ignored --nocapture

# Перезаписать эталоны корпуса скинов (в slam-skins/reference); каждый изменённый эталон просмотреть
skin-corpus-update FILTER="":
    SLAM_UPDATE_SCREENSHOTS=1 SLAM_SKIN_CORPUS_FILTER={{quote(FILTER)}} {{lp}} cargo test -p slam-app --test skin_corpus -- --ignored --nocapture

# Корпусы реплеев; FILTER - подстрока пути «lazer/...» или «stable/...» (just corpus stable/ - только stable; путь к корпусу: SLAM_CORPUS, по умолчанию ../slam-corpus)
corpus FILTER="":
    SLAM_CORPUS_FILTER={{quote(FILTER)}} {{lp}} cargo test -p slam-osu --release --test corpus -- --ignored --nocapture

# Проверка локализации встроенных языков: just i18n check
i18n *ARGS:
    {{lp}} cargo run -p slam-app -- i18n {{ARGS}}

# Рисует экраны интерфейса с тестовыми данными в PNG без окна: target/tmp/ui-preview
ui-preview:
    {{lp}} cargo run -p slam-app -- ui-preview --out target/tmp/ui-preview --any-renderer

# Центр уведомлений и громкость, кадры en/ru в 1920x1080
notification-volume-shots:
    {{lp}} cargo run -p slam-app -- ui-preview --size 1920x1080 --language en --out target/tmp/notification-volume-shots/en --any-renderer --prefix notifications --prefix toast --prefix volume-rings --prefix volume-pill
    {{lp}} cargo run -p slam-app -- ui-preview --size 1920x1080 --language ru --out target/tmp/notification-volume-shots/ru --any-renderer --prefix notifications --prefix toast --prefix volume-rings --prefix volume-pill

# Главное меню, подтверждения, пауза и провал в en/ru на двух разрешениях.
menu-shots:
    set -e; \
    for size in 1920x1080 960x540; do \
        for lang in en ru; do \
            out="target/tmp/menu-shots/$size/$lang"; \
            map="crates/slam-app/tests/data/screenshots/maps/scene/scene.osu"; \
            {{lp}} cargo run -p slam-app -- ui-preview --size "$size" --language "$lang" --out "$out" --any-renderer --prefix menu- --prefix settings-confirmation; \
            {{lp}} cargo run -p slam-app -- screenshot "$map" --time 4800 --pause slam --language "$lang" --size "$size" --out "$out/pause" --any-renderer; \
            {{lp}} cargo run -p slam-app -- screenshot "$map" --time 9000 --fail --language "$lang" --size "$size" --out "$out/fail" --any-renderer; \
        done; \
    done
