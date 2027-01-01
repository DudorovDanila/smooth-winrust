<p align="center"><img src="docs/images/banner.webp" width="100%" alt="Панель Smooth поверх обоев: стекло подстраивается под их цвета, пилюля показывает музыку, уведомления и громкость"></p>
<h1 align="center">Smooth (WinRust Edition)</h1>
<p align="center">Нативная оболочка для Windows 11 на Rust на базе Smooth 0.7.2 с прямой интеграцией Rust Search, WinRust Explorer и WinRust Settings.</p>
<p align="center"><a href="https://github.com/DudorovDanila/smooth-winrust/actions/workflows/ci.yml"><img src="https://github.com/DudorovDanila/smooth-winrust/actions/workflows/ci.yml/badge.svg" alt="CI"></a></p>
<p align="center"><a href="https://github.com/DudorovDanila/smooth-winrust/releases/latest">Релизы</a> · <a href="ARCHITECTURE.md">Архитектура</a> · <a href="docs/DESIGN.md">Upstream Design</a> · <a href="CHANGELOG.md">История изменений</a> · <a href="LICENSE">GPL-3.0</a></p>

![Тёмная тема Smooth: быстрые настройки, домашняя панель и Пуск над панелью](docs/images/dark.jpg)

Репозиторий представляет собой форк [fursonek/smooth](https://github.com/fursonek/smooth) на базе **`v0.7.2`** (коммит `ab01cff`), дополненный интеграцией с [WinRust](https://github.com/Lemxy/WinRust) (Rust Search, WinRust Explorer, WinRust Settings, условные пункты утилит в меню панели), автомиграцией настроек с `0.6.x` и встроенным автообновлением из `DudorovDanila/smooth-winrust`.

Smooth полностью заменяет штатную панель задач Windows 11, меню «Пуск», переключатель `Alt+Tab` и быстрые настройки одним нативным исполняемым файлом (~4 МБ, со статически слинкованным CRT — запускается на чистой Windows без установки VC++ Redistributable).

> **Безопасный запуск:** `smooth.exe --try` запускает панель рядом со штатной панелью задач Windows, не скрывая её и не перехватывая клавиши.

---

## Что добавлено поверх оригинального Smooth 0.7.2

### 1. Поиск файлов через Rust Search (WinRust)
- В «Пуске» (`Win` + ввод от 2 символов) Smooth напрямую опрашивает локальные индексы **WinRust** через именованные каналы `\\.\pipe\rs-search-<диск>` (`crates/platform/src/files/rust_search.rs`).
- Проверяет владельца канала (`SYSTEM` или `Administrators`), учитывает правила исключений из `%APPDATA%\WinRust\search-exclude.txt`, валидирует пути и сохраняет ранжирование индекса (гарантируя, что в широких запросах минимум 2 файла остаются в видимых строках «Пуска»).
- Не сканирует диски повторно и не запускает дочерние процессы `rs.exe`; если Rust Search недоступен, автоматически откатывается на Windows Search (и мирно сосуществует со штатной опцией Everything в *Настройки → Поиск*).

### 2. Интеграция экосистемы WinRust поверх штатного `[tools]`
- **WinRust Explorer** (`C:\Program Files\winrust-files\rs-files.exe`) автоматически используется для `Win+E`, папок и дисков в виджетах/«Пуске» и действия «Показать в папке» — без ручной настройки, если установлен (при отсутствии откатывается на `explorer.exe`; явный выбор в *Настройки → Основные → Программы* имеет приоритет).
- **WinRust Settings** (`C:\Program Files\rust-settings\rust-settings.exe`) автоматически открывается по `Win+I`, клику на шестерёнку в «Пуске» и по всем поддерживаемым переходам настроек (*Диски → Освободить место*, *Обои → Персонализация*, *Сеть / Wi-Fi / VPN / Точка доступа*, *Bluetooth / Режим в самолёте*, *Питание / Экономия заряда*, *Дисплей / Ночной свет*, *Звук / Громкость приложений*, *Приложения*, *Приложения по умолчанию*, *Центр обновления Windows*, *Безопасность Windows*, *О системе*).
  - **ПКМ по шестерёнке в «Пуске»** и разделы, которых нет в WinRust (разрешения уведомлений/геолокации, учётная запись, языки, принтеры, специальные возможности), автоматически открывают стандартные «Параметры Windows».
  - На ПК без WinRust всё автоматически работает через штатные программы Windows.
- **Контекстное меню панели (ПКМ):** пункты быстрого запуска **WinRust Explorer**, **WinRust Settings**, **WinRust Shortcuts**, **Krokiet** и **Argus** показываются только для тех программ, которые реально установлены на компьютере.
- Включён безопасный скрипт [Switch-Folders.ps1](Switch-Folders.ps1) для переключения ассоциаций папок и дисков в `HKCU` с резервной копией и откатом.

### 3. Встроенные возможности базы Smooth 0.7.2 + миграция с 0.6.x
Все UI-улучшения из `0.6.1–0.6.3` теперь реализованы нативно в ядре Smooth 0.7.2 (и при обновлении с `0.6.x` автоматически переносятся в новые ключи `config.toml`):
- **Трёхзонная панель** (`left`, `order`, `right`) — программы по центру, состояние системы слева, часы справа, пилюля музыки/уведомлений в правом углу (`right = ["pill"]`, `search.start_at = "button"`).
- **Компактные островки мониторинга** (`bar.meters = "compact"`) — диск без слова «свободно», процессор без мини-графика, плюс новый островок **GPU** (нагрузка, VRAM, температура).
- **Индикатор раскладки клавиатуры** (`status.keyboard = "auto"`) — клик показывает список раскладок, колёсико переключает.
- **Закрытие окон крестиком `×` в `Alt+Tab`** (а также `Ctrl+W`, `Delete`, средняя кнопка мыши).
- **Папки в «Пуске», меню `Win+X`, OCR текста со скриншотов, QR-коды для ссылок, вертикальная панель, 160+ исправлений стабильности 0.7.2.**

### 4. Автообновление из форка
- Встроенный обновлятор Smooth ([release.rs](crates/core/src/release.rs)) настроен на `DudorovDanila/smooth-winrust`: проверяет свежие релизы на GitHub, сверяет `SHA-256` и обновляет `smooth.exe` в один клик (*ПКМ по панели → Настройки → О программе → Проверить обновления*).

---

## Пример конфигурации панели

Файл настроек: `%LOCALAPPDATA%\Smooth\config.toml` (любое ошибочное поле безопасно откатывается на значение по умолчанию).

```toml
[bar]
edge = "bottom"
order = ["disk", "memory", "cpu", "apps", "status", "ai"]
left = []
right = ["pill"]
meters = "compact"
hide = "always"

[status]
keyboard = "auto"

[search]
files = true
start_at = "button"
```

---

## Сборка и установка

### Требования
- Windows 10/11 (x64)
- Rust toolchain ≥ 1.90 (`msvc`, `rustfmt`, `clippy`)

### Сборка из исходников

```powershell
cargo fmt --all --check
$env:RUSTFLAGS = "-Dwarnings -Ctarget-feature=+crt-static"
cargo clippy --workspace --all-targets --locked
Remove-Item Env:RUSTFLAGS
cargo test --workspace --locked
cargo build --release --locked -p smooth-shell
```

Готовый бинарник: `target\release\smooth.exe`.

### Безопасное переключение версий (`Switch-Smooth.ps1`)
Скрипт [Switch-Smooth.ps1](Switch-Smooth.ps1) (совместим с PowerShell 5.1 и 7+) проверяет `SHA-256`, штатно останавливает панель (`--quit`), атомарно заменяет `%LOCALAPPDATA%\Programs\Smooth\smooth.exe` и откатывается при любой ошибке:

```powershell
# Быстрая установка актуальной локальной сборки
.\Apply-Smooth-Custom.cmd

# Или вручную через PowerShell
.\Switch-Smooth.ps1 -Version Custom
.\Switch-Smooth.ps1 -Version Original
```

---

## Тестирование и отладка

```powershell
# Все модульные и offscreen-тесты
cargo test --workspace --locked

# Live-проверка Rust Search против работающих индексов rs.exe
$env:SMOOTH_RS_TARGETS = "C:\path\to\file.txt"
cargo test -p smooth-shell live_rust_search -- --ignored --nocapture

# Безопасный пробный запуск рядом со штатной панелью
.\target\release\smooth.exe --try

# Рендер отдельной вьюхи в PNG без запуска оболочки
.\target\release\smooth.exe --render bar bar.png ru
.\target\release\smooth.exe --render switcher switcher.png ru
```

## Лицензия
Проект распространяется под лицензией **GPL-3.0-only** ([LICENSE](LICENSE)), как и оригинальный [fursonek/smooth](https://github.com/fursonek/smooth).
