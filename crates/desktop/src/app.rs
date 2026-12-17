use crate::{
    config,
    editor::{Action, Editor, Reference},
    frame_timer::{self, FrameTimer},
    overlay::{self, Surface},
    platform::{self, WindowError},
};
use desk_geometry::Point;
use std::{
    cell::RefCell,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::ClientToScreen,
    System::Threading::INFINITE,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use windows_sys::w;

const TOGGLE: i32 = 1;
const EMERGENCY: i32 = 2;
const ESCAPE: i32 = 3;
const ALL: i32 = 4;
const UNDO: i32 = 5;
const REDO: i32 = 6;
const REDO_ALT: i32 = 7;
const PANEL: i32 = 8;
const COPY_SIZE: i32 = 9;
const PASTE_SIZE: i32 = 10;
const FIRST_LAYOUT: i32 = 32;
const REFRESH: usize = 11;
const NOTICE: usize = 12;
const TRAY: u32 = WM_APP + 2;
const UI_COMMAND: u32 = WM_APP + 3;
thread_local! { static APP:RefCell<Option<App>> = const { RefCell::new(None) }; }

struct App {
    hwnd: HWND,
    editor: Editor,
    surfaces: Vec<Surface>,
    events: Option<platform::WindowEvents>,
    paint_queued: bool,
    refresh_queued: bool,
    taskbar_created: u32,
    panel: Option<crate::panel::Connection>,
    pointer: Option<(Point, bool, bool, bool)>,
    full_redraw: bool,
    clipboard_keys: bool,
    frame_timer: FrameTimer,
    system_animations: bool,
}
impl App {
    fn redraw(&mut self) {
        self.paint_queued = false;
        self.frame_timer.begin_frame();
        let mut damage = None;
        if let Some((point, shift, alt, bypass)) = self.pointer.take() {
            let padding = self
                .surfaces
                .iter()
                .map(|surface| surface.px(175))
                .max()
                .unwrap_or(175);
            let old = self.editor.motion_area(padding);
            self.editor.motion(point, shift, alt, bypass);
            damage = old
                .zip(self.editor.motion_area(padding))
                .map(|(a, b)| a.union(b));
        }
        let animated = self
            .editor
            .update_accent(self.system_animations && self.editor.config.settings.animations);
        let full = std::mem::take(&mut self.full_redraw);
        let mut failed = false;
        for surface in &mut self.surfaces {
            if !full
                && damage.is_some_and(|r| {
                    let work = surface.work;
                    r.right <= work.left
                        || r.left >= work.right
                        || r.bottom <= work.top
                        || r.top >= work.bottom
                })
            {
                continue;
            }
            if let Err(error) = surface.present_scene(
                self.editor.background(),
                if full { None } else { damage },
                |canvas| self.editor.draw(canvas),
            ) {
                tracing::error!("{error}");
                failed = true;
                break;
            }
        }
        if failed {
            self.disable();
        } else if animated {
            self.schedule_paint();
        }
    }
    fn arm_notice(&self) {
        if let Some((_, expires)) = &self.editor.notice {
            let delay = expires
                .saturating_duration_since(std::time::Instant::now())
                .as_millis() as u32;
            // SAFETY: The controller owns the timer and cancels it after handling or on exit.
            unsafe { SetTimer(self.hwnd, NOTICE, delay.max(1), None) };
        }
    }
    fn queue_paint(&mut self) {
        self.full_redraw = true;
        self.schedule_paint();
    }
    fn schedule_paint(&mut self) {
        if self.surfaces.is_empty() || self.paint_queued {
            return;
        }
        let monitors = &self.editor.monitors;
        let monitor = self
            .pointer
            .and_then(|(point, ..)| platform::work_at(monitors, point))
            .or_else(|| monitors.iter().find(|m| m.work == self.surfaces[0].work));
        let refresh_hz = monitor.map_or(60, |m| m.refresh_hz);
        let fps = frame_timer::overlay_fps(self.editor.config.settings.fps_limit, refresh_hz);
        match self.frame_timer.arm(fps) {
            Ok(()) => self.paint_queued = true,
            Err(error) => {
                tracing::warn!("{error}");
                self.redraw();
            }
        }
    }
    fn enable(&mut self) -> Result<(), WindowError> {
        if !self.surfaces.is_empty() {
            return Ok(());
        }
        self.editor.refresh();
        let mut surfaces = Vec::new();
        let fullscreen = platform::fullscreen_foreground();
        for monitor in &self.editor.monitors {
            if fullscreen.is_some_and(|frame| frame.encloses(monitor.bounds)) {
                continue;
            }
            let mut surface = Surface::new(monitor.work)?;
            surface.present_scene(self.editor.background(), None, |canvas| {
                self.editor.draw(canvas)
            })?;
            surfaces.push(surface);
        }
        if surfaces.is_empty() {
            return Err(if fullscreen.is_some() {
                WindowError::Fullscreen
            } else {
                WindowError::InvalidFrame
            });
        }
        self.register_edit_keys(true);
        self.surfaces = surfaces;
        self.editor.editing = true;
        for surface in &self.surfaces {
            surface.show();
        }
        self.events = Some(platform::WindowEvents::install(self.hwnd));
        self.sync_clipboard_keys();
        self.notify_panel();
        Ok(())
    }
    fn disable(&mut self) {
        self.editor.editing = false;
        self.set_clipboard_keys(false);
        self.editor.notice = None;
        self.pointer = None;
        self.editor.cancel();
        self.editor
            .action(Action::CancelPreview, Reference::First, [800, 600]);
        // SAFETY: ReleaseCapture only releases the current thread's capture. The refresh timer belongs to hwnd.
        unsafe {
            if self.surfaces.iter().any(|s| s.hwnd == GetCapture()) {
                ReleaseCapture();
            }
            KillTimer(self.hwnd, REFRESH);
            KillTimer(self.hwnd, NOTICE);
        }
        self.frame_timer.reset();
        self.paint_queued = false;
        self.refresh_queued = false;
        self.register_edit_keys(false);
        self.events = None;
        self.surfaces.clear();
        self.notify_panel();
    }
    fn toggle(&mut self) {
        if self.surfaces.is_empty() {
            if let Err(e) = self.enable() {
                self.editor.status = e.to_string();
                self.notify_panel();
                tracing::error!("{e}");
            }
        } else {
            self.disable();
        }
    }
    fn register_edit_keys(&self, enable: bool) {
        for (id, mods, key) in [
            (ESCAPE, 0, VK_ESCAPE),
            (ALL, MOD_CONTROL, b'A' as u16),
            (UNDO, MOD_CONTROL, b'Z' as u16),
            (REDO, MOD_CONTROL | MOD_SHIFT, b'Z' as u16),
            (REDO_ALT, MOD_CONTROL, b'Y' as u16),
        ] {
            // SAFETY: Registration and removal run on the controller thread.
            unsafe {
                if enable {
                    if RegisterHotKey(self.hwnd, id, mods | MOD_NOREPEAT, u32::from(key)) == 0 {
                        tracing::warn!(id, "editing shortcut unavailable");
                    }
                } else {
                    UnregisterHotKey(self.hwnd, id);
                }
            }
        }
    }
    fn panel_focused(&self) -> bool {
        self.panel.as_ref().is_some_and(|panel| panel.is_focused())
    }
    fn sync_clipboard_keys(&mut self) {
        self.set_clipboard_keys(self.editor.editing && !self.panel_focused());
    }
    fn set_clipboard_keys(&mut self, enabled: bool) {
        if enabled && self.clipboard_keys {
            return;
        }
        self.clipboard_keys = enabled;
        for (id, key) in [(COPY_SIZE, b'C'), (PASTE_SIZE, b'V')] {
            // SAFETY: The controller owns these shortcut registrations.
            unsafe {
                if enabled {
                    if RegisterHotKey(self.hwnd, id, MOD_CONTROL | MOD_NOREPEAT, u32::from(key))
                        == 0
                    {
                        tracing::warn!(id, "Size clipboard shortcut unavailable");
                    }
                } else {
                    UnregisterHotKey(self.hwnd, id);
                }
            }
        }
    }
    fn register_layout_keys(&self, clear: bool) {
        for digit in 0..9 {
            // SAFETY: IDs are dedicated to layout shortcuts on this controller.
            unsafe { UnregisterHotKey(self.hwnd, FIRST_LAYOUT + digit) };
        }
        if clear {
            return;
        }
        for layout in &self.editor.config.layouts {
            if let Some(key) = layout.shortcut {
                let id = FIRST_LAYOUT + i32::from(key - 0x31);
                // SAFETY: The controller owns registrations for these hotkey IDs.
                if unsafe {
                    RegisterHotKey(
                        self.hwnd,
                        id,
                        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                        u32::from(key),
                    )
                } == 0
                {
                    tracing::warn!(key, "layout shortcut unavailable");
                }
            }
        }
    }
    fn actions(&mut self, action: Action, reference: Reference, custom: [i32; 2]) {
        let restore = matches!(action, Action::Restore(_));
        let previous = (
            self.editor.config.settings.shortcut_mods,
            self.editor.config.settings.shortcut_key,
        );
        let keys_changed = matches!(action, Action::LayoutKey(..) | Action::Delete(_));
        self.editor.action(action, reference, custom);
        if restore && self.editor.has_preview() {
            self.open_panel(crate::panel::Target::Current);
        }
        let settings = &mut self.editor.config.settings;
        let current = (settings.shortcut_mods, settings.shortcut_key);
        if previous != current {
            // SAFETY: The same controller owns old and new registrations; restore the old shortcut on failure.
            unsafe {
                UnregisterHotKey(self.hwnd, TOGGLE);
                if RegisterHotKey(self.hwnd, TOGGLE, current.0 | MOD_NOREPEAT, current.1) == 0 {
                    RegisterHotKey(self.hwnd, TOGGLE, previous.0 | MOD_NOREPEAT, previous.1);
                    settings.shortcut_mods = previous.0;
                    settings.shortcut_key = previous.1;
                    let _ = config::save(&config::path(), &self.editor.config);
                    self.editor.status = "The shortcut is already in use or unavailable".into();
                }
            }
        }
        if keys_changed {
            self.register_layout_keys(false);
        }
        self.queue_paint();
        self.notify_panel();
    }
    fn open_panel(&mut self, target: crate::panel::Target) {
        if target == crate::panel::Target::Current {
            self.editor.refresh();
        }
        if self
            .panel
            .as_ref()
            .is_some_and(|p| p.focus(target, self.editor.view()))
        {
            return;
        }
        self.panel = Some(crate::panel::open(
            self.hwnd as usize,
            UI_COMMAND,
            self.editor.view(),
            target,
        ));
    }
    fn notify_panel(&self) {
        if let Some(panel) = &self.panel {
            panel.publish(self.editor.view());
        }
    }
    fn panel_messages(&mut self) {
        let commands: Vec<_> = self.panel.as_ref().map_or_else(Vec::new, |p| p.commands());
        for command in commands {
            match command {
                crate::panel::Command::Edit => self.toggle(),
                crate::panel::Command::Action(action, reference, custom) => {
                    self.actions(*action, reference, custom)
                }
            }
        }
    }
    fn tray(&self, op: u32) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("Deskframe".encode_utf16()) {
            *to = from;
        }
        // SAFETY: The system icon is shared and the API copies the initialized payload before returning.
        unsafe {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
            Shell_NotifyIconW(op, &data) != 0
        }
    }
    fn tray_menu(&mut self) {
        // SAFETY: Menu resources are owned by this function and released before dispatching the selected command.
        let selected = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            AppendMenuW(
                menu,
                MF_STRING,
                1,
                if self.surfaces.is_empty() {
                    w!("Enter editing mode")
                } else {
                    w!("Exit editing mode")
                },
            );
            AppendMenuW(menu, MF_STRING, 2, w!("Open Deskframe"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 3, w!("Quit"));
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            id
        };
        match selected {
            1 => self.toggle(),
            2 => self.open_panel(crate::panel::Target::Current),
            3 => {
                self.disable();
                self.tray(NIM_DELETE);
                // SAFETY: Posts the quit signal to this message loop.
                unsafe { PostQuitMessage(0) };
            }
            _ => {}
        }
    }
    fn message(&mut self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if msg == self.taskbar_created && self.taskbar_created != 0 {
            self.tray(NIM_ADD);
            return Some(0);
        }
        if hwnd == self.hwnd {
            match msg {
                WM_HOTKEY => {
                    let on = !self.surfaces.is_empty();
                    match w as i32 {
                        TOGGLE => self.toggle(),
                        ESCAPE if on && self.editor.dragging() => {
                            self.pointer = None;
                            self.editor.cancel();
                            // SAFETY: This thread owns the overlay capture.
                            unsafe { ReleaseCapture() };
                            self.queue_paint();
                            self.notify_panel();
                        }
                        ESCAPE
                            if on
                                && self
                                    .panel
                                    .as_ref()
                                    .is_some_and(|panel| panel.cancel_if_focused()) => {}
                        ESCAPE if on && self.editor.has_preview() => {
                            self.actions(Action::CancelPreview, Reference::First, [800, 600])
                        }
                        EMERGENCY | ESCAPE if on => self.disable(),
                        EMERGENCY => {
                            self.tray(NIM_DELETE);
                            // SAFETY: Posts to the controller's own message queue.
                            unsafe { PostQuitMessage(0) };
                        }
                        ALL if on => {
                            self.editor.select_all();
                            self.queue_paint();
                            self.notify_panel();
                        }
                        id @ (COPY_SIZE | PASTE_SIZE)
                            if self.editor.editing
                                && self.clipboard_keys
                                && !self.panel_focused() =>
                        {
                            if id == COPY_SIZE {
                                self.editor.copy_size(self.hwnd);
                            } else {
                                self.editor.paste_size();
                            }
                            self.arm_notice();
                            self.queue_paint();
                            self.notify_panel();
                        }
                        UNDO if on => self.actions(Action::Undo, Reference::First, [800, 600]),
                        REDO | REDO_ALT if on => {
                            self.actions(Action::Redo, Reference::First, [800, 600])
                        }
                        PANEL => self.open_panel(crate::panel::Target::Current),
                        id if (FIRST_LAYOUT..FIRST_LAYOUT + 9).contains(&id) => {
                            let digit = (0x31 + id - FIRST_LAYOUT) as u16;
                            if let Some(index) = self
                                .editor
                                .config
                                .layouts
                                .iter()
                                .position(|layout| layout.shortcut == Some(digit))
                            {
                                self.actions(Action::Restore(index), Reference::First, [800, 600]);
                            }
                        }
                        _ => {}
                    }
                }
                TRAY => match l as u32 {
                    WM_LBUTTONUP => self.open_panel(crate::panel::Target::Current),
                    WM_RBUTTONUP | WM_CONTEXTMENU => self.tray_menu(),
                    _ => {}
                },
                UI_COMMAND => self.panel_messages(),
                platform::FOREGROUND_CHANGED => self.sync_clipboard_keys(),
                platform::GEOMETRY_READY => {
                    self.editor.geometry_ready();
                    self.arm_notice();
                    if !self.editor.dragging() {
                        self.queue_paint();
                        self.notify_panel();
                    }
                }
                platform::WINDOWS_CHANGED => {
                    if !self.refresh_queued && !self.surfaces.is_empty() && !self.editor.dragging()
                    {
                        // SAFETY: The controller owns the coalescing timer.
                        self.refresh_queued =
                            unsafe { SetTimer(self.hwnd, REFRESH, 75, None) } != 0;
                    }
                }
                WM_TIMER if w == REFRESH => {
                    // SAFETY: Both HWND and the refresh timer belong to this application.
                    unsafe { KillTimer(self.hwnd, REFRESH) };
                    self.refresh_queued = false;
                    if !self.editor.dragging() {
                        let (overlay_changed, panel_changed) = self.editor.refresh_scene();
                        if overlay_changed {
                            self.queue_paint();
                        }
                        if panel_changed {
                            self.notify_panel();
                        }
                    }
                }
                WM_TIMER if w == NOTICE => {
                    // SAFETY: This is the controller's notice timer.
                    unsafe { KillTimer(self.hwnd, NOTICE) };
                    if self.editor.expire_notice() {
                        self.queue_paint();
                    } else {
                        self.arm_notice();
                    }
                }
                WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                    self.system_animations = platform::animations_allowed();
                    if !self.surfaces.is_empty() {
                        self.disable();
                        self.toggle();
                    }
                }
                WM_CLOSE => {
                    self.disable();
                    self.tray(NIM_DELETE);
                    // SAFETY: Posts to the controller's own message queue.
                    unsafe { PostQuitMessage(0) };
                }
                _ => return None,
            }
            return Some(0);
        }
        let scale = self.surfaces.iter().find(|s| s.hwnd == hwnd)?.scale;
        match msg {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_DPICHANGED => {
                // SAFETY: Rebuild after returning from the overlay callback, when no pointer from the message is needed.
                unsafe { PostMessageW(self.hwnd, WM_DISPLAYCHANGE, 0, 0) };
            }
            WM_RBUTTONUP => {
                if !self.editor.dragging() {
                    let mut point = POINT {
                        x: l as i16 as i32,
                        y: (l >> 16) as i16 as i32,
                    };
                    // SAFETY: The live overlay HWND is on this thread and the point is a writable local.
                    if unsafe { ClientToScreen(hwnd, &mut point) } != 0 {
                        self.editor.refresh();
                        if self.editor.select_for_properties(Point {
                            x: point.x,
                            y: point.y,
                        }) {
                            self.open_panel(crate::panel::Target::Properties(Point {
                                x: point.x,
                                y: point.y,
                            }));
                            self.queue_paint();
                        }
                    }
                }
            }
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                let mut point = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                // SAFETY: Pointers are used only for local output and this window belongs to the loop.
                let (ctrl, shift, alt, bypass) = unsafe {
                    ClientToScreen(hwnd, &mut point);
                    (
                        GetKeyState(VK_CONTROL as i32) < 0,
                        GetKeyState(VK_SHIFT as i32) < 0,
                        GetKeyState(VK_MENU as i32) < 0,
                        GetKeyState(VK_SPACE as i32) < 0,
                    )
                };
                let p = Point {
                    x: point.x,
                    y: point.y,
                };
                if msg == WM_LBUTTONDOWN {
                    let preview = self.editor.has_preview();
                    if self.editor.down(p, shift, ctrl, scale) {
                        // SAFETY: The overlay lives on this thread; capture is always released on completion or exit.
                        unsafe { SetCapture(hwnd) };
                    }
                    if !preview && self.editor.has_preview() {
                        self.open_panel(crate::panel::Target::Current);
                    }
                } else if self.editor.dragging() {
                    if msg == WM_LBUTTONUP {
                        self.pointer = None;
                        self.editor.motion(p, shift, alt, bypass);
                        self.editor.up();
                        // SAFETY: This path owns mouse capture for the active gesture.
                        unsafe { ReleaseCapture() };
                        self.editor.refresh();
                        self.notify_panel();
                    } else {
                        self.pointer = Some((p, shift, alt, bypass));
                        self.schedule_paint();
                        return Some(0);
                    }
                } else {
                    let cursor = match self.editor.handle_at(p, scale).map(|h| (h.0, h.1)) {
                        Some((0, _)) => IDC_SIZENS,
                        Some((_, 0)) => IDC_SIZEWE,
                        Some((x, y)) if x == y => IDC_SIZENWSE,
                        Some(_) => IDC_SIZENESW,
                        None => IDC_ARROW,
                    };
                    // SAFETY: These are shared system cursors.
                    unsafe { SetCursor(LoadCursorW(null_mut(), cursor)) };
                    return Some(0);
                }
                self.queue_paint();
                if msg == WM_LBUTTONDOWN {
                    self.notify_panel();
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.pointer = None;
                self.editor.cancel();
                if msg == WM_CANCELMODE {
                    // SAFETY: Releases capture owned by the current message-loop thread.
                    unsafe { ReleaseCapture() };
                }
                self.queue_paint();
            }
            _ => return None,
        }
        Some(0)
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = std::panic::catch_unwind(|| {
        APP.with(|app| {
            app.try_borrow_mut()
                .ok()?
                .as_mut()?
                .message(hwnd, msg, w, l)
        })
    });
    match result {
        Ok(Some(value)) => value,
        Ok(None) => {
            // SAFETY: Forward the untouched parameters of a Win32 message to the default procedure.
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        Err(_) => std::process::abort(),
    }
}
pub fn run(start_editing: bool, open_panel: bool) -> Result<(), WindowError> {
    let frame_timer = FrameTimer::new()?;
    let timer_handle = frame_timer.handle();
    overlay::register(Some(procedure))?;
    let hwnd = overlay::create_controller()?;
    let (config, status) = match config::load() {
        Ok(config) => (config, String::new()),
        Err(error) => (
            config::Config::default(),
            format!("Loading settings failed: {error}"),
        ),
    };
    let (mods, key) = (config.settings.shortcut_mods, config.settings.shortcut_key);
    // SAFETY: Register hotkeys on the thread that owns the controller and will dispatch WM_HOTKEY.
    unsafe {
        if RegisterHotKey(
            hwnd,
            EMERGENCY,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            u32::from(VK_F12),
        ) == 0
        {
            return Err(platform::error("RegisterHotKey (emergency exit)"));
        }
        if RegisterHotKey(hwnd, TOGGLE, mods | MOD_NOREPEAT, key) == 0 {
            UnregisterHotKey(hwnd, EMERGENCY);
            return Err(platform::error("RegisterHotKey (editing)"));
        }
        RegisterHotKey(
            hwnd,
            PANEL,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            u32::from(VK_F10),
        );
    }
    // SAFETY: The broadcast name is static and NUL-terminated.
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let mut app = App {
        hwnd,
        editor: Editor::new(config, status),
        surfaces: Vec::new(),
        events: None,
        paint_queued: false,
        refresh_queued: false,
        taskbar_created,
        panel: None,
        pointer: None,
        full_redraw: false,
        clipboard_keys: false,
        frame_timer,
        system_animations: platform::animations_allowed(),
    };
    app.editor.attach_worker(hwnd as usize);
    app.editor.set_storage(config::path());
    app.tray(NIM_ADD);
    app.register_layout_keys(false);
    if start_editing {
        app.toggle();
    }
    if open_panel {
        app.open_panel(crate::panel::Target::Current);
    }
    APP.with(|slot| slot.replace(Some(app)));
    tracing::info!("Deskframe controller ready");
    let mut message = MSG::default();
    let result = loop {
        // SAFETY: The application retains the timer handle until after this loop.
        let wake = unsafe {
            MsgWaitForMultipleObjectsEx(
                1,
                &timer_handle,
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if wake == WAIT_FAILED {
            break Err(platform::error("MsgWaitForMultipleObjectsEx"));
        }
        if wake == WAIT_OBJECT_0 {
            APP.with(|app| {
                if let Some(app) = app.borrow_mut().as_mut()
                    && app.paint_queued
                {
                    app.redraw();
                }
            });
            continue;
        }
        // SAFETY: MSG points to writable storage and no filter is applied to the thread's queue.
        if unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } == 0 {
            continue;
        }
        if message.message == WM_QUIT {
            break Ok(());
        }
        // SAFETY: Both calls receive the last message initialized by PeekMessageW.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    };
    if let Some(mut app) = APP.with(|slot| slot.take()) {
        app.disable();
        app.tray(NIM_DELETE);
        app.register_layout_keys(true);
    }
    // SAFETY: This thread owns the controller and all three remaining registrations.
    unsafe {
        for id in [TOGGLE, EMERGENCY, PANEL] {
            UnregisterHotKey(hwnd, id);
        }
        DestroyWindow(hwnd);
    }
    result
}
