# Платформенный слой

Всё, что зависит от операционной системы, изолировано в крейтах `desktop-kents-platform` (трейт `DesktopPlatform`, трей, адаптеры) и `desktop-kents-renderer`/`app` (окно, поверхность, цикл событий). Ядро, движок, UI, правила паков и хранилище от ОС не зависят.

## 1. Трейт `DesktopPlatform`

```rust
pub trait DesktopPlatform {
    fn name(&self) -> &'static str;
    fn monitors(&self) -> Vec<MonitorInfo>;
    fn cursor_position(&self) -> Option<Vec2>;      // физические пиксели, виртуальный экран
    fn mouse_buttons(&self) -> MouseButtons;        // глобальное состояние ЛКМ/ПКМ
    fn prepare_overlay_window(&self, window: &Window) -> Result<(), PlatformError>;
    fn set_click_through(&self, window: &Window, click_through: bool) -> Result<(), PlatformError>;
    fn autostart_enabled(&self) -> Result<bool, PlatformError>;
    fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError>;
}
```

- `MonitorInfo { name, work_area: WorkArea, scale_factor: f64, primary: bool }` — рабочая область монитора (без панели задач) в физических пикселях виртуального экрана.
- `MouseButtons { left, right }` — опрашиваемые глобально кнопки (не зависят от фокуса окна).
- Реализации: `windows::WindowsPlatform` (полная, Windows), `mock::MockPlatform` (детерминированная, для тестов), `fallback::FallbackPlatform` (не-Windows заглушка). `current_platform()` выбирает адаптер по целевой платформе.

## 2. Система координат и геометрия мира

- **Мировые координаты — физические пиксели виртуального экрана.** Начало `(0, 0)` — левый верхний угол основного (primary) монитора. Мониторы левее/выше дают отрицательные координаты.
- `monitors()` возвращает рабочие области (`rcWork` на Windows). `geometry_from_monitors(monitors, world_scale)` строит `WorldGeometry`: объединённые границы `bounds()` (объединение рабочих областей), список мониторов, `world_scale`, `floor_margin = 6.0` базовых px.
- Оверлейное окно занимает прямоугольник `bounds()`: позиция — `(bounds.x, bounds.y)`, размер — `(bounds.w, bounds.h)` в физических пикселях. Рендерер переводит мировые координаты в локальные координаты окна вычитанием `bounds.origin` (`Renderer::set_view`).
- **Пол (floor).** Персонажи и предметы привязаны нижним центром к полу своего монитора: `floor_y_at(x) = work_area.bottom - floor_margin × world_scale`. Монитор выбирается по `x` (или ближайший, если `x` вне рабочих областей). На мониторах разной высоты полы разные — персонаж, идущий через границу мониторов, «переступает» на другой уровень пола.
- **Виртуальная корзина** стоит на полу самого правого монитора: отступ 14 базовых px от правого края рабочей области, размер `TRASH_BIN_SIZE_BASE = 56` базовых px (`WorldGeometry::trash_rect`).
- `clamp_x` удерживает спрайт в объединённых границах; `clamp_x_to_monitor` — в пределах конкретного монитора.
- **Масштаб.** `dpi_level = clamp(round(scale_factor основного монитора), 1, 3)`; `world_scale = character_scale × dpi_level`; `character_scale ∈ {1, 2, 3}`. Базовые пиксели пака умножаются на `world_scale` (`WorldGeometry::px`). Значения по умолчанию для новой установки: 3.0 при DPI-уровне 1 (спрайт 132×132 px), 2.0 при DPI-уровне 2 (176×176 px) и 2.0 при DPI-уровне 3 (264×264 px) — см. `GameSettings::with_dpi` и `default_character_scale_for_dpi_level`. Настройки схемы v1 с прежними значениями по умолчанию автоматически переводятся на новые при загрузке (`GameSettings::migrated`), явно выбранный масштаб сохраняется. UI масштабируется отдельно: `ui_scale = UI_DENSITY_BY_DPI[dpi_level] × GameSettings::ui_scale`, где плотность `[1.5, 2.5, 3.5]` для DPI-уровней 1/2/3, а пользовательский множитель `ui_scale ∈ {1.0, 1.5, 2.0}` (пресеты «1x»/«1.5x»/«2x» в настройках). При 100 % DPI и 1x основной текст (10 базовых единиц) рисуется в 15 px, заголовки (16 базовых единиц) — в 24 px; при 2x — 30 и 48 px, и так же растут все панели, меню, настройки, подсказки и тосты.
- **Release-сборка без консоли.** `desktop-kents-app/src/main.rs` помечен `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]`: release-exe на Windows имеет GUI-подсистему (PE subsystem 2) и запускается без чёрного консольного окна; debug-сборка остаётся консольной (subsystem 3) ради логов и QA-скриптов.
- При смене настроек масштаба или подключении/отключении мониторов `AppState` пересобирает геометрию и вызывает `GameWorld::set_geometry`: персонажи переставляются на пол (x зажимается), предметы зажимаются в новых границах, `world_scale` обновляется.

Подробнее о масштабе и поле — [ADR-0005](adr/0005-scale-dpi-and-floor-model.md).

## 3. Windows-адаптер (`windows.rs`)

Зависимость — `windows-sys 0.101` (features: `Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_HiDpi`, `Win32_UI_Shell`, `Win32_Graphics_Gdi`, `Win32_Graphics_Dwm`, `Win32_System_Registry`, `Win32_System_LibraryLoader`).

| Что | API | Примечания |
|---|---|---|
| Мониторы | `EnumDisplayMonitors` + `GetMonitorInfoW(MONITORINFOEXW)` | рабочая область `rcWork`, имя устройства, флаг `MONITORINFOF_PRIMARY`; primary сортируется первым |
| DPI монитора | `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` | `scale_factor = dpi_x / 96.0`; процесс делается Per-Monitor-V2-aware при создании `EventLoop` в winit |
| Курсор | `GetCursorPos` | физические пиксели виртуального экрана, отрицательные координаты поддерживаются |
| Кнопки | `GetAsyncKeyState(VK_LBUTTON/VK_RBUTTON)` | старший бит `i16` — кнопка нажата; хост сам вычисляет фронты (нажатие/отпускание) |
| Стили оверлея | `GetWindowLongPtrW/SetWindowLongPtrW(GWL_EXSTYLE)` | добавляются `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, убирается `WS_EX_APPWINDOW` |
| Click-through | `WS_EX_LAYERED | WS_EX_TRANSPARENT` + `SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA)`; подкласс окна (`SetWindowLongPtrW(GWLP_WNDPROC)`) с `WM_NCHITTEST → HTTRANSPARENT` | включается только на время click-through; при интерактивном состоянии стили снимаются; см. ниже |
| Автозапуск | `RegGetValueW`, `RegCreateKeyW`, `RegSetValueExW`, `RegDeleteValueW`, `RegOpenKeyExW` | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, значение `DesktopKents` = `"<полный путь к exe>"` |

### Прозрачный оверлей на Windows: важные детали

1. **DX12 + DirectComposition.** Поверхностный swapchain wgpu на Windows создаётся в режиме `Dx12SwapchainKind::DxgiFromVisual` (визуал DirectComposition поверх HWND). Только в этом режиме поверхность поддерживает `CompositeAlphaMode::PreMultiplied` (проверено: с `DxgiFromHwnd` доступен только `Opaque`, как и у Vulkan/DXGI-пути). Поэтому рендерер на Windows сначала пробует DX12 с `DxgiFromVisual`, и только при неудаче — остальные бэкенды. Формат — не-sRGB `Bgra8Unorm`, режим альфы — `PreMultiplied`.
2. **`WS_EX_NOREDIRECTIONBITMAP`.** Окно создаётся winit-расширением `WindowAttributesExtWindows::with_no_redirection_bitmap(true)` — у окна нет GDI-поверхности перенаправления, и содержимое визуала DirectComposition не перекрывается. Это также отключает ветку winit с `DwmEnableBlurBehindWindow` для прозрачности.
3. **Click-through: `WS_EX_LAYERED | WS_EX_TRANSPARENT` + `LWA_ALPHA`, только когда нужно.** Проверено на практике:
   - `WS_EX_TRANSPARENT` без `WS_EX_LAYERED` не пропускает клики в окна других процессов;
   - `WM_NCHITTEST → HTTRANSPARENT` тоже действует только для окон того же потока;
   - связка `WS_EX_LAYERED | WS_EX_TRANSPARENT` + `SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA)` пропускает клики сквозь окно в чужие процессы, при этом содержимое DirectComposition-визуала остаётся видимым (альфа слоя 255). Без `SetLayeredWindowAttributes` слоистое окно было бы невидимым — поэтому атрибут слоя всегда выставляется вместе со стилями.
   - Когда курсор над персонажем/UI, `set_click_through(false)` снимает `WS_EX_LAYERED | WS_EX_TRANSPARENT`, и окно снова принимает мышь. Дополнительно установлен подкласс окна (`overlay_wndproc`), который при активном click-through отвечает на `WM_NCHITTEST` кодом `HTTRANSPARENT` и передаёт остальные сообщения оригинальной процедуре winit.
4. **Порядок применения стилей.** `prepare_overlay_window` и первичный `set_click_through(true)` вызываются после `window.set_visible(true)`: winit переприменяет свои флаги окна при показе, и добавленные ранее стили терялись бы.
5. **Прозрачность окна.** `with_transparent(true)` + `with_decorations(false)` + `with_window_level(AlwaysOnTop)` + `with_skip_taskbar(true)`. Клики по окну не активируют его (`WS_EX_NOACTIVATE`, показ через `SW_SHOWNOACTIVATE`).
6. **wgpu 31.** Презентация кадра выполняется явно `queue.present(frame)`; при `Outdated`/`Lost` поверхность перенастраивается, `Timeout`/`Occluded` — кадр пропускается.

### Click-through и глобальный ввод

Курсор опрашивается глобально (`GetCursorPos`) каждый кадр, кнопки — через `GetAsyncKeyState`. Окно прозрачно для мыши (клики уходят приложениям под оверлеем), пока курсор не находится:

- над интерактивным регионом UI или окном/меню/попапом UI (`UiFrame::is_over_ui` / `Ui::wants_global_pointer`);
- над персонажем, предметом или кнопкой перерыва (движковый hover);
- в процессе перетаскивания предмета;
- при открытом контекстном меню, выборе напитка или режиме «Переместить» (глобальный перехват, чтобы клик мимо закрывал попап и не проваливался на рабочий стол).

При изменении состояния хост вызывает `platform.set_click_through(window, !interactive)`. Когда окно непрозрачно для мыши, winit присылает события колеса мыши и клавиш (Esc), которые хост использует для прокрутки истории и закрытия верхнего слоя UI. Форма курсора (`CursorIcon`: Pointer, Grab, Grabbing, Crosshair, Default) обновляется через `Window::set_cursor`.

## 4. Трей

`desktop-kents-platform::tray::Tray` (на `tray-icon 0.28` + `muda 0.22`):

- Иконка — `tray_icon_png()` (32×32 PNG встроенного пака), подсказка «Desktop Kents — виртуальный кент».
- Меню: «Открыть настройки» → вкладка «Основные»; «Менеджер персонажей» → вкладка «Персонажи»; «Скрыть всех» / «Показать всех» (подпись меняется по состоянию `all_hidden`); «Пауза» / «Продолжить»; «Выход» → сохранение и завершение.
- События меню читаются неблокирующе (`Tray::poll`) каждый кадр. Меню открывается и по левому, и по правому клику на иконке.
- Если трей недоступен (ошибка создания), приложение продолжает работать и пишет предупреждение в лог.

## 5. Автозапуск

- Настройка `launch_at_startup` (по умолчанию выключена) хранится в настройках и зеркалируется в `settings.json`.
- При старте `AppState::boot` сравнивает фактическое состояние (`autostart_enabled`) с настройкой и синхронизирует (настройка — источник истины). При переключении в UI вызывается `set_autostart`.
- Команда автозапуска: `"C:\...\desktop-kents-app.exe"` (в кавычках, без аргументов). Ошибки записи в реестр не роняют приложение, а показываются тостом «Не удалось изменить автозапуск».
- Для тестов реестровой логики используется временный подключ `HKCU\Software\DesktopKentsTest-*`, удаляемый после теста; реальный ключ `Run` тестами не изменяется.

## 6. Хост (`host.rs`)

- `resumed`: создаёт окно оверлея по `bounds()` (физический размер и позиция), рендерер, регистрирует паки реестра и UI-спрайты, создаёт трей, показывает окно, применяет стили оверлея и начальный click-through.
- Каждый кадр (`RedrawRequested`): трей → мониторы (раз в 2 с) → опрос ввода → `process_input` → `tick` → `engine.advance` → звуки → сборка сцены и UI → `renderer.render` → click-through и курсор → подписи трея. В `about_to_wait` запрашивается следующий кадр; в эко-режиме перед запросом выдерживается пауза до 66 мс (~15 FPS).
- `CloseRequested` / «Выход» в трее → `AppState::shutdown()` (exit-снимок, очистка истории, отметка чистого выхода, запись настроек) → `event_loop.exit()`. `exiting` повторно вызывает идемпотентный `shutdown()` и освобождает иконку трея.
- `ScaleFactorChanged` не используется: все размеры физические, поэтому достаточно `Resized` → `renderer.resize`.

## 7. Linux и macOS (честный статус)

Крейты `core`, `engine`, `ui`, `renderer`, `storage`, `plugins` не содержат платформенного кода и не используют Windows API. Однако **нативные адаптеры для Linux и macOS в v1 не реализованы и не проверялись**:

- `FallbackPlatform` возвращает один условный монитор 1920×1080 (DPI 1.0), не опрашивает глобальный курсор (ввод через `pointer_*` недоступен), `set_autostart(true)` возвращает `Unsupported`. Оверлей при этом создаётся средствами winit и рендерится wgpu (Metal/Vulkan/GL), прозрачность зависит от композитора/оконной системы, а click-through использует реализацию winit по умолчанию.
- Для полноценной поддержки нужно реализовать тот же трейт `DesktopPlatform`:
  - **Linux/X11:** перечисление мониторов через RandR/Xinerama, рабочие области через `_NET_WORKAREA`/EWMH, курсор — `XQueryPointer`, кнопки — `XQueryPointer`/`XInput2`, стили окна — EWMH (`_NET_WM_STATE_ABOVE`, `_NET_WM_STATE_SKIP_TASKBAR`, `_NET_WM_WINDOW_TYPE_UTILITY`, `_NET_WM_STATE_STAYS_ON_TOP`), click-through — пустая входная область (`XShapeCombineRectangles`), автозапуск — `.desktop`-файл в `~/.config/autostart`.
  - **Linux/Wayland:** глобальный курсор и произвольное позиционирование окна без протоколов композитора (wlr-layer-shell, xdg-activation) невозможны; нужен слой-шелл с эксклюзивной зоной ввода и обработка `pointer`-событий окна; автозапуск — тот же `.desktop`.
  - **macOS:** мониторы — `NSScreen.screens` (`visibleFrame`), DPI — `backingScaleFactor`, курсор — `NSEvent.mouseLocation` (координаты снизу вверх — нужна инверсия Y), кнопки — `NSEvent.pressedMouseButtons`, окно — `NSWindow` с `NSWindowStyleMaskBorderless`, `level = .statusBar`, `collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]`, `ignoresMouseEvents` для click-through, автозапуск — `SMAppService.mainApp` (macOS 13+) или LaunchAgent plist.
- В `host.rs` при создании окна используется `#[cfg(windows)]`-расширение winit (`with_skip_taskbar`, `with_no_redirection_bitmap`); на других платформах применяются только кроссплатформенные атрибуты. Код `fallback.rs` минимален и не проверялся на реальных Linux/macOS-сборках; это честно отмечено в итоговом отчёте.
