use crate::{
    config::{Config, Identity, Layout, LayoutWindow, Lock},
    editor::{Action, Editor, Reference},
    overlay::{self, Surface, WHITE},
    platform::{self, Window, WindowError},
};
use desk_geometry::{Handle, Point, Rect, arrange::Axis};
use std::{
    error::Error,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*, Graphics::Dwm::DwmFlush, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    w,
};

unsafe extern "system" fn default_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Forward untouched parameters received from Win32.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
pub fn fixture() -> Result<(), WindowError> {
    overlay::register(Some(default_proc))?;
    let work = platform::monitors()
        .first()
        .ok_or(WindowError::InvalidFrame)?
        .work;
    for (i, title) in [
        w!("Deskframe fixture A"),
        w!("Deskframe fixture B"),
        w!("Deskframe fixture C"),
        w!("Deskframe fixture fixed"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = work.left + 35 + (i as i32 % 2) * 360;
        let y = work.top + 70 + (i as i32 / 2) * 260;
        let style = if i == 3 {
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU
        } else {
            WS_OVERLAPPEDWINDOW
        };
        // SAFETY: The window class is registered in this process, and titles are static wide strings.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("Deskframe.Native"),
                title,
                style,
                x,
                y,
                310,
                235,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(platform::error("CreateWindowExW fixture"));
        }
        // SAFETY: The fixture owns this top-level test window.
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    }
    // SAFETY: MSG receives synchronous initialization by GetMessageW.
    unsafe {
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn require(condition: bool, description: &str) -> Result<(), Box<dyn Error>> {
    if !condition {
        return Err(description.to_owned().into());
    }
    println!("PASS {description}");
    Ok(())
}
fn actual(window: &Window) -> Result<Rect, Box<dyn Error>> {
    platform::current(window.id)
        .map(|w| w.rect)
        .ok_or_else(|| "fixture closed".into())
}
fn wait_for_apply(editor: &mut Editor) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    while editor.applying() {
        if start.elapsed() > Duration::from_secs(3) {
            return Err("geometry worker did not finish".into());
        }
        thread::sleep(Duration::from_millis(5));
        editor.geometry_ready();
    }
    Ok(())
}
pub fn validate(benchmark: bool) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let child = ChildGuard(
        Command::new(std::env::current_exe()?)
            .arg("--fixture")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
    );
    let deadline = Instant::now() + Duration::from_secs(6);
    let fixtures = loop {
        let mut fixtures: Vec<_> = platform::windows()
            .into_iter()
            .filter(|w| w.title.starts_with("Deskframe fixture ") && w.id.process() == child.0.id())
            .collect();
        fixtures.sort_by(|a, b| a.title.cmp(&b.title));
        if fixtures.len() == 4 {
            break fixtures;
        }
        if Instant::now() > deadline {
            return Err("fixture windows were not discovered".into());
        }
        thread::sleep(Duration::from_millis(35));
    };
    println!(
        "Fixture startup and discovery: {:.2} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let (a, b, c, fixed) = (&fixtures[0], &fixtures[1], &fixtures[2], &fixtures[3]);
    require(
        a.dpi >= 96 && a.rect.valid() && a.outer.encloses(a.rect),
        "window identity, DWM frame and DPI",
    )?;
    let work = platform::monitors().first().ok_or("missing monitor")?.work;
    let x = work.left + 35;
    let y = work.top + 80;
    let mut editor = Editor::new(Config::default(), String::new());
    for (i, window) in [a, b, c].into_iter().enumerate() {
        let target = Rect::new(
            x + 340 * i as i32,
            y + 30 * i as i32,
            300 + i as i32 * 10,
            213 + i as i32 * 6,
        );
        let outcome = platform::set_rect(window.id, target)?;
        require(
            outcome.exact(),
            &format!("exact frame write and readback {}", window.title),
        )?;
        editor.action(
            Action::Select(window.id, i != 0),
            Reference::First,
            [800, 600],
        );
    }
    editor.action(Action::Match(true, true), Reference::First, [800, 600]);
    require(
        actual(a)?.width() == actual(b)?.width() && actual(a)?.height() == actual(b)?.height(),
        "A matching visible dimensions",
    )?;
    editor.action(
        Action::Distribute(Axis::X, Some(16)),
        Reference::First,
        [800, 600],
    );
    let spacing = [actual(a)?, actual(b)?, actual(c)?];
    require(
        spacing[1].left - spacing[0].right == 16 && spacing[2].left - spacing[1].right == 16,
        "C verified 16 px visible gaps",
    )?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    require(actual(b)?.left != spacing[1].left, "I undo actual movement")?;
    editor.action(Action::Redo, Reference::First, [800, 600]);
    require(actual(b)? == spacing[1], "I redo actual movement")?;
    editor.action(Action::Select(a.id, false), Reference::First, [800, 600]);
    editor.action(
        Action::Set {
            x: Some(x + 10),
            y: Some(y + 5),
            w: Some(290),
            h: Some(207),
        },
        Reference::First,
        [800, 600],
    );
    require(
        actual(a)? == Rect::new(x + 10, y + 5, 290, 207),
        "E precise X, Y, width and height",
    )?;
    require(
        matches!(
            platform::set_rect(fixed.id, Rect::new(x, y, 420, 280)),
            Err(WindowError::FixedSize)
        ),
        "H fixed-size window rejected",
    )?;
    editor.refresh();
    editor.action(Action::Select(a.id, false), Reference::First, [800, 600]);
    let before_move = actual(a)?;
    let anchor = before_move.center();
    let neighbor = actual(b)?;
    let raw_move = Point {
        x: anchor.x + neighbor.left - before_move.right + 5,
        y: anchor.y,
    };
    require(
        editor.down(anchor, false, false, 1.0),
        "B started native window drag",
    )?;
    editor.motion(raw_move, false, false, false);
    editor.up();
    require(
        actual(a)?.right == neighbor.left,
        "B drag snapped real visible edge to neighboring frame",
    )?;
    editor.refresh();
    editor.action(Action::Select(b.id, true), Reference::First, [800, 600]);
    let (previous_a, previous_b) = (actual(a)?, actual(b)?);
    let anchor = previous_a.center();
    let end = Point {
        x: anchor.x + 59,
        y: anchor.y + 43,
    };
    require(
        editor.down(anchor, false, false, 1.0),
        "D started group drag",
    )?;
    editor.motion(end, false, false, true);
    editor.up();
    require(
        actual(a)? == previous_a.translated(59, 43) && actual(b)? == previous_b.translated(59, 43),
        "D group moved by identical physical delta",
    )?;

    let config = Config {
        groups: vec![vec![Identity::of(a), Identity::of(b)]],
        ..Config::default()
    };
    let mut editor = Editor::new(config, String::new());
    editor.action(Action::Select(a.id, false), Reference::First, [800, 600]);
    editor.action(Action::Select(b.id, true), Reference::First, [800, 600]);
    require(
        editor.ungroup_selection() == 1 && editor.selected == [a.id],
        "Ungroup removed the group and reduced its selection to one window",
    )?;
    editor.refresh();
    let (a_start, b_start) = (actual(a)?, actual(b)?);
    let anchor = a_start.center();
    require(
        editor.down(anchor, false, false, 1.0),
        "Ungroup member can be dragged",
    )?;
    editor.motion(
        Point {
            x: anchor.x + 29,
            y: anchor.y + 36,
        },
        false,
        false,
        true,
    );
    editor.up();
    require(
        actual(a)? == a_start.translated(29, 36) && actual(b)? == b_start,
        "Moving an ungrouped window leaves its former group member in place",
    )?;

    let original = actual(a)?;
    let anchor = original.center();
    editor.refresh();
    editor.attach_worker(0);
    editor.action(Action::Select(b.id, true), Reference::First, [800, 600]);
    editor.down(anchor, false, false, 1.0);
    editor.motion(
        Point {
            x: anchor.x + 3,
            y: anchor.y + 3,
        },
        false,
        false,
        true,
    );
    editor.up();
    require(
        actual(a)? == original && editor.selected == [a.id],
        "3 DIP input selects one member without moving either window",
    )?;
    editor.down(anchor, false, false, 1.0);
    editor.motion(
        Point {
            x: anchor.x + 9,
            y: anchor.y,
        },
        false,
        false,
        true,
    );
    editor.up();
    wait_for_apply(&mut editor)?;
    require(
        actual(a)? == original.translated(9, 0),
        "gesture commits through the geometry worker",
    )?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        actual(a)? == original,
        "asynchronous undo restores actual geometry",
    )?;
    editor.config.settings.live = true;
    editor.down(anchor, false, false, 1.0);
    editor.motion(
        Point {
            x: anchor.x + 20,
            y: anchor.y,
        },
        false,
        false,
        true,
    );
    editor.cancel();
    wait_for_apply(&mut editor)?;
    require(
        actual(a)? == original,
        "live gesture cancellation restores geometry",
    )?;
    editor.action(Action::Select(b.id, true), Reference::First, [800, 600]);
    let second = actual(b)?;
    editor.action(
        Action::Distribute(Axis::X, Some(16)),
        Reference::First,
        [800, 600],
    );
    require(
        editor.has_preview() && actual(a)? == original && actual(b)? == second,
        "gap preview leaves actual windows in place",
    )?;
    editor.action(Action::ApplyPreview, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    let (left, right) = (actual(a)?, actual(b)?);
    require(
        right.left - left.right == 16 || left.left - right.right == 16,
        "preview apply verified a 16 px gap",
    )?;
    editor.action(Action::Group, Reference::First, [800, 600]);
    require(editor.config.groups.len() == 1, "group changes metadata")?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        editor.config.groups.is_empty(),
        "undo restores grouping metadata",
    )?;
    editor.action(Action::Redo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    editor.action(Action::Ungroup, Reference::First, [800, 600]);
    require(
        editor.config.groups.is_empty(),
        "ungroup clears grouping metadata",
    )?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        editor.config.groups.len() == 1,
        "undo restores an ungrouped group",
    )?;

    let mut stale = a.clone();
    stale.title = "No longer the current fixture title".into();
    let target = Rect::new(work.left + 101, work.top + 97, 310, 230);
    editor.config.layouts.push(Layout {
        version: 1,
        name: "Ambiguous fixture".into(),
        proportional: false,
        windows: vec![LayoutWindow {
            identity: Identity::of(&stale),
            rect: target,
            monitor: "Disconnected fixture display".into(),
            work,
            lock: Lock::default(),
        }],
        groups: Vec::new(),
        settings: editor.config.settings.clone(),
        shortcut: None,
    });
    editor.action(Action::Restore(0), Reference::First, [800, 600]);
    let preview = editor.view().preview.ok_or("missing restore preview")?;
    require(
        preview.frames.is_empty()
            && preview.mapping[0].candidates.contains(&b.id)
            && preview.mapping[0].monitor.contains("unavailable"),
        "preset preview requires a window choice and discloses the missing monitor",
    )?;
    editor.action(
        Action::MapPreview(0, Some(b.id)),
        Reference::First,
        [800, 600],
    );
    let b_before = actual(b)?;
    editor.action(Action::ApplyPreview, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        actual(b)? == target && actual(a)? == left,
        "preset applies the confirmed mapping only",
    )?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        actual(b)? == b_before && editor.config.groups.len() == 1,
        "preset undo restores geometry and metadata",
    )?;
    editor.action(Action::Select(a.id, false), Reference::First, [800, 600]);
    let frame = actual(a)?;
    require(
        desk_geometry::HANDLES
            .into_iter()
            .all(|h| editor.handle_at(h.point(frame), 1.0) == Some(h)),
        "all eight resize handles are hit-testable against live frame coordinates",
    )?;
    let copied = editor
        .copied_size()
        .ok_or("could not copy fixture dimensions")?;
    let target_before = Rect::new(
        work.left + 480,
        work.top + 125,
        frame.width() + 35,
        frame.height() + 25,
    );
    require(
        platform::set_rect(b.id, target_before)?.exact(),
        "prepare different clipboard target size",
    )?;
    editor.action(Action::Select(b.id, false), Reference::First, [800, 600]);
    editor.paste_size_text(&copied);
    wait_for_apply(&mut editor)?;
    let target = Rect::new(
        target_before.left,
        target_before.top,
        frame.width(),
        frame.height(),
    );
    require(
        actual(b)? == target,
        "paste copies only width and height to a live window",
    )?;
    editor.action(Action::Undo, Reference::First, [800, 600]);
    wait_for_apply(&mut editor)?;
    require(
        actual(b)? == target_before,
        "undo restores the size before paste",
    )?;

    overlay::register(Some(default_proc))?;
    let mut surface = Surface::new(work)?;
    let background = overlay::Background {
        grid_step: Some(16),
        rulers: true,
    };
    let old_mark = Rect::new(work.left + 64, work.top + 64, 4, 4);
    let new_mark = Rect::new(work.left + 96, work.top + 64, 4, 4);
    surface.present_scene(background, None, |_| {})?;
    let grid_dot = surface.diagnostic_pixel(64, 64);
    let ruler = surface.diagnostic_pixel(4, 4);
    surface.present_scene(background, Some(old_mark), |canvas| {
        canvas.fill(old_mark, WHITE)
    })?;
    require(
        surface.diagnostic_pixel(64, 64) == 0xffff_ffff,
        "dirty overlay draws the selected area",
    )?;
    surface.present_scene(background, Some(old_mark.union(new_mark)), |canvas| {
        canvas.fill(new_mark, WHITE)
    })?;
    require(
        surface.diagnostic_pixel(64, 64) == grid_dot
            && surface.diagnostic_pixel(96, 64) == 0xffff_ffff
            && surface.diagnostic_pixel(4, 4) == ruler,
        "dirty overlay restores the grid and preserves the ruler",
    )?;
    println!(
        "Layered partial updates available: {}",
        surface.supports_partial_updates()
    );
    let point = actual(a)?.center();
    let overlay_hwnd = surface.hwnd;
    // SAFETY: This only queries the foreground window; the fixture and observer are both in this desktop session.
    let before = unsafe { GetForegroundWindow() };
    surface.present(|canvas| {
        canvas.outline(actual(a).unwrap(), WHITE, 2);
        let edge = Handle(1, 1).point(actual(a).unwrap());
        canvas.fill(Rect::new(edge.x - 5, edge.y - 5, 10, 10), WHITE);
    })?;
    surface.show();
    // SAFETY: DwmFlush synchronizes composition; all queried HWNDs are opaque values.
    unsafe { DwmFlush() };
    require(
        unsafe { GetForegroundWindow() } == before,
        "overlay does not activate itself",
    )?;
    let point = POINT {
        x: point.x,
        y: point.y,
    };
    require(
        unsafe { WindowFromPoint(point) } == overlay_hwnd,
        "overlay hit test on transparent edit area",
    )?;
    if benchmark {
        let mut timings = Vec::with_capacity(120);
        for frame in 0..120 {
            let start = Instant::now();
            surface.present(|canvas| {
                editor.draw(canvas);
                canvas.outline(Rect::new(x + frame * 2, y, 340, 270), WHITE, 2);
            })?;
            timings.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        timings.sort_by(f64::total_cmp);
        println!(
            "Overlay render + submission (120 samples): p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
            timings[59], timings[113], timings[119]
        );
        let mut composition = Vec::with_capacity(30);
        for index in 0..30 {
            let start = Instant::now();
            surface.present(|canvas| {
                editor.draw(canvas);
                canvas.outline(Rect::new(x + index * 3, y, 340, 270), WHITE, 2);
            })?;
            // SAFETY: This waits for the compositor submission on this test thread only.
            if unsafe { DwmFlush() } < 0 {
                return Err("DwmFlush failed during benchmark".into());
            }
            composition.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        composition.sort_by(f64::total_cmp);
        println!(
            "Render through DWM barrier (30 samples): p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
            composition[14], composition[28], composition[29]
        );
        benchmark_pacing(&mut surface, &editor)?;
    }
    drop(surface);
    require(
        unsafe { IsWindow(overlay_hwnd) } == 0 && unsafe { WindowFromPoint(point) } != overlay_hwnd,
        "F overlay HWND and edit hit surface removed",
    )?;
    Ok(())
}

fn benchmark_pacing(surface: &mut Surface, editor: &Editor) -> Result<(), Box<dyn Error>> {
    use crate::frame_timer::FrameTimer;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    let mut timer = FrameTimer::new()?;
    for (fps, grid) in [(30, false), (60, false), (120, false), (120, true)] {
        timer.reset();
        let mut intervals = Vec::with_capacity(59);
        let mut previous = None;
        let mut longest_render = Duration::ZERO;
        for index in 0..60 {
            timer.arm(fps)?;
            // SAFETY: This diagnostic owns the timer and caps the wait.
            if unsafe { WaitForSingleObject(timer.handle(), 1000) } != WAIT_OBJECT_0 {
                return Err("frame timer did not signal during paced benchmark".into());
            }
            let start = Instant::now();
            timer.begin_frame();
            if let Some(previous) = previous.replace(start) {
                intervals.push(start.duration_since(previous).as_secs_f64() * 1000.0);
            }
            surface.present(|canvas| {
                if grid {
                    canvas.draw_grid(16, 1, 0x005c_4261);
                }
                editor.draw(canvas);
                let area = canvas.area();
                canvas.outline(
                    Rect::new(area.left + index * 4, area.top + 100, 430, 240),
                    WHITE,
                    2,
                );
            })?;
            longest_render = longest_render.max(start.elapsed());
        }
        let measured_fps = 1000.0 * intervals.len() as f64 / intervals.iter().sum::<f64>();
        intervals.sort_by(f64::total_cmp);
        println!(
            "Paced {fps} FPS{}: {:.2} submissions/s, interval p50 {:.3} ms, p95 {:.3} ms, longest render {:.3} ms",
            if grid { " with grid" } else { "" },
            measured_fps,
            intervals[29],
            intervals[55],
            longest_render.as_secs_f64() * 1000.0
        );
    }
    Ok(())
}

pub fn benchmark_smooth() -> Result<(), Box<dyn Error>> {
    use crate::frame_timer::FrameTimer;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    overlay::register(Some(default_proc))?;
    let work = platform::monitors().first().ok_or("missing monitor")?.work;
    let mut surface = Surface::new(work)?;
    let mut timer = FrameTimer::new()?;
    let mut shown = false;
    println!(
        "Smooth benchmark: {} × {}, 60 FPS target",
        work.width(),
        work.height()
    );
    for grid in [true, false] {
        for run in 1..=3 {
            timer.reset();
            let mut samples = Vec::with_capacity(75);
            let mut late = 0;
            let mut previous_started: Option<Instant> = None;
            let mut previous_rect: Option<Rect> = None;
            for frame in 0..85 {
                timer.arm(60)?;
                // SAFETY: This local test owns the timer and bounds the wait.
                if unsafe { WaitForSingleObject(timer.handle(), 1000) } != WAIT_OBJECT_0 {
                    return Err("overlay frame timer timed out".into());
                }
                let start = Instant::now();
                timer.begin_frame();
                let left = work.left + 230 + (frame * 3) % 210;
                let top = work.top + 280;
                let rect = Rect::new(left, top, 465, 305);
                let object = Rect::new(
                    left - 14,
                    top - 12,
                    rect.width() + 28,
                    rect.height() + surface.px(32) + 12,
                );
                let damage = previous_rect.map(|previous| previous.union(object));
                previous_rect = Some(object);
                let draw = |canvas: &overlay::Canvas<'_>| {
                    let accent = 0x00fa_65aa;
                    canvas.outline(rect, accent, canvas.px(2));
                    for handle in desk_geometry::HANDLES {
                        let point = handle.point(rect);
                        let size = canvas.px(9);
                        canvas.fill(
                            Rect::new(point.x - size / 2, point.y - size / 2, size, size),
                            WHITE,
                        );
                    }
                    canvas.line(
                        Point {
                            x: rect.left,
                            y: rect.top - 10,
                        },
                        Point {
                            x: rect.right,
                            y: rect.top - 10,
                        },
                        overlay::MAGENTA,
                    );
                    canvas.label(
                        Rect::new(
                            rect.left + 10,
                            rect.bottom + 6,
                            canvas.px(110),
                            canvas.px(23),
                        ),
                        "465 × 305 px",
                        WHITE,
                    );
                };
                surface.present_scene(
                    overlay::Background {
                        grid_step: grid.then_some(16),
                        rulers: grid,
                    },
                    damage,
                    draw,
                )?;
                if !shown {
                    surface.show();
                    shown = true;
                }
                if frame >= 10 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                    if previous_started.is_some_and(|last| {
                        start.duration_since(last) > Duration::from_micros(20_833)
                    }) {
                        late += 1;
                    }
                }
                previous_started = Some(start);
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "grid/ruler={grid} run={run} p95={:.3} ms late={late}/75",
                samples[71]
            );
        }
    }
    Ok(())
}

pub fn notepad() -> Result<(), Box<dyn Error>> {
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot is unavailable")?;
    let exe = std::path::PathBuf::from(system)
        .join("System32")
        .join("notepad.exe");
    let children: Vec<_> = (0..3)
        .map(|_| Command::new(&exe).spawn().map(ChildGuard))
        .collect::<Result<_, _>>()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let windows = loop {
        let windows: Vec<_> = platform::windows()
            .into_iter()
            .filter(|w| children.iter().any(|c| c.0.id() == w.id.process()))
            .collect();
        if windows.len() == 3 {
            break windows;
        }
        if Instant::now() > deadline {
            return Err(format!(
                "Notepad exposed {} of 3 expected top-level windows",
                windows.len()
            )
            .into());
        }
        thread::sleep(Duration::from_millis(50));
    };
    let work = platform::monitors().first().ok_or("missing monitor")?.work;
    let targets: Vec<_> = windows
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                w.clone(),
                Rect::new(work.left + 40 + 436 * i as i32, work.top + 92, 420, 350),
            )
        })
        .collect();
    for result in platform::set_many(&targets) {
        require(
            result?.exact(),
            "Notepad accepted requested visible geometry",
        )?;
    }
    let measured = windows.iter().map(actual).collect::<Result<Vec<_>, _>>()?;
    require(
        measured
            .iter()
            .all(|r| r.width() == 420 && r.height() == 350),
        "A real Notepad exact matching size 420 × 350",
    )?;
    require(
        measured
            .windows(2)
            .all(|list| list[1].left - list[0].right == 16),
        "C real Notepad exact 16 px gaps",
    )?;
    println!("Observed Notepad frames: {measured:?}");
    Ok(())
}
