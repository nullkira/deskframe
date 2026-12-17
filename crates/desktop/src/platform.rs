use crate::history::Frames;
use desk_geometry::{Point, Rect};
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};
use thiserror::Error;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::Threading::*,
    UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Debug, Error)]
pub enum WindowError {
    #[error("{0}: {1}")]
    Native(&'static str, #[source] io::Error),
    #[error("window closed, changed identity, or is no longer editable")]
    Unavailable,
    #[error("the window must be restored before changing its frame")]
    Placement,
    #[error("the window has a fixed size")]
    FixedSize,
    #[error("the application is not responding")]
    Hung,
    #[error("editing is unavailable while a full-screen application covers the display")]
    Fullscreen,
    #[error("invalid visible frame")]
    InvalidFrame,
}
pub fn error(operation: &'static str) -> WindowError {
    WindowError::Native(operation, io::Error::last_os_error())
}
pub fn animations_allowed() -> bool {
    let mut enabled = 1_i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL to valid local storage.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    enabled != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId {
    pub hwnd: usize,
    pid: u32,
    thread: u32,
}
impl WindowId {
    pub fn handle(self) -> HWND {
        self.hwnd as HWND
    }
    pub fn process(self) -> u32 {
        self.pid
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: WindowId,
    pub title: String,
    pub exe: String,
    pub class: String,
    pub rect: Rect,
    pub outer: Rect,
    pub dpi: u32,
    pub resizable: bool,
    pub maximized: bool,
    pub topmost: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub work: Rect,
    pub bounds: Rect,
    pub refresh_hz: u32,
}
#[derive(Debug)]
pub struct Readback {
    pub requested: Rect,
    pub actual: Rect,
}
impl Readback {
    pub fn exact(&self) -> bool {
        self.requested == self.actual
    }
}
fn rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
fn title(hwnd: HWND) -> String {
    let mut buf = [0_u16; 512];
    // SAFETY: Win32 receives a valid writable buffer with the advertised capacity.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
fn class(hwnd: HWND) -> String {
    let mut buf = [0_u16; 256];
    // SAFETY: Win32 receives a valid writable buffer with the advertised capacity.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: This wrapper owns a handle returned by OpenProcess.
        unsafe { CloseHandle(self.0) };
    }
}
fn exe(pid: u32) -> String {
    // SAFETY: Query rights only. A successful call returns an owned handle.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return String::new();
    }
    let process = Process(handle);
    let mut buf = vec![0_u16; 32_768];
    let mut size = buf.len() as u32;
    // SAFETY: The process handle remains open and size describes the writable buffer.
    if unsafe { QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut size) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..size as usize])
}
pub fn dpi_awareness() -> Result<(), WindowError> {
    // SAFETY: Call during startup, before creating any HWND on this process.
    if unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0
            || AreDpiAwarenessContextsEqual(
                GetThreadDpiAwarenessContext(),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            ) != 0
    } {
        Ok(())
    } else {
        Err(error("SetProcessDpiAwarenessContext"))
    }
}
fn inspect(hwnd: HWND, metadata: bool) -> Option<Window> {
    let mut pid = 0;
    let mut outer = RECT::default();
    let mut visible = RECT::default();
    let mut cloaked = 0_u32;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: HWND is an opaque candidate handle. Every output is a correctly sized local.
    let (thread, style, ex_style, dpi, maximized) = unsafe {
        let thread = GetWindowThreadProcessId(hwnd, &mut pid);
        if thread == 0
            || pid == std::process::id()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || GetWindowRect(hwnd, &mut outer) == 0
            || GetWindowPlacement(hwnd, &mut placement) == 0
        {
            return None;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
            || (!GetWindow(hwnd, GW_OWNER).is_null() && ex_style & WS_EX_APPWINDOW == 0)
        {
            return None;
        }
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return None;
        }
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut visible as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) < 0
        {
            visible = outer;
        }
        (
            thread,
            GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
            ex_style,
            GetDpiForWindow(hwnd),
            IsZoomed(hwnd) != 0,
        )
    };
    let rect = rect(visible);
    if !rect.valid() || dpi == 0 {
        return None;
    }
    let class = class(hwnd);
    let title = title(hwnd);
    if title.is_empty()
        || matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "MultitaskingViewFrame"
                | "Windows.UI.Core.CoreWindow"
        )
    {
        return None;
    }
    Some(Window {
        id: WindowId {
            hwnd: hwnd as usize,
            pid,
            thread,
        },
        title,
        class,
        exe: if metadata { exe(pid) } else { String::new() },
        rect,
        outer: self::rect(outer),
        dpi,
        maximized,
        resizable: style & WS_THICKFRAME != 0,
        topmost: ex_style & WS_EX_TOPMOST != 0,
    })
}
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows synchronously invokes the callback with the live vector pointer.
        let output = unsafe { &mut *(data as *mut Vec<Window>) };
        if let Some(window) = inspect(hwnd, true) {
            output.push(window);
        }
        1
    }
    let mut output: Vec<Window> = Vec::new();
    // SAFETY: The callback neither stores the pointer nor runs after the enumeration returns.
    unsafe { EnumWindows(Some(visit), (&mut output as *mut Vec<Window>) as LPARAM) };
    output
}
pub fn current(id: WindowId) -> Option<Window> {
    inspect(id.handle(), false).filter(|window| window.id == id)
}
pub fn fullscreen_foreground() -> Option<Rect> {
    // SAFETY: These calls query the current foreground HWND and consume no foreign pointers.
    unsafe {
        let foreground = GetForegroundWindow();
        let window = inspect(foreground, false)?;
        let style = GetWindowLongPtrW(foreground, GWL_STYLE) as u32;
        if !window.maximized && style & WS_CAPTION != WS_CAPTION {
            Some(window.rect)
        } else {
            None
        }
    }
}
struct Position {
    id: WindowId,
    desired: Rect,
    outer: Rect,
    flags: SET_WINDOW_POS_FLAGS,
}

fn position(w: &Window, desired: Rect) -> Result<Position, WindowError> {
    if !desired.valid()
        || desired.width() > 65_535
        || desired.height() > 65_535
        || [desired.left, desired.top, desired.right, desired.bottom]
            .into_iter()
            .any(|value| !(-100_000..=100_000).contains(&value))
    {
        return Err(WindowError::InvalidFrame);
    }
    let resized = desired.width() != w.rect.width() || desired.height() != w.rect.height();
    if w.maximized {
        return Err(WindowError::Placement);
    }
    if resized && !w.resizable {
        return Err(WindowError::FixedSize);
    }
    // SAFETY: The health check consumes the opaque HWND without borrowing window memory.
    if unsafe { IsHungAppWindow(w.id.handle()) } != 0 {
        return Err(WindowError::Hung);
    }
    let left = w.rect.left - w.outer.left;
    let top = w.rect.top - w.outer.top;
    let right = w.outer.right - w.rect.right;
    let bottom = w.outer.bottom - w.rect.bottom;
    let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
    if !resized {
        flags |= SWP_NOSIZE;
    }
    Ok(Position {
        id: w.id,
        desired,
        outer: Rect::new(
            desired.left - left,
            desired.top - top,
            desired.width() + left + right,
            desired.height() + top + bottom,
        ),
        flags,
    })
}
fn readback(position: &Position) -> Result<Readback, WindowError> {
    let actual = current(position.id).ok_or(WindowError::Unavailable)?.rect;
    tracing::debug!(hwnd=position.id.hwnd, desired=?position.desired, ?actual, "window geometry readback");
    Ok(Readback {
        requested: position.desired,
        actual,
    })
}
fn set_position(position: &Position) -> Result<Readback, WindowError> {
    current(position.id).ok_or(WindowError::Unavailable)?;
    // SAFETY: The window's identity was revalidated. No pointers cross process boundaries.
    let applied = unsafe {
        SetWindowPos(
            position.id.handle(),
            null_mut(),
            position.outer.left,
            position.outer.top,
            position.outer.width(),
            position.outer.height(),
            position.flags,
        )
    };
    if applied == 0 {
        return Err(error("SetWindowPos"));
    }
    readback(position)
}
pub fn set_rect(id: WindowId, desired: Rect) -> Result<Readback, WindowError> {
    let window = current(id).ok_or(WindowError::Unavailable)?;
    set_position(&position(&window, desired)?)
}
pub fn set_many(frames: &[(Window, Rect)]) -> Vec<Result<Readback, WindowError>> {
    let planned: Vec<_> = frames
        .iter()
        .map(|(window, desired)| {
            if window.rect == *desired {
                Ok(None)
            } else {
                position(window, *desired).map(Some)
            }
        })
        .collect();
    let count = planned
        .iter()
        .filter(|entry| matches!(entry, Ok(Some(_))))
        .count();
    if count > 1 {
        // SAFETY: The batch is created and consumed on this thread. A failed DeferWindowPos consumes
        // the batch, and a successful call returns the only handle valid for the next call.
        let batched = unsafe {
            let mut batch = BeginDeferWindowPos(count as i32);
            for request in planned
                .iter()
                .filter_map(|entry| entry.as_ref().ok()?.as_ref())
            {
                if batch.is_null() {
                    break;
                }
                batch = DeferWindowPos(
                    batch,
                    request.id.handle(),
                    null_mut(),
                    request.outer.left,
                    request.outer.top,
                    request.outer.width(),
                    request.outer.height(),
                    request.flags,
                );
            }
            !batch.is_null() && EndDeferWindowPos(batch) != 0
        };
        if batched {
            return planned
                .into_iter()
                .zip(frames)
                .map(|(entry, (window, _))| match entry? {
                    None => Ok(Readback {
                        requested: window.rect,
                        actual: window.rect,
                    }),
                    Some(request) => readback(&request),
                })
                .collect();
        }
    }
    planned
        .into_iter()
        .zip(frames)
        .map(|(entry, (window, desired))| match entry? {
            None => Ok(Readback {
                requested: window.rect,
                actual: window.rect,
            }),
            Some(_) => set_rect(window.id, *desired),
        })
        .collect()
}
pub const GEOMETRY_READY: u32 = WM_APP + 4;
pub struct GeometryOutcome {
    pub actual: Frames,
    pub before: Option<Frames>,
    pub status: String,
}
struct GeometryJob {
    requested: Frames,
    before: Option<Frames>,
}
pub struct GeometryWorker {
    requests: Sender<GeometryJob>,
    replies: Receiver<GeometryOutcome>,
    preview_busy: Arc<AtomicBool>,
}
impl GeometryWorker {
    pub fn new(controller: usize) -> Self {
        let (requests, jobs) = mpsc::channel::<GeometryJob>();
        let (completed, replies) = mpsc::channel();
        let preview_busy = Arc::new(AtomicBool::new(false));
        let busy = Arc::clone(&preview_busy);
        std::thread::spawn(move || {
            while let Ok(job) = jobs.recv() {
                let mut status = Vec::new();
                let frames: Vec<_> = job
                    .requested
                    .iter()
                    .filter_map(|&(id, rect)| {
                        let Some(window) = current(id) else {
                            status.push(format!("Window {:#x} unavailable", id.hwnd));
                            return None;
                        };
                        // SAFETY: WM_NULL supplies no data to the target and writes no result here.
                        let responsive = window.rect == rect
                            || unsafe {
                                SendMessageTimeoutW(
                                    id.handle(),
                                    WM_NULL,
                                    0,
                                    0,
                                    SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                                    80,
                                    null_mut(),
                                )
                            } != 0;
                        if !responsive {
                            status.push(format!(
                                "{} not verified · application did not answer",
                                window.title
                            ));
                        }
                        responsive.then_some((window, rect))
                    })
                    .collect();
                let results = set_many(&frames);
                let mut actual = Vec::new();
                for ((window, _), result) in frames.iter().zip(results) {
                    match result {
                        Ok(readback) => {
                            if !readback.exact() {
                                status.push(format!(
                                    "{} accepted {} × {} at ({}, {})",
                                    window.title,
                                    readback.actual.width(),
                                    readback.actual.height(),
                                    readback.actual.left,
                                    readback.actual.top
                                ));
                            }
                            actual.push((window.id, readback.actual));
                        }
                        Err(error) => {
                            status.push(format!("{} not verified · {error}", window.title))
                        }
                    }
                }
                let status = if status.is_empty() {
                    format!("Verified {} window frame(s)", actual.len())
                } else {
                    status.join(" · ")
                };
                let is_preview = job.before.is_none();
                if completed
                    .send(GeometryOutcome {
                        actual,
                        before: job.before,
                        status,
                    })
                    .is_err()
                {
                    break;
                }
                if is_preview {
                    busy.store(false, Ordering::Release);
                }
                if controller != 0 {
                    // SAFETY: This application owns the controller HWND and the message has no pointer payload.
                    unsafe { PostMessageW(controller as HWND, GEOMETRY_READY, 0, 0) };
                }
            }
        });
        Self {
            requests,
            replies,
            preview_busy,
        }
    }
    pub fn preview(&self, requested: &Frames) -> bool {
        if self.preview_busy.swap(true, Ordering::AcqRel) {
            return false;
        }
        if self
            .requests
            .send(GeometryJob {
                requested: requested.clone(),
                before: None,
            })
            .is_ok()
        {
            return true;
        }
        self.preview_busy.store(false, Ordering::Release);
        false
    }
    pub fn finish(&self, requested: Frames, before: Frames) -> bool {
        self.requests
            .send(GeometryJob {
                requested,
                before: Some(before),
            })
            .is_ok()
    }
    pub fn results(&self) -> impl Iterator<Item = GeometryOutcome> + '_ {
        self.replies.try_iter()
    }
}
pub fn set_topmost(id: WindowId, enabled: bool) -> Result<(), WindowError> {
    current(id).ok_or(WindowError::Unavailable)?;
    // SAFETY: No pointer is exchanged and the window identity has just been checked.
    if unsafe {
        SetWindowPos(
            id.handle(),
            if enabled {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    } == 0
    {
        return Err(error("SetWindowPos (z-order)"));
    }
    Ok(())
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn visit(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: The first field of MONITORINFOEXW is its initialized MONITORINFO header.
        if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } != 0 {
            let mut mode = DEVMODEW {
                dmSize: size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            // SAFETY: The system supplies the terminated device name and the initialized DEVMODE is writable.
            let refresh_hz = if unsafe {
                EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode)
            } != 0
                && mode.dmDisplayFrequency > 1
            {
                mode.dmDisplayFrequency
            } else {
                60
            };
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            // SAFETY: EnumDisplayMonitors calls synchronously with the live vector pointer.
            unsafe { &mut *(data as *mut Vec<Monitor>) }.push(Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..end]),
                work: rect(info.monitorInfo.rcWork),
                bounds: rect(info.monitorInfo.rcMonitor),
                refresh_hz,
            });
        }
        1
    }
    let mut output: Vec<Monitor> = Vec::new();
    // SAFETY: No clipping is requested. The callback pointer is valid until enumeration returns.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(visit),
            (&mut output as *mut Vec<Monitor>) as LPARAM,
        )
    };
    output
}
pub fn work_at(monitors: &[Monitor], point: Point) -> Option<&Monitor> {
    monitors.iter().min_by_key(|m| {
        let dx = i64::from(point.x) - i64::from(point.x.clamp(m.bounds.left, m.bounds.right - 1));
        let dy = i64::from(point.y) - i64::from(point.y.clamp(m.bounds.top, m.bounds.bottom - 1));
        dx * dx + dy * dy
    })
}
static EVENT_TARGET: AtomicUsize = AtomicUsize::new(0);
pub const WINDOWS_CHANGED: u32 = WM_APP + 1;
pub const FOREGROUND_CHANGED: u32 = WM_APP + 5;
pub struct WindowEvents(Vec<HWINEVENTHOOK>);
impl WindowEvents {
    pub fn install(target: HWND) -> Self {
        unsafe extern "system" fn callback(
            _: HWINEVENTHOOK,
            event: u32,
            hwnd: HWND,
            object: i32,
            child: i32,
            _: u32,
            _: u32,
        ) {
            let target = EVENT_TARGET.load(Ordering::Relaxed) as HWND;
            // SAFETY: PostMessage copies the numeric payload. No callback borrows editor state.
            if !target.is_null() && !hwnd.is_null() && object == OBJID_WINDOW && child == 0 {
                let message = if event == EVENT_SYSTEM_FOREGROUND {
                    FOREGROUND_CHANGED
                } else {
                    WINDOWS_CHANGED
                };
                unsafe { PostMessageW(target, message, hwnd as usize, 0) };
            }
        }
        EVENT_TARGET.store(target as usize, Ordering::Relaxed);
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        // SAFETY: Hooks use out-of-context notifications on the owning thread's message loop.
        let hooks = unsafe {
            [
                SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_HIDE,
                    null_mut(),
                    Some(callback),
                    0,
                    0,
                    flags,
                ),
                SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_NAMECHANGE,
                    null_mut(),
                    Some(callback),
                    0,
                    0,
                    flags,
                ),
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    null_mut(),
                    Some(callback),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                ),
            ]
        };
        Self(
            hooks
                .into_iter()
                .filter(|handle| !handle.is_null())
                .collect(),
        )
    }
}
impl Drop for WindowEvents {
    fn drop(&mut self) {
        EVENT_TARGET.store(0, Ordering::Relaxed);
        for hook in self.0.drain(..) {
            // SAFETY: These hook handles belong to this instance and are dropped on the installing thread.
            unsafe { UnhookWinEvent(hook) };
        }
    }
}
