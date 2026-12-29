# Архитектура Smooth (WinRust & Custom Edition)

Документ описывает внутреннее устройство приложения: разбиение на крейты, модель рендеринга и композиции, поток событий, подсистемы безопасности и детали всех локальных модификаций поверх [fursonek/smooth](https://github.com/fursonek/smooth) v0.6.0.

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
| `smooth-core` | Нет | `Config` (TOML с полем-за-полем восстановлением), раскладка ряда (`row`, `row_anchored`, `grow`, `fit_apps`, `input_bounds`), движок нечёткого поиска (`search`), календари ICS, парсер 2FA-кодов, буфер/хранилище (`stash`), лимиты ИИ (`usage`), i18n (16 языков). |
| `smooth-platform` | Win32 / WinRT | Перечисление и управление окнами (`wins`), низкоуровневый хук клавиатуры (`keys`), управление штатной панелью (`taskbar`), перехват трея (`tray`), аудио (`audio`), медиасессии SMTC (`media`), сеть (`net`), питание/яркость (`power`), уведомления (`notify`), поиск файлов (`files` + `files/rust_search.rs`). |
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

## 5. Раскладка панели задач и режимы `center_apps` / `pill_in_corner`

Логика раскладки разделена между `crates/core/src/layout.rs` (чистая геометрия), `crates/shell/src/layout.rs` (компоновка островков монитора) и `crates/shell/src/overlay.rs` / `app.rs` (привязка всплывающих панелей).

```mermaid
flowchart LR
    subgraph Screen["Ширина монитора (например, 2560 DIP)"]
        direction LR
        subgraph CenterCluster["Центральный ряд (якорь = Island::Apps в x = W/2)"]
            Sys["disk · memory · cpu"]
            Apps["apps (по центру)"]
            Clock["status (часы + настройки) · ai"]
            Sys --- Apps --- Clock
        end
        Spacer["свободное пространство"]
        Corner["правый угол: pill (музыка/уведомления) [· show-desktop]"]
        CenterCluster ~~~ Spacer ~~~ Corner
    end
```

### Пошаговый алгоритм `layout::islands()`
1. **Замер и бюджет места для приложений:** измеряются все островки из `cfg.bar.order` (кроме `Apps` и пустого `Tray`). Если на экране тесно, `fit_apps()` определяет число слотов, а нефиксированные виджеты (`!Island::fixed()`) вытесняются начиная с наиболее удалённых от центрального якоря (`Apps` при `center_apps = true`, иначе `Pill`). `Apps`, `Status` и `Pill` остаются всегда.
2. **Выделение угловых островков (`corners`):**
   - `Island::ShowDesktop` (если стоит в конце `order`) закрепляется у правого края `ctx.w - MARGIN`.
   - При `cfg.bar.pill_in_corner == true` островок `Island::Pill` извлекается из центрального ряда и размещается в правом углу (`ctx.w - MARGIN - pill_w`, либо левее `ShowDesktop` с зазором `GAP`).
3. **Размещение основного ряда:**
   - При `center_apps == true` вызывается `smooth_core::layout::row_anchored(&items, Island::Apps, ctx.w, GAP, MARGIN, right_edge)`:
     - вычисляет ширину левой группы (`before_w`) и правой группы (`after_w`);
     - ставит `Apps` в `((width - apps_w) / 2.0).round()`, зажимая в `[MARGIN + before_w, right_edge - after_w - apps_w]`;
     - если ряд целиком не помещается в `MARGIN..right_edge`, угловые островки возвращаются в общий ряд и применяется стандартный `row()`.
4. **Раскрытие панелей (`grown` и `grows_from`):**
   - Если раскрывается угловой островок (`Island::Pill`), он якорится к правому краю `ctx.w - MARGIN` и растёт влево/вверх, сдвигая или временно убирая только пересекающиеся островки.
   - Если раскрывается островок основного ряда (например, `Island::Status` → Quick Settings), `hold` рассчитывается относительно `Apps`: элементы справа от `Apps` растут вправо (`hold = 0.0`), поэтому панель программ в центре не сдвигается.
   - В `overlay::grows_from()` при `pill_in_corner == true` панели `What::Start` и `What::Clips` переходят в плавающий режим (`None`), а `App::open()` привязывает их к кнопке «Пуск» / островку `Island::Apps` в центре экрана вместо правого угла.
   - В `Overlay::to_the_edge()` угловой `Island::Pill` получает расширенную зону клика вплоть до правого и нижнего края экрана (аналогично `ShowDesktop`).

---

## 6. Переключатель `Alt+Tab` с закрытием окон

Цепочка обработки:

1. **Хук клавиатуры (`crates/platform/src/keys.rs`):**
   - Поток `WH_KEYBOARD_LL` прогоняет события через чистый конечный автомат `Machine` (полностью покрытый unit-тестами).
   - `Alt+Tab` выставляет атомик `keys::SWITCHING = true` и отправляет `Key::Switch(back)`.
   - Пока `SWITCHING == true` и `Alt` удерживается, нажатия клавиш идут в `Key::SwitchKey(vk)` (стрелки, `Del`, `Esc`, `1–9`, ввод фильтра), а отпускание `Alt` шлёт `Key::SwitchDone` и маскирует «одиночный Alt» (`mask_key()`), чтобы не активировать меню целевого приложения.
2. **Отрисовка карточек (`crates/shell/src/views/switcher.rs`):**
   - `grid()` и `cell()` вычисляют оптимальную сетку карточек и центрируют неполную последнюю строку.
   - Для каждой карточки в `Out::spots` сначала регистрируется фон карточки (`Act::Window(hwnd)`, `glow = None`), затем в заголовке (`y + 4..28`, строго выше миниатюры `shot`, начинающейся с `y + 30`) регистрируется кнопка закрытия `×` (`Act::CloseWindow(hwnd)`, радиус подсветки `12.0` концентричен с радиусом карточки `16.0`).
   - Так как `Page::hit` ищет с конца списка `spots`, клик по `×` гарантированно попадает в `Act::CloseWindow`, а DWM-миниатюра `thumbs` никогда его не перекрывает.
3. **Клик по `×` при зажатом `Alt` (`crates/shell/src/input.rs`, `acts.rs`):**
   - `input`-окно отвечает `MA_NOACTIVATE`, поэтому клик не ворует фокус и не закрывает `What::Switcher` (плюс `in_the_middle(&What::Switcher) == true`).
   - Наведение на `Act::Window(w) | Act::CloseWindow(w)` подсвечивает рамкой соответствующую карточку (после сдвига курсора более чем на 4 px от начальной точки `switch_cursor`).
   - `Act::CloseWindow(h)` вызывает `wins::close(h)`, удаляет `hwnd` из `st.wins`, `st.switch` и `switch_all`, корректирует `st.selected` и перерисовывает сетку, оставляя `Alt+Tab` открытым.
   - Навигация стрелками вверх/вниз (`go_switcher`) фильтрует `spots` только по `Act::Window(_)`, сохраняя соответствие 1-к-1 с `st.switch`.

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

    Start->>Jobs: запрос (len >= 2, debounce 120 ms)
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
- **Защита протокола (`request` / `usable`):** в запросе запрещены управляющие символы (нельзя внедрить лишние строки исключений или служебные команды); в ответах отбрасываются чужие диски, UNC-пути, `..`, ADS-потоки (`:`) и служебные сообщения пагинации; правила исключений перепроверяются на клиенте даже если они не уместились в 4 KiB запроса.
- **Слияние с результатами Smooth (`crates/shell/src/search.rs`):** файлы от Rust Search получают скоринг с учётом приоритета приложений/команд и не пропадают при фоновом обновлении списка установленных программ (`search::refresh`).

### 7.2. Хоткеи, меню WinRust и индикатор раскладки клавиатуры
- `crates/platform/src/keys.rs`: перехват `Win+E` (`0x45`) и `Win+I` (`0x49`) в `Key::Native`, а также пассивное обнаружение аккордов смены раскладки (`Alt+Shift`, `Ctrl+Shift`, `Win+Space`, IME-клавиши) через `Key::Layout` без перехвата самих клавиш.
- `crates/platform/src/util.rs`: `keyboard_layout_hkl()` без аллокаций читает активный `HKL` целевого окна (учитывая `ApplicationFrameWindow` → `CoreWindow` и `GetGUIThreadInfo`), `keyboard_layout_info()` форматирует короткий код (`RU`/`EN`) и локализованное имя только при фактической смене `HKL`, а `switch_keyboard_layout()` переключает раскладку через `WM_INPUTLANGCHANGEREQUEST` (или `ActivateKeyboardLayout` для собственного окна Smooth).
- `crates/shell/src/views/bar.rs` + `views/mod.rs`: отдельный бит `topic::LAYOUT` перерисовывает только `Island::Status` при смене языка; ширина кнопки фиксирована по `max("RU", "EN")`, поэтому панель не смещается.
- `crates/shell/src/input.rs`: `App::native()` проверяет наличие `C:\Program Files\winrust-files\rs-files.exe` / `C:\Program Files\rust-settings\rust-settings.exe` и открывает их, либо откатывается на `explorer.exe` / `ms-settings:`.
- `crates/shell/src/views/menu.rs`: добавлены пункты быстрого запуска инструментов WinRust, Krokiet и Argus в контекстное меню панели.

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
