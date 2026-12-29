<p align="center"><img src="docs/images/banner.webp" width="100%" alt="Панель Smooth поверх обоев: стекло подстраивается под их цвета, пилюля показывает музыку, уведомления и громкость"></p>
<h1 align="center">Smooth (WinRust &amp; Custom Edition)</h1>
<p align="center">Нативная оболочка для Windows 11 на Rust: стеклянная панель задач, быстрый поиск файлов через Rust Search, живой Alt+Tab с закрытием окон и гибкая раскладка островков.</p>
<p align="center"><a href="https://github.com/DudorovDanila/smooth-winrust/actions/workflows/ci.yml"><img src="https://github.com/DudorovDanila/smooth-winrust/actions/workflows/ci.yml/badge.svg" alt="CI"></a></p>
<p align="center"><a href="https://github.com/DudorovDanila/smooth-winrust/releases/latest">Релизы</a> · <a href="ARCHITECTURE.md">Архитектура</a> · <a href="docs/DESIGN.md">Upstream Design</a> · <a href="CHANGELOG.md">История изменений</a> · <a href="LICENSE">GPL-3.0</a></p>

![Тёмная тема Smooth: быстрые настройки, домашняя панель и Пуск над панелью](docs/images/dark.jpg)

Репозиторий представляет собой форк и локальную сборку [fursonek/smooth](https://github.com/fursonek/smooth) `v0.6.0` (базовый коммит `f8599a8`, текущая версия форка `0.6.5`), адаптированную для совместной работы с [WinRust](https://github.com/HuhDept/WinRust) и дополненную улучшениями `Alt+Tab`, раскладки панели задач, индикатором раскладки клавиатуры и автообновлением из `DudorovDanila/smooth-winrust`.

Smooth полностью заменяет штатную панель задач Windows 11, меню «Пуск», переключатель `Alt+Tab` и быстрые настройки одним нативным исполняемым файлом без браузерного движка, сторонних сервисов и учётных записей.

> **Безопасный запуск:** `smooth.exe --try` запускает панель рядом со штатной панелью задач Windows, не скрывая её и не перехватывая клавиши.

---

## Что добавлено поверх оригинального Smooth 0.6.0

### 1. Поиск файлов через Rust Search (WinRust)
- В «Пуске» (`Win` + ввод от 2 символов) Smooth напрямую опрашивает локальные индексы **WinRust 0.9.0** через именованные каналы `\\.\pipe\rs-search-<диск>` (`crates/platform/src/files/rust_search.rs`).
- Проверяет владельца канала (`SYSTEM` или `Administrators`), учитывает правила исключений из `%APPDATA%\WinRust\search-exclude.txt`, валидирует пути и ранжирует выдачу (точное совпадение → префикс → совпадение подстроки, с приоритетом пользовательского профиля).
- Не сканирует диски повторно и не запускает дочерние процессы `rs.exe`; если индексаторы недоступны, автоматически откатывается на Windows Search.

### 2. Интеграция экосистемы WinRust
- `Win+E` запускает **WinRust Explorer** (`C:\Program Files\winrust-files\rs-files.exe`) с автоматическим откатом на `explorer.exe`.
- `Win+I`, шестерёнка в «Пуске», а также поддерживаемые переходы настроек в виджетах, быстрых настройках и поиске «Пуск» (*Диски → Освободить место*, *Обои → Персонализация*, *Сеть/Wi-Fi*, *Bluetooth*, *Питание*, *Дисплей/Ночной свет*, *Звук*, *Приложения*, *Обновление Windows*, *Безопасность*, *О системе*) открывают нужный раздел прямо в **WinRust Settings** (`C:\Program Files\rust-settings\rust-settings.exe`) с автоматическим откатом на `ms-settings:` (ПКМ по шестерёнке в «Пуске» и разделы, которых нет в WinRust, открывают штатные Настройки Windows).
- В контекстное меню панели автоматически добавляются быстрые пункты запуска **WinRust Explorer**, **WinRust Settings**, **WinRust Shortcuts**, **Krokiet** и **Argus** (показываются только если соответствующая программа установлена).
- Включён безопасный скрипт [Switch-Folders.ps1](Switch-Folders.ps1) для переключения ассоциаций папок и дисков в `HKCU` с резервной копией и откатом.

### 3. Закрытие окон крестиком в `Alt+Tab`
- В правом верхнем углу каждой карточки переключателя `Alt+Tab` добавлена кнопка закрытия `×` (выше живой DWM-миниатюры окна).
- Можно удерживать `Alt` и закрывать ненужные программы кликом по `×` одну за другой — переключатель при этом не закрывается и не теряет состояние.
- Поддерживаются фильтрация вводом текста, выбор цифрами `1–9`, стрелками, `Delete` и средней кнопкой мыши.

### 4. Центрирование программ, музыкальная пилюля в правом углу и индикатор раскладки
- **`center_apps`** (`[bar]`) — удерживает островок программ (`apps`) строго по горизонтальному центру экрана независимо от ширины соседних виджетов (на узких экранах плавно смещает ряд, не допуская наложений).
- **`pill_in_corner`** (`[bar]`) — закрепляет пилюлю с музыкой, уведомлениями и домашней панелью (`pill`) в правом углу экрана. Меню «Пуск» (`Win`) и история буфера (`Win+V`) при этом всплывают над центром панели программ.
- **`keyboard_layout`** (`[bar]`, по умолчанию `true`) — показывает текущую раскладку активного окна (`RU` / `EN`) в островке часов и статуса (если в системе установлено 2 и более раскладок); клик по индикатору переключает язык, ширина фиксирована и не «дёргает» панель.
- **`cpu_chart` и `disk_label`** (`[bar]`, по умолчанию `false`) — компактные островки процессора (без мини-графика) и диска (без подписи «свободно»); полная панель с графиком по-прежнему открывается по клику.
- Все опции доступны как в `%LOCALAPPDATA%\Smooth\config.toml`, так и в графическом интерфейсе **Настройки → Панель**.

---

## Пример конфигурации панели

Файл настроек: `%LOCALAPPDATA%\Smooth\config.toml` (любое ошибочное поле безопасно откатывается на значение по умолчанию).

Пример раскладки: **слева от программ — состояние системы (`disk`, `memory`, `cpu`), по центру — программы (`apps`), справа от них — часы и быстрые настройки (`status`, `ai`), в правом углу — музыка/пилюля (`pill`)**:

```toml
[general]
alt_tab = true
replace_taskbar = true
win_key = true

[bar]
edge = "bottom"
order = [
    "disk",
    "memory",
    "cpu",
    "apps",
    "status",
    "ai",
    "pill",
]
center_apps = true
pill_in_corner = true
```

---

## Основные возможности Smooth

- **Островки панели:** приложения, часы и погода, ОЗУ, процессор, диски, сеть, лимиты ИИ (Claude, Codex, T3 Code и свои JSON/HTTPS-источники), активность GitHub, экранное время, обои, закреплённые иконки трея, кнопка «Свернуть всё».
- **Пилюля и домашняя панель:** плеер с визуализатором, таймер и режим фокуса, буфер обмена и drag-and-drop-хранилище (`stash`), скриншоты с аннотациями, список задач, уведомления, перехват одноразовых 2FA-кодов и календарь.
- **Живой предпросмотр окон:** наведение на иконку показывает живые миниатюры окон, которые можно перетаскивать между мониторами.
- **Надёжный возврат панели задач:** состояние штатной панели сохраняется в `taskbar.txt` до скрытия; отдельный процесс-сторож (`--watch`) вне дерева процессов автоматически возвращает панель Windows даже при аварийном завершении.
- **16 языков**, тёмная и светлая темы, адаптация акцента под обои, полная навигация с клавиатуры и поддержка UI Automation.

### Горячие клавиши

| Комбинация | Действие |
|---|---|
| `Win` / `Ctrl+Esc` | «Пуск» и поиск (приложения, файлы через Rust Search, калькулятор, команды `timer 10`, `yt`, `gh`, `wiki`, `maps`) |
| `Win+1`…`9` | Переключиться на приложение на панели (`+Shift` — новое окно) |
| `Win+E` / `Win+I` | WinRust Explorer / WinRust Settings (с откатом на штатные) |
| `Win+A` | Быстрые настройки (Wi-Fi, Bluetooth, звук, яркость, питание, трей) |
| `Win+N` | Уведомления в домашней панели |
| `Win+V` | История буфера обмена с картинками и поиском |
| `Win+Ctrl+V` | Микшер громкости по приложениям и выбор устройства вывода |
| `Win+B` | Фокус на значках трея |
| `Alt+Tab` | Живой переключатель окон (клик по `×` / `Del` / СКМ — закрыть, ввод — фильтр, `1–9` — переход) |

---

## Сборка и запуск

### Требования
- **ОС:** Windows 11 (x64)
- **Инструменты:** [Rust](https://rustup.rs) 1.90+, Visual Studio C++ Build Tools

### Команды сборки и проверки

```powershell
# Запуск всех модульных тестов workspace
cargo test --workspace

# Быстрая сборка для повседневной разработки (секунды, без LTO)
cargo build --profile fast --bin smooth

# Оптимизированная релизная сборка (~4 МБ, LTO + strip)
cargo build --release --bin smooth
```

Готовый бинарник окажется в `target\release\smooth.exe`.

### Запуск и установка

```powershell
# Безопасная проба рядом со штатной панелью Windows
.\target\release\smooth.exe --try

# Полный запуск
.\target\release\smooth.exe

# Копирование в %LOCALAPPDATA%\Programs\Smooth с ярлыком
.\target\release\smooth.exe --install

# Штатный выход и экстренное восстановление панели Windows
smooth.exe --quit
smooth.exe --restore
```

### Переключение локальных сборок (`Switch-Smooth.ps1`)

В корне репозитория находятся скрипты для безопасной замены `%LOCALAPPDATA%\Programs\Smooth\smooth.exe` с проверкой SHA-256 и автоматическим откатом при сбое запуска:

```powershell
# Установить сборку Custom (из out\smooth-custom.exe)
powershell -ExecutionPolicy Bypass -File .\Switch-Smooth.ps1 -Version Custom

# Вернуть предыдущую сборку Tools, сборку RustSearch или оригинал 0.6.0
powershell -ExecutionPolicy Bypass -File .\Switch-Smooth.ps1 -Version Tools
powershell -ExecutionPolicy Bypass -File .\Switch-Smooth.ps1 -Version Original
```

Также можно запустить [Apply-Smooth-Custom.cmd](Apply-Smooth-Custom.cmd) двойным кликом.

### Offscreen-рендеринг экранов для визуальной проверки

```powershell
.\target\release\smooth.exe --render bar bar.png ru
.\target\release\smooth.exe --render switcher switcher.png ru
.\target\release\smooth.exe --render settings-bar settings.png ru
```

---

## Структура репозитория

| Путь | Назначение |
|---|---|
| [`crates/motion`](crates/motion) | Пружинная физика, прерываемая в любой момент (без внешних зависимостей) |
| [`crates/shapes`](crates/shapes) | Цвета, палитры из обоев, геометрия `Rect` |
| [`crates/compose`](crates/compose) | Стекло, размытие, тени, Direct2D/DirectWrite и анимации на Windows Composition API |
| [`crates/core`](crates/core) | Чистая логика без Win32: `config`, `layout`, поиск, парсеры, локализация, лимиты ИИ |
| [`crates/platform`](crates/platform) | Win32/WinRT-адаптеры: окна, хук клавиш, звук, медиа, трей, панель задач, клиент `rust_search` |
| [`crates/shell`](crates/shell) | Главный цикл `App`, состояние, обработчики ввода, вьюхи и рендерер `--render` |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Подробное описание архитектуры, потоков данных и всех локальных модификаций |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Исходные архитектурные заметки авторов Smooth |
| [`Switch-Smooth.ps1`](Switch-Smooth.ps1) / [`Apply-Smooth-Custom.cmd`](Apply-Smooth-Custom.cmd) | Безопасное переключение версий бинарника с проверкой SHA-256 |
| [`Switch-Folders.ps1`](Switch-Folders.ps1) | Переключение ассоциаций папок между Windows Explorer и WinRust Explorer |

---

## Лицензия и благодарности

- Исходный проект: [fursonek/smooth](https://github.com/fursonek/smooth) — лицензия **GNU GPL v3.0** ([LICENSE](LICENSE)).
- Крейты `smooth-motion`, `smooth-shapes` и `smooth-compose` двойно лицензированы под MIT / Apache-2.0 (как в upstream).
- Протокол индексатора файлов: [HuhDept/WinRust](https://github.com/HuhDept/WinRust) v0.9.0.
- Данные о погоде: [Open-Meteo](https://open-meteo.com) (CC BY 4.0).

Smooth — независимый проект, не связанный с Microsoft.
