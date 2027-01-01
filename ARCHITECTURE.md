# Архитектура Smooth (WinRust & Custom Edition)

Документ описывает внутреннее устройство приложения: разбиение на крейты, модель рендеринга и композиции, поток событий, подсистемы безопасности и детали всех локальных модификаций поверх [fursonek/smooth](https://github.com/fursonek/smooth) v0.7.2 (коммит `ab01cff`).

Дополнительный контекст по исходным проектным решениям авторов Smooth см. в [docs/DESIGN.md](docs/DESIGN.md).

---

## 1. Ключевые архитектурные инварианты

1. **Панель задач Windows всегда восстанавливается.** Состояние штатной панели записывается в `taskbar.txt` до скрытия; отдельный сторожевой процесс (`--watch`) живёт вне дерева процессов основного приложения и возвращает панель при любом падении или принудительном завершении.
2. **Нулевая нагрузка в простое.** Главный поток спит в `GetMessageW` с таймером до ближайшего запланированного события. Покадрового цикла рендеринга нет; статистика системы опрашивается только когда соответствующие островки видны на экране.
3. **Плавность обеспечивает системный композитор.** Все анимации движения, масштаба, прозрачности и пружин исполняются в Windows Composition API на GPU с частотой обновления каждого монитора, независимо от загрузки UI-потока.
4. **Бизнес-логика отделена от Win32.** Решения по раскладке, конфигурации, поиску, датам, лимитам и локализации вынесены в `smooth-core`, не зависят от Windows API и покрыты модульными тестами.
5. **Никакого внедрения в чужие процессы.** Оболочка не инжектирует DLL, не патчит системные файлы и работает без прав администратора.

---

## 2. Карта крейтов и зависимостей

Workspace организован в 6 крейтов со строгими границами ответственности:

```mermaid
flowchart TD
    shell["smooth-shell<br/>(главный цикл, состояние, ввод, UI-вьюхи)"]
    compose["smooth-compose<br/>(Direct2D, DirectWrite, WinRT Composition, DWM thumbs)"]
    platform["smooth-platform<br/>(Win32/WinRT: окна, клавиши, трей, звук, Rust Search)"]
    core["smooth-core<br/>(чистая логика: config, layout, search, i18n, parsers)"]
    motion["smooth-motion<br/>(прерываемая пружинная физика)"]
    shapes["smooth-shapes<br/>(Rect, Color, Palette)"]

    shell --> compose
    shell --> platform
    shell --> core
    shell --> motion
    shell --> shapes

    compose --> motion
    compose --> shapes
    core --> shapes
    platform --> core
```

| Крейт | Зависимость от Win32 | Ответственность |
|---|---|---|
| `smooth-shapes` | Нет | Примитивы `Rect` (`cut_left`/`cut_right`/`cut_top`/`cut_bottom`/`inset`/`center`), `Color`, расчёт адаптивной палитры `Palette` по обоям. |
| `smooth-motion` | Нет | Модель затухающих пружин (`Motion`, `Spring`) с точным вычислением текущей позиции и скорости при прерывании анимации. |
| `smooth-compose` | WinRT Composition, Direct2D, DirectWrite, DWM | WARP-растеризация текста/векторов в `CompositionDrawingSurface`, стеклянные карточки (`Glass`), живые миниатюры окон (`Thumbs`), бегущая строка (`Marquee`), эквалайзер (`Wave`), линза увеличения иконок (`Lens`). |
| `smooth-core` | Нет | `Config` (TOML с полем-за-полем восстановлением, `[tools]` и миграцией опций `0.6.x → 0.7`), раскладка трёх зон ряда (`rows`, `grow`, `fit_apps`, `input_bounds`), движок нечёткого поиска (`search`), календари ICS, парсер 2FA-кодов, буфер/хранилище (`stash`), лимиты ИИ (`usage`), i18n (40 языков). |
| `smooth-platform` | Win32 / WinRT | Перечисление и управление окнами (`wins`), низкоуровневый хук клавиатуры (`keys`), управление штатной панелью (`taskbar`), перехват трея (`tray`), аудио (`audio`), медиасессии SMTC (`media`), сеть/VPN/hotspot (`net`, `vpn`, `hotspot`), питание/яркость (`power`), GPU (`gpu`), OCR (`ocr`), раскладка клавиатуры (`keyboard`), уведомления (`notify`), поиск файлов (`files` + `files/everything.rs` + `files/rust_search.rs`). |
| `smooth-shell` | Win32 / WinRT | Точка входа (`main.rs`), цикл событий `App` (`app.rs`), действия (`acts.rs`), обработка мыши/клавиатуры (`input.rs`), координация экранов (`overlay.rs`), раскладка островков (`layout.rs`), фоновые задачи (`jobs.rs`), декларативный UI (`ui.rs`, `surface.rs`, `views/*`), UI Automation (`uia.rs`), offscreen-рендерер (`render.rs`). |

---

## 3. Главный цикл, многопоточность и очереди сообщений

Приложение использует **однопоточную модель владения состоянием** (`App` + `State`) без мьютексов на UI-данных:

```mermaid
flowchart LR
    WndProc["Win32 WndProc<br/>(win.rs)"] -->|"Ev → thread_local QUEUE"| MainLoop
    Workers["Фоновые потоки<br/>(keys, media, audio, net,<br/>notify, stats, tray, loader, rs-*)"] -->|"Msg → mpsc + PostMessageW"| MainLoop
    Timers["Таймеры App::timers<br/>(Tick::*)"] --> MainLoop

    subgraph MainLoop["App::main_loop (app.rs)"]
        direction TB
        Wait["GetMessageW (сон до события/таймера)"]
        Drain["Обработка Ev, Msg и истёкших Tick"]
        Dirty["Накопление битовой маски self.dirty (topic::*)"]
        Settle["settle() → aside() → Overlay::refresh()"]
        Wait --> Drain --> Dirty --> Settle --> Wait
    end

    Settle -->|"Перерисовка только затронутых Surface"| Compositor["Windows Compositor (GPU)"]
    Settle -->|"Обновление дерева доступности"| UIA["UI Automation (uia.rs)"]
```

- **Отсутствие реентрантности:** `win::proc` никогда не вызывает методы `App` напрямую — она лишь складывает события `Ev` в `QUEUE` и будит `GetMessageW` через `PostThreadMessageW(WM_NULL)`.
- **Фоновые сервисы (`app::Services`):**
  - долгоживущие потоки: `audio`, `media`, `net`, `notify`, `power` (яркость и схемы питания), `stats`, `clips`, `loader` (асинхронная загрузка иконок), `keys` (`WH_KEYBOARD_LL` с `THREAD_PRIORITY_TIME_CRITICAL`), `taskbar`, `tray`;
  - потоки поиска Rust Search: лениво создаваемый пул по одному постоянному worker-потоку `rs-<drive>` на каждый фиксированный диск (`sync_channel(1)`), чтобы зависший диск не плодил потоки и не тормозил интерфейс.
- **Тематическая инвалидация (`views::topic`):** каждое изменение выставляет соответствующие биты (`APPS`, `CLOCK`, `MEDIA`, `STATS`, `VIEW`, `EDIT`, `PILL` и т. д.). Перерисовываются только те `Surface`, чьи темы пересекаются с `dirty`.

---

## 4. Модель окна, рендеринга и композиции

### 4.1. Два окна на каждый монитор (`Overlay` в `overlay.rs`, `win.rs`)

На каждый активный монитор создаётся пара `WS_POPUP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` окон с атрибутами `NonRudeHWND` и `DWMWA_EXCLUDED_FROM_PEEK`:

1. **`show`** (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_LAYERED`) — держит дерево WinRT `DesktopWindowTarget` и пропускает все клики сквозь себя.
2. **`input`** — невидимое окно, принимающее ввод мыши и клавиатуры. Через `SetWindowRgn` его интерактивная область (`Overlay::mask`) вырезается строго по прямоугольникам/скруглениям видимых островков и открытых панелей, а само окно позиционируется по их охватывающему `input_bounds`. На `WM_MOUSEACTIVATE` всегда возвращает `MA_NOACTIVATE`.

Такая пара позволяет плавно «выращивать» любой островок в большую панель без изменения размеров видимого окна и не мешает детекторам полноэкранных приложений.

### 4.2. Стеклянный контейнер (`Glass` в `compose/glass.rs`)

Каждый островок или панель — это `Surface` с `Glass`. Все слои стекла (backdrop-размытие, градиентный `tint`, обводка `rim`, тень и контейнер контента) связаны выражениями композитора с **одним `CompositionPropertySet`** из 5 чисел: `(x, y, w, h, radius)`. Пружинные анимации двигают эти 5 параметров, поэтому все слои карточки всегда синхронны.

Поддерживаются три режима фона (`Look::glass`): `Live` (HostBackdropBrush), `Wallpaper` (заранее размытые обои) и `Solid`.

### 4.3. Немедленный проход отрисовки (`ui.rs` + `surface.rs`)

В Smooth нет отдельного дерева виджетов. Каждая вьюха — чистая функция `fn draw(ui: &mut Ui)`, которая одновременно:
- рисует графику в Direct2D (через WARP-устройство для экономии памяти GPU-драйвера);
- заполняет структуру `Out`:
  - `spots: Vec<Spot>` — кликабельные области с `Rect`, основным действием `act`, альтернативным `alt` (ПКМ), ролью для UIA и радиусом подсветки;
  - `sprites: Vec<Sprite>` — иконки и индикаторы окон, вынесенные в отдельный слой `above` для плавного переезда и увеличения под курсором (`Lens`);
  - `thumbs: Vec<(isize, Rect)>` — координаты живых DWM-миниатюр окон (размещаются поверх контента);
  - `ring`, `wave`, `marquee`, `caret`, `body` (прокручиваемая область, растеризуемая полосами по 480 DIP).

**Hit-testing (`Page::hit`):** поиск элемента под курсором идёт в обратном порядке (`spots.iter().rposition(...)`), поэтому элементы, объявленные позже, лежат выше и перехватывают клики у подложки (это используется, например, для кнопок закрытия `×` поверх карточек окон).

---

## 5. Трёхзонная раскладка панели задач и миграция с 0.6.x

Начиная с базы `0.7.2`, раскладка панели встроена в `crates/core/src/layout.rs` (`rows([&left, &middle, &right], ...)`) и `crates/shell/src/layout.rs` (`islands()`):
- Островки распределяются между тремя зонами: `bar.left`, `bar.order` (центр) и `bar.right`.
- Типичная конфигурация форка: `order = ["disk", "memory", "cpu", "apps", "status", "ai"]`, `right = ["pill"]`, `bar.meters = "compact"`, `search.start_at = "button"` (при этом меню «Пуск» открывается над кнопкой в центре, а пилюля с музыкой и уведомлениями закреплена в правом углу).
- В `Config::parse()` (`crates/core/src/config.rs`) сохранена прозрачная миграция ключей `0.6.x` (`pill_in_corner`, `cpu_chart`, `disk_label`, `keyboard_layout`) в нативные поля `0.7` (`bar.right`, `bar.meters`, `search.start_at`, `status.keyboard`), если новые поля ещё не заданы явно.

---

## 6. Переключатель `Alt+Tab` и закрытие окон

Начиная с `0.7.2`, кнопка закрытия `×` на карточках `Alt+Tab`, закрытие по `Delete` / `Ctrl+W` / средней кнопке мыши и надёжная активация выбранного окна входят в штатную реализацию `crates/shell/src/views/switcher.rs`, `input.rs` и `acts.rs`.

---

## 7. Интеграция Rust Search и WinRust

### 7.1. Клиент Rust Search (`crates/platform/src/files/rust_search.rs`)

```mermaid
sequenceDiagram
    participant Start as Start UI (input.rs / search.rs)
    participant Jobs as jobs::files (turn counter)
    participant RS as rust_search::search()
    participant Pipe as \\.\pipe\rs-search-<drive> (rs.exe)
    participant WS as Windows Search (fallback)

    Start->>Jobs: запрос (len >= 2, debounce)
    opt search.everything == true
        Jobs->>Jobs: попытка Everything
    end
    Jobs->>RS: search(query, MAX=8)
    RS->>RS: Загрузка %APPDATA%\WinRust\search-exclude.txt + дефолты
    RS->>RS: Санитизация запроса (<= 4 KiB, без \n/\0/control)
    par Для каждого фиксированного диска (C, D, E...)
        RS->>Pipe: try_send в worker rs-<drive>
        Pipe-->>RS: Проверка SID владельца (SYSTEM / Admins)
        Pipe-->>RS: Список путей (до 1 MiB, таймаут 800 ms)
    end
    alt Ответил хотя бы один индексатор
        RS->>RS: usable() фильтрация + ranked() сортировка
        RS-->>Jobs: Some(Vec<Hit>)
        Jobs-->>Start: Msg::Files (если turn актуален)
    else Индексаторы недоступны
        RS-->>Jobs: None
        Jobs->>WS: os::files::search(query, MAX)
        WS-->>Start: Msg::Files
    end
```

Ключевые меры безопасности и устойчивости в `rust_search.rs`:
- **Граница доверия (`service_owned`):** через `GetSecurityInfo` проверяется владелец дескриптора канала (`WinLocalSystemSid` или `WinBuiltinAdministratorsSid`), что исключает перехват имени канала обычным процессом (pipe squatting).
- **Защита протокола (`request` / `usable`):** в запросе запрещены управляющие символы; в ответах отбрасываются чужие диски, UNC-пути, `..`, ADS-потоки (`:`) и служебные сообщения пагинации; правила исключений перепроверяются на клиенте даже если они не уместились в 4 KiB запроса.
- **Слияние с результатами Smooth (`crates/shell/src/search.rs`):** `sort()` сохраняет порядок индекса среди файлов и гарантирует, что минимум 2 файла попадают в видимые строки `start::ROWS` при широких запросах, не теряясь после фонового `search::refresh()`.

### 7.2. Автоинтеграция WinRust поверх `[tools]` и меню панели
- **`crates/shell/src/acts.rs`:**
  - `effective_tool(tools, t)` использует явно выбранную программу из `[tools]` (`Настройки → Основные → Программы`), а если слот пуст — автоматически подхватывает установленные `C:\Program Files\winrust-files\rs-files.exe` (`Tool::Files`) и `C:\Program Files\rust-settings\rust-settings.exe` (`Tool::Settings`).
  - `launch()` и `winrust_settings_arg()` направляют в **WinRust Settings** только те URI, для которых в WinRust есть родные страницы (`ms-settings:`, `display`, `nightlight`, `sound`, `apps-volume`, `powersleep`, `batterysaver`, `storagesense`, `network*`, `bluetooth`, `appsfeatures`, `defaultapps`, `windowsupdate`, `personalization-*`, `windowsdefender:`, `about`), а чисто системные страницы Windows (`privacy-notifications`, `yourinfo`, `regionlanguage`, `printers`, `easeofaccess` и др.) пропускают в штатные «Параметры Windows».
  - `Act::Reveal` и `shell:`-папки также используют `effective_tool(Tool::Files)`.
  - `Act::WindowsSettings` позволяет открыть штатные «Параметры Windows» напрямую в обход `launch()` (привязано на ПКМ по шестерёнке в «Пуске»).
- **`crates/shell/src/views/start.rs`:** шестерёнка в нижней панели «Пуска» показывает `WinRust Settings` и открывает его по ЛКМ, а по ПКМ — штатные «Параметры Windows» (на ПК без WinRust остаётся стандартной кнопкой).
- **`crates/shell/src/views/menu.rs`:** пункты *WinRust Explorer*, *WinRust Settings*, *WinRust Shortcuts*, *Krokiet* и *Argus* в меню панели фильтруются по `Path::is_file()`, поэтому на ПК без этих программ меню остаётся чистым.
- **`crates/core/src/release.rs`:** `REPO` указывает на `DudorovDanila/smooth-winrust`.

---

## 8. Хранилище данных, процессы и развёртывание

### Данные пользователя (`%LOCALAPPDATA%\Smooth` или `SMOOTH_HOME`)
Все файлы записываются атомарно (`store::write_atomic` — запись во временный файл рядом и замена):

| Файл | Назначение |
|---|---|
| `config.toml` | Настройки Smooth (некорректный TOML сохраняется в `config.broken.toml`, неверные ключи откатываются точечно). |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | Задачи, события, буфер/хранилище, экранное время. |
| `stash/` | Сохранённые изображения и скриншоты буфера. |
| `taskbar.txt` | Снимок состояния штатной панели задач (существует, пока панель скрыта). |
| `update.json`, `timer.json`, `claude.json`, `crash.txt` | Состояние обновлений, перенос таймера, кэш лимитов Claude Code, дамп паники. |
| `folder-associations-before.json` | Бэкап ассоциаций `Directory`/`Drive` для `Switch-Folders.ps1`. |

### Механизм сторожа и IPC (`guard.rs`, `win.rs`)
- При обычном запуске `smooth.exe` порождает промежуточный процесс `--guard <pid>`, который немедленно запускает `--watch <pid>` и завершается. Таким образом `--watch` не входит в дерево процессов основного окна и переживает «Завершить дерево процессов».
- Одноэкземплярность и команды `--quit` / повторный запуск работают через скрытое окно `SmoothShellHost` (заголовок = путь к `data_dir()`) и зарегистрированное сообщение `SmoothShellCall`.

### Инструменты развёртывания
- `Switch-Smooth.ps1` (совместим с PowerShell 5.1 и 7+) проверяет SHA-256 установленного и целевого бинарников, штатно останавливает панель (`--quit`), атомарно подменяет `smooth.exe` с сохранением оригинала `smooth-0.6.0.original.bak`, запускает новую версию и проверяет старт обоих процессов (панели и `--watch`), автоматически откатываясь при любой ошибке.
- `Switch-Folders.ps1` управляет ассоциациями `HKCU\Software\Classes\{Directory,Drive}\shell\open` с транзакционным откатом и `SHChangeNotify`.

---

## 9. Тестирование и верификация

- **Юнит-тесты:** `cargo test --workspace` покрывает чистую логику (`smooth-core`, `smooth-motion`, `smooth-shapes`), конечный автомат клавиатуры и протокол `rust_search` (`smooth-platform`), композитор (`smooth-compose`) и раскладку/переключатель/оверлей (`smooth-shell`, включая offscreen Direct2D-тесты).
- **Интеграционный live-тест Rust Search:** `cargo test -p smooth-shell live_rust_search -- --ignored` (при запущенных `rs.exe` и заданной переменной `SMOOTH_RS_TARGETS`).
- **Визуальная регрессия:** `smooth --render <view> <out.png> [ru|en] [light]` рендерит любую вьюху (`bar`, `switcher`, `home`, `start`, `settings-bar`, `quick` и др.) без создания системных окон и без изменения реального рабочего стола.
