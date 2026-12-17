use crate::{
    config::{self, Config, Identity, Layout, LayoutWindow, Lock, Settings},
    history::{Frames, History, Preferences, Snapshot},
    overlay::{Canvas, MAGENTA, WHITE},
    platform::{self, Monitor, Window, WindowId},
};
use desk_geometry::{
    HANDLES, Handle, Point, Rect,
    arrange::{self, Axis, Edge},
    snap::{Gesture, Guide, Kind, Scene, State},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reference {
    First,
    Last,
    Largest,
    Smallest,
    Bounds,
    Monitor,
    Custom,
}
#[derive(Clone)]
pub enum Action {
    Align(Axis, Edge),
    Match(bool, bool),
    Distribute(Axis, Option<i32>),
    DistributeCenters(Axis),
    Center,
    Fit,
    Tidy(usize, i32),
    Set {
        x: Option<i32>,
        y: Option<i32>,
        w: Option<i32>,
        h: Option<i32>,
    },
    Ratio(f64),
    PlaceMonitor(usize),
    Topmost(bool),
    Lock(Lock),
    Group,
    Ungroup,
    Undo,
    Redo,
    Refresh,
    Select(WindowId, bool),
    Save(String, bool),
    Rename(usize, String),
    Duplicate(usize, String),
    Delete(usize),
    Restore(usize),
    MapPreview(usize, Option<WindowId>),
    ApplyPreview,
    CancelPreview,
    LayoutKey(usize, Option<u16>),
    Import(PathBuf),
    Export(usize, PathBuf),
    Settings(Settings),
}
#[derive(Default)]
enum Drag {
    #[default]
    None,
    Marquee {
        origin: Point,
        end: Point,
        initial: Vec<WindowId>,
        previous: Vec<WindowId>,
        threshold: i32,
    },
    Guide {
        axis: Axis,
        index: usize,
        previous: Option<i32>,
    },
    Transform(Box<Transform>),
}
struct Transform {
    anchor: Point,
    threshold: i32,
    started: bool,
    clicked: Option<WindowId>,
    previous_selection: Vec<WindowId>,
    bounds: Rect,
    before: Frames,
    preview: Frames,
    handle: Option<Handle>,
    state: State,
    guides: Vec<Guide>,
    neighbors: Vec<Rect>,
    live_sent: bool,
}
#[derive(Clone)]
pub struct View {
    pub editing: bool,
    pub windows: Vec<Window>,
    pub selected: Vec<WindowId>,
    pub monitors: Vec<Monitor>,
    pub config: Config,
    pub status: String,
    pub locks: HashMap<WindowId, Lock>,
    pub preview: Option<Preview>,
}
#[derive(Clone)]
pub struct Mapping {
    pub title: String,
    pub candidates: Vec<WindowId>,
    pub selected: Option<WindowId>,
    pub monitor: String,
}
#[derive(Clone)]
pub struct Preview {
    pub frames: Frames,
    pub mapping: Vec<Mapping>,
    layout: Option<Layout>,
    monitors: Vec<(String, Rect)>,
}

pub struct Editor {
    pub editing: bool,
    pub windows: Vec<Window>,
    pub monitors: Vec<Monitor>,
    pub selected: Vec<WindowId>,
    pub config: Config,
    groups: Vec<Vec<WindowId>>,
    locks: HashMap<WindowId, Lock>,
    history: History,
    drag: Drag,
    worker: Option<platform::GeometryWorker>,
    finishing: bool,
    preview: Option<Preview>,
    pending_preferences: Option<(Preferences, bool)>,
    storage: Option<PathBuf>,
    pub status: String,
    pub notice: Option<(String, Instant)>,
    pending_paste: Option<(i32, i32)>,
    accent_started: Option<Instant>,
    accent_selection: Vec<WindowId>,
    accent_guides: Vec<(Axis, Kind, i32)>,
}
impl Editor {
    pub fn new(config: Config, status: String) -> Self {
        let mut editor = Self {
            editing: false,
            windows: Vec::new(),
            monitors: Vec::new(),
            selected: Vec::new(),
            config,
            groups: Vec::new(),
            locks: HashMap::new(),
            history: History::default(),
            drag: Drag::None,
            worker: None,
            finishing: false,
            preview: None,
            pending_preferences: None,
            storage: None,
            status,
            notice: None,
            pending_paste: None,
            accent_started: None,
            accent_selection: Vec::new(),
            accent_guides: Vec::new(),
        };
        editor.refresh();
        editor
    }
    pub fn view(&self) -> View {
        View {
            editing: self.editing,
            windows: self.windows.clone(),
            selected: self.selected.clone(),
            monitors: self.monitors.clone(),
            config: self.config.clone(),
            status: self.status.clone(),
            locks: self.locks.clone(),
            preview: self.preview.clone(),
        }
    }
    pub fn refresh(&mut self) {
        self.refresh_scene();
    }
    pub fn refresh_scene(&mut self) -> (bool, bool) {
        let selected_geometry = |editor: &Self| {
            editor
                .selected
                .iter()
                .filter_map(|id| {
                    editor
                        .windows
                        .iter()
                        .find(|window| window.id == *id)
                        .map(|w| (*id, w.rect, editor.lock(*id)))
                })
                .collect::<Vec<_>>()
        };
        let previous = selected_geometry(self);
        let grouped_before = self.selection_is_group();
        let windows = platform::windows();
        let monitors = platform::monitors();
        let display_changed = monitors != self.monitors;
        let list_changed = display_changed || windows != self.windows;
        self.windows = windows;
        self.monitors = monitors;
        self.selected
            .retain(|id| self.windows.iter().any(|w| w.id == *id));
        self.groups = self
            .config
            .groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .filter_map(|identity| identity.resolve(&self.windows).map(|w| w.id))
                    .collect()
            })
            .collect();
        self.locks = self
            .config
            .locks
            .iter()
            .filter_map(|(identity, lock)| identity.resolve(&self.windows).map(|w| (w.id, *lock)))
            .collect();
        let selection_changed =
            previous != selected_geometry(self) || grouped_before != self.selection_is_group();
        (
            display_changed || selection_changed,
            list_changed || selection_changed,
        )
    }
    fn selection_is_group(&self) -> bool {
        self.selected.len() > 1
            && self.groups.iter().any(|group| {
                group.len() == self.selected.len()
                    && group.iter().all(|id| self.selected.contains(id))
            })
    }
    pub fn dragging(&self) -> bool {
        !matches!(self.drag, Drag::None)
    }
    pub fn has_preview(&self) -> bool {
        self.preview.is_some()
    }
    pub fn applying(&self) -> bool {
        self.finishing
    }
    pub fn update_accent(&mut self, enabled: bool) -> bool {
        if !enabled {
            self.accent_started = None;
            return false;
        }
        let guides = match &self.drag {
            Drag::Transform(drag) => drag.guides.as_slice(),
            _ => &[],
        };
        let key = |guide: &Guide| (guide.axis, guide.kind, guide.coordinate);
        let changed = self.accent_selection != self.selected
            || self
                .accent_guides
                .iter()
                .copied()
                .ne(guides.iter().map(key));
        if changed {
            self.accent_selection.clone_from(&self.selected);
            self.accent_guides.clear();
            self.accent_guides.extend(guides.iter().map(key));
            if !self.selected.is_empty() {
                self.accent_started = Some(Instant::now());
            }
        }
        self.accent_started
            .is_some_and(|started| started.elapsed() < Duration::from_millis(140))
    }
    pub fn expire_notice(&mut self) -> bool {
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, expires)| *expires <= Instant::now())
        {
            self.notice = None;
            true
        } else {
            false
        }
    }
    pub fn motion_area(&self, padding: i32) -> Option<Rect> {
        let rect = match &self.drag {
            Drag::Transform(drag) => {
                let bounds = self.bounds()?;
                drag.guides.iter().fold(bounds, |damage, guide| {
                    damage.union(guide_damage(guide, bounds))
                })
            }
            Drag::Marquee { origin, end, .. } => Rect::from_points(*origin, *end),
            _ => return None,
        };
        Some(Rect {
            left: rect.left - padding,
            top: rect.top - padding,
            right: rect.right + padding,
            bottom: rect.bottom + padding,
        })
    }
    pub fn attach_worker(&mut self, controller: usize) {
        self.worker = Some(platform::GeometryWorker::new(controller));
    }
    pub fn set_storage(&mut self, path: PathBuf) {
        self.storage = Some(path);
    }
    pub fn geometry_ready(&mut self) {
        let results: Vec<_> = self
            .worker
            .as_ref()
            .into_iter()
            .flat_map(|worker| worker.results())
            .collect();
        for outcome in results {
            for &(id, rect) in &outcome.actual {
                if let Some(window) = self.windows.iter_mut().find(|w| w.id == id) {
                    window.rect = rect;
                }
            }
            if let Some(before) = outcome.before {
                self.finishing = false;
                self.status = outcome.status;
                if let Some((width, height)) = self.pending_paste.take() {
                    let count = outcome
                        .actual
                        .iter()
                        .filter(|(_, frame)| frame.width() == width && frame.height() == height)
                        .count();
                    if count != 0 {
                        self.show_notice(
                            format!("Pasted {width} × {height} px · {count}"),
                            Duration::from_secs(1),
                        );
                    }
                }
                let preferences = self.pending_preferences.take().and_then(|(next, record)| {
                    let previous = Preferences::capture(&self.config);
                    next.clone().restore(&mut self.config);
                    self.save();
                    self.refresh();
                    record.then_some((previous, next))
                });
                self.history
                    .record_with_preferences(before, outcome.actual, preferences);
            }
        }
    }
    pub fn handle_at(&self, point: Point, scale: f32) -> Option<Handle> {
        let bounds = self.bounds()?;
        let radius = (8.0 * scale).round() as i32;
        HANDLES.into_iter().find(|handle| {
            let at = handle.point(bounds);
            (at.x - point.x).abs() <= radius && (at.y - point.y).abs() <= radius
        })
    }
    fn bounds(&self) -> Option<Rect> {
        if let Drag::Transform(drag) = &self.drag {
            return drag
                .preview
                .iter()
                .map(|(_, rect)| *rect)
                .reduce(Rect::union);
        }
        self.selected
            .iter()
            .filter_map(|id| self.windows.iter().find(|w| w.id == *id).map(|w| w.rect))
            .reduce(Rect::union)
    }
    fn selected_frames(&self) -> Frames {
        self.selected
            .iter()
            .filter_map(|id| platform::current(*id).map(|w| (*id, w.rect)))
            .collect()
    }
    pub fn copy_size(&mut self, owner: windows_sys::Win32::Foundation::HWND) {
        let Some(size) = self.copied_size() else {
            self.status = "Select a window to copy its size".into();
            return;
        };
        let result = clipboard_win::Clipboard::new_for(owner).and_then(|_clipboard| {
            clipboard_win::set(clipboard_win::formats::Unicode, size.as_str())
        });
        match result {
            Ok(()) => {
                self.status.clear();
                self.show_notice(format!("Copied {size} px"), Duration::from_secs(1));
            }
            Err(error) => self.status = format!("Could not copy window size · {error}"),
        }
    }
    pub(crate) fn copied_size(&self) -> Option<String> {
        let frame = self
            .selected
            .iter()
            .find_map(|&id| platform::current(id).map(|w| w.rect))?;
        Some(format!("{} × {}", frame.width(), frame.height()))
    }
    pub fn paste_size(&mut self) {
        if self.finishing || self.dragging() || self.has_preview() {
            return;
        }
        if self.selected.is_empty() {
            self.status = "Select a window to paste its size".into();
            return;
        }
        match clipboard_win::get_clipboard_string() {
            Ok(text) => self.paste_size_text(&text),
            Err(error) => self.status = format!("Could not read a window size · {error}"),
        }
    }
    pub(crate) fn paste_size_text(&mut self, text: &str) {
        let Some((width, height)) = parse_size(text) else {
            self.status = "Clipboard does not contain a size such as 800 × 600".into();
            return;
        };
        self.action(
            Action::Set {
                x: None,
                y: None,
                w: Some(width),
                h: Some(height),
            },
            Reference::First,
            [800, 600],
        );
        if self.finishing {
            self.pending_paste = Some((width, height));
        }
    }
    fn show_notice(&mut self, label: String, duration: Duration) {
        self.notice = Some((label, Instant::now() + duration));
    }
    fn select(&mut self, id: WindowId, toggle: bool, individual: bool) {
        let ids = if individual {
            None
        } else {
            self.groups.iter().find(|group| group.contains(&id))
        };
        let ids = ids.map_or_else(|| vec![id], Clone::clone);
        if toggle && self.selected.contains(&id) {
            self.selected.retain(|candidate| !ids.contains(candidate));
        } else {
            if !toggle {
                self.selected.clear();
            }
            for id in ids {
                if !self.selected.contains(&id) {
                    self.selected.push(id);
                }
            }
        }
    }
    pub fn select_all(&mut self) {
        self.selected = self.windows.iter().map(|w| w.id).collect();
    }
    pub fn select_for_properties(&mut self, point: Point) -> bool {
        let Some(id) = self.window_at(point) else {
            return false;
        };
        if !self.selected.contains(&id) {
            self.select(id, false, true);
        }
        true
    }
    fn window_at(&self, point: Point) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|window| window.rect.contains(point))
            .map(|window| window.id)
    }
    fn save(&mut self) {
        let Some(path) = &self.storage else {
            return;
        };
        if let Err(error) = self
            .config
            .validate()
            .and_then(|_| config::save(path, &self.config))
        {
            self.status = error.to_string();
        }
    }
    fn lock(&self, id: WindowId) -> Lock {
        self.locks.get(&id).copied().unwrap_or_default()
    }
    fn constrained(&self, id: WindowId, old: Rect, new: Rect) -> Rect {
        let lock = self.lock(id);
        Rect::new(
            if lock.position { old.left } else { new.left },
            if lock.position { old.top } else { new.top },
            if lock.size { old.width() } else { new.width() },
            if lock.size {
                old.height()
            } else {
                new.height()
            },
        )
    }
    fn apply(&mut self, requests: &Frames, report: bool) -> Frames {
        let mut result = Vec::with_capacity(requests.len());
        let mut issues = Vec::new();
        let mut frames = Vec::with_capacity(requests.len());
        for &(id, rect) in requests {
            let Some(initial) = platform::current(id) else {
                issues.push("A window is no longer available".into());
                continue;
            };
            frames.push((initial, rect));
        }
        let outcomes = platform::set_many(&frames);
        for ((initial, _), outcome) in frames.into_iter().zip(outcomes) {
            let id = initial.id;
            match outcome {
                Ok(readback) => {
                    if !readback.exact() {
                        issues.push(format!(
                            "{} returned {:?} for requested {:?}",
                            initial.title, readback.actual, readback.requested
                        ));
                    }
                    result.push((id, readback.actual));
                    if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
                        w.rect = readback.actual;
                    }
                }
                Err(e) => {
                    issues.push(format!("{}: {}", initial.title, e));
                    result.push((id, initial.rect));
                }
            }
        }
        if report {
            self.status = if issues.is_empty() {
                format!("Verified {} window frame(s)", result.len())
            } else {
                for issue in &issues {
                    tracing::warn!("{issue}");
                }
                format!(
                    "{} of {} frame(s) need attention. {}",
                    issues.len(),
                    requests.len(),
                    issues[0]
                )
            };
        }
        result
    }
    fn command_frames(&mut self, before: Frames, desired: Vec<Rect>) {
        let requested = before
            .iter()
            .zip(&desired)
            .map(|(&(id, old), &new)| (id, self.constrained(id, old, new)))
            .collect();
        self.commit_frames(before, requested, None);
    }
    fn commit_frames(
        &mut self,
        before: Frames,
        requested: Frames,
        preferences: Option<Preferences>,
    ) {
        if let Some(worker) = &self.worker {
            self.finishing = worker.finish(requested, before);
            if self.finishing {
                self.status = "Waiting for window frame verification…".into();
                self.pending_preferences = preferences.map(|next| (next, true));
            } else {
                self.status = "Geometry worker unavailable".into();
            }
        } else {
            let after = self.apply(&requested, true);
            let preferences = preferences.map(|next| {
                let previous = Preferences::capture(&self.config);
                next.clone().restore(&mut self.config);
                self.refresh();
                (previous, next)
            });
            self.history
                .record_with_preferences(before, after, preferences);
        }
    }
    fn replay(&mut self, snapshot: Snapshot) {
        if let Some(worker) = &self.worker {
            self.finishing = worker.finish(snapshot.frames, Vec::new());
            if self.finishing {
                self.status = "Waiting for window frame verification…".into();
                self.pending_preferences = snapshot.preferences.map(|next| (next, false));
            } else {
                self.status = "Geometry worker unavailable".into();
            }
        } else {
            self.apply(&snapshot.frames, true);
            if let Some(preferences) = snapshot.preferences {
                preferences.restore(&mut self.config);
                self.save();
                self.refresh();
            }
        }
    }
    fn monitor_snapshot(&self) -> Vec<(String, Rect)> {
        self.monitors
            .iter()
            .map(|m| (m.name.clone(), m.work))
            .collect()
    }
    fn preview_layout(&mut self, index: usize) {
        let Some(layout) = self.config.layouts.get(index).cloned() else {
            return;
        };
        self.refresh();
        let mut used = std::collections::HashSet::new();
        let mapping = layout
            .windows
            .iter()
            .map(|entry| {
                let candidates = entry
                    .identity
                    .candidates(&self.windows)
                    .map(|w| w.id)
                    .collect();
                let selected = entry
                    .identity
                    .resolve(&self.windows)
                    .map(|w| w.id)
                    .filter(|id| used.insert(*id));
                let monitor = if self.monitors.iter().any(|m| m.name == entry.monitor) {
                    entry.monitor.clone()
                } else {
                    let replacement = platform::work_at(&self.monitors, entry.rect.center())
                        .map_or("No display", |m| m.name.as_str());
                    format!("{} unavailable → {replacement}", entry.monitor)
                };
                Mapping {
                    title: entry.identity.title().into(),
                    candidates,
                    selected,
                    monitor,
                }
            })
            .collect();
        let mut preview = Preview {
            frames: Vec::new(),
            mapping,
            layout: Some(layout),
            monitors: self.monitor_snapshot(),
        };
        preview.make_layout_frames(&self.monitors);
        self.preview = Some(preview);
    }
    fn confirm_preview(&mut self) {
        let Some(preview) = self.preview.take() else {
            return;
        };
        self.monitors = platform::monitors();
        if preview.monitors != self.monitor_snapshot() {
            self.status = "Displays changed. Open a new preview to verify the targets.".into();
            return;
        }
        let before: Frames = preview
            .frames
            .iter()
            .filter_map(|(id, _)| platform::current(*id).map(|w| (*id, w.rect)))
            .collect();
        if before.is_empty() {
            self.status = "No available windows in the preview.".into();
            return;
        }
        let preferences = preview.layout.map(|layout| {
            let selected: Vec<_> = preview
                .mapping
                .iter()
                .zip(&layout.windows)
                .filter_map(|(row, entry)| {
                    let window = platform::current(row.selected?)?;
                    let mut identity = Identity::of(&window);
                    let cached = self.windows.iter().find(|w| w.id == window.id);
                    if let Some(cached) = cached {
                        identity = Identity::of(cached);
                    }
                    Some((&entry.identity, identity, entry.lock))
                })
                .collect();
            let groups = layout
                .groups
                .iter()
                .filter_map(|group| {
                    let mapped: Vec<_> = group
                        .iter()
                        .filter_map(|identity| {
                            let mut matches =
                                selected.iter().filter(|(old, _, _)| *old == identity);
                            let (_, new, _) = matches.next()?;
                            matches.next().is_none().then(|| new.clone())
                        })
                        .collect();
                    (mapped.len() >= 2).then_some(mapped)
                })
                .collect();
            let mut settings = layout.settings;
            settings.animations = self.config.settings.animations;
            settings.fps_limit = self.config.settings.fps_limit;
            settings.shortcut_mods = self.config.settings.shortcut_mods;
            settings.shortcut_key = self.config.settings.shortcut_key;
            Preferences {
                groups,
                locks: selected
                    .into_iter()
                    .filter(|(_, _, lock)| lock.position || lock.size)
                    .map(|(_, id, lock)| (id, lock))
                    .collect(),
                settings,
            }
        });
        self.commit_frames(before, preview.frames, preferences);
    }
    fn matching_identity(&self, ids: &[WindowId]) -> Vec<Identity> {
        ids.iter()
            .filter_map(|id| {
                self.windows
                    .iter()
                    .find(|w| w.id == *id && !w.exe.is_empty())
            })
            .map(Identity::of)
            .collect()
    }
    pub(crate) fn ungroup_selection(&mut self) -> usize {
        let identities = self.matching_identity(&self.selected);
        let mut dissolved = Vec::new();
        let before = self.config.groups.len();
        let mut resolved = self.groups.iter();
        self.config.groups.retain(|group| {
            let members = resolved.next().map_or(&[][..], Vec::as_slice);
            let selected = members.iter().any(|id| self.selected.contains(id))
                || group.iter().any(|identity| identities.contains(identity));
            if selected {
                dissolved.extend_from_slice(members);
            }
            !selected
        });
        let count = before - self.config.groups.len();
        if count > 0 {
            let anchor = self
                .selected
                .iter()
                .find(|id| dissolved.contains(id))
                .copied();
            self.selected.retain(|id| !dissolved.contains(id));
            if self.selected.is_empty()
                && let Some(anchor) = anchor
            {
                self.selected.push(anchor);
            }
            self.status = format!("Ungrouped {count} group(s)");
        } else {
            self.status = "No groups in the current selection".into();
        }
        count
    }
    pub fn action(&mut self, action: Action, reference: Reference, custom: [i32; 2]) {
        if (self.finishing || self.dragging())
            && !matches!(action, Action::Refresh | Action::CancelPreview)
        {
            return;
        }
        match action {
            Action::Undo => {
                if let Some(snapshot) = self.history.undo() {
                    self.replay(snapshot);
                }
            }
            Action::Redo => {
                if let Some(snapshot) = self.history.redo() {
                    self.replay(snapshot);
                }
            }
            Action::Refresh => self.refresh(),
            Action::Select(id, toggle) => self.select(id, toggle, true),
            Action::Settings(settings) => {
                let previous = self.config.settings.clone();
                self.config.settings = settings;
                if let Err(error) = self.config.validate() {
                    self.config.settings = previous;
                    self.status = error.to_string();
                } else {
                    self.save();
                }
            }
            Action::Lock(lock) => {
                let ids = self.matching_identity(&self.selected);
                self.config.locks.retain(|(id, _)| !ids.contains(id));
                self.config
                    .locks
                    .extend(ids.into_iter().map(|id| (id, lock)));
                self.save();
                self.refresh();
            }
            Action::Topmost(enabled) => {
                for id in &self.selected {
                    if let Err(error) = platform::set_topmost(*id, enabled) {
                        self.status = error.to_string();
                    }
                }
                self.refresh();
            }
            Action::Group => {
                if self.selected.len() < 2 {
                    return;
                }
                let ids = self.matching_identity(&self.selected);
                if ids.len() != self.selected.len() {
                    self.status = "A selected window has no persistent identity".into();
                    return;
                }
                let before = Preferences::capture(&self.config);
                self.config
                    .groups
                    .iter_mut()
                    .for_each(|group| group.retain(|id| !ids.contains(id)));
                self.config.groups.retain(|group| group.len() >= 2);
                self.config.groups.push(ids);
                self.history.record_with_preferences(
                    Vec::new(),
                    Vec::new(),
                    Some((before, Preferences::capture(&self.config))),
                );
                self.save();
                self.refresh();
            }
            Action::Ungroup => {
                let before = Preferences::capture(&self.config);
                if self.ungroup_selection() > 0 {
                    self.history.record_with_preferences(
                        Vec::new(),
                        Vec::new(),
                        Some((before, Preferences::capture(&self.config))),
                    );
                    self.save();
                    self.refresh();
                }
            }
            Action::Save(name, proportional) => {
                self.refresh();
                let windows = self
                    .windows
                    .iter()
                    .filter_map(|w| {
                        if w.exe.is_empty() || w.maximized {
                            return None;
                        }
                        let monitor = platform::work_at(&self.monitors, w.rect.center())?;
                        Some(LayoutWindow {
                            identity: Identity::of(w),
                            rect: w.rect,
                            monitor: monitor.name.clone(),
                            work: monitor.work,
                            lock: self.lock(w.id),
                        })
                    })
                    .collect();
                self.insert_layout(Layout {
                    version: 1,
                    name,
                    proportional,
                    windows,
                    groups: self.config.groups.clone(),
                    settings: self.config.settings.clone(),
                    shortcut: None,
                });
            }
            Action::Duplicate(index, name) => {
                if let Some(mut layout) = self.config.layouts.get(index).cloned() {
                    layout.name = name;
                    layout.shortcut = None;
                    self.insert_layout(layout);
                }
            }
            Action::Rename(index, name) => {
                if let Some(layout) = self.config.layouts.get_mut(index) {
                    if !name.trim().is_empty() && name.len() <= 120 {
                        layout.name = name;
                        self.save();
                    } else {
                        self.status = "Enter a layout name from 1 to 120 bytes".into();
                    }
                }
            }
            Action::Delete(index) => {
                if index < self.config.layouts.len() {
                    self.config.layouts.remove(index);
                    self.save();
                }
            }
            Action::LayoutKey(index, key) => {
                if key.is_some()
                    && self
                        .config
                        .layouts
                        .iter()
                        .enumerate()
                        .any(|(i, l)| i != index && l.shortcut == key)
                {
                    self.status = "That layout shortcut is already in use".into();
                } else if let Some(layout) = self.config.layouts.get_mut(index) {
                    layout.shortcut = key;
                    self.save();
                }
            }
            Action::Import(path) => match config::read::<Layout>(&path) {
                Ok(mut layout) => {
                    layout.shortcut = None;
                    self.insert_layout(layout);
                }
                Err(error) => self.status = error.to_string(),
            },
            Action::Export(index, path) => {
                if let Some(layout) = self.config.layouts.get(index) {
                    match config::save(&path, layout) {
                        Ok(()) => self.status = "Layout exported".into(),
                        Err(error) => self.status = error.to_string(),
                    }
                }
            }
            Action::Restore(index) => self.preview_layout(index),
            Action::MapPreview(row, id) => {
                if let Some(preview) = &mut self.preview
                    && preview
                        .mapping
                        .get(row)
                        .is_some_and(|mapping| id.is_none_or(|id| mapping.candidates.contains(&id)))
                {
                    if id.is_some() {
                        for mapping in &mut preview.mapping {
                            if mapping.selected == id {
                                mapping.selected = None;
                            }
                        }
                    }
                    preview.mapping[row].selected = id;
                    preview.make_layout_frames(&self.monitors);
                }
            }
            Action::ApplyPreview => self.confirm_preview(),
            Action::CancelPreview => {
                self.preview = None;
            }
            arrangement => self.arrange(arrangement, reference, custom),
        }
    }
    fn insert_layout(&mut self, layout: Layout) {
        if self.config.layouts.len() >= 128 {
            self.status = "Layout library is full".into();
            return;
        }
        match layout.validate() {
            Ok(()) => {
                self.config.layouts.push(layout);
                self.save();
            }
            Err(error) => self.status = error.to_string(),
        }
    }
    fn arrange(&mut self, action: Action, reference: Reference, custom: [i32; 2]) {
        let requires_preview = matches!(
            action,
            Action::Distribute(..) | Action::DistributeCenters(..) | Action::Tidy(..)
        );
        let frames = self.selected_frames();
        let rects: Vec<_> = frames.iter().map(|&(_, r)| r).collect();
        let Some(bounds) = rects.iter().copied().reduce(Rect::union) else {
            return;
        };
        let work = platform::work_at(&self.monitors, bounds.center()).map_or(bounds, |m| m.work);
        let by_area = |r: &&Rect| i64::from(r.width()) * i64::from(r.height());
        let reference = match reference {
            Reference::First => rects[0],
            Reference::Last => *rects.last().unwrap(),
            Reference::Largest => *rects.iter().max_by_key(by_area).unwrap(),
            Reference::Smallest => *rects.iter().min_by_key(by_area).unwrap(),
            Reference::Bounds => bounds,
            Reference::Monitor => work,
            Reference::Custom => Rect::new(
                bounds.left,
                bounds.top,
                custom[0].clamp(1, 32768),
                custom[1].clamp(1, 32768),
            ),
        };
        let targets = match action {
            Action::Align(axis, edge) => arrange::align(&rects, axis, edge, reference),
            Action::Match(width, height) => arrange::equal_size(&rects, reference, width, height),
            Action::Distribute(axis, gap) => {
                arrange::distribute(&rects, axis, gap.map(|g| g.clamp(0, 1024)))
            }
            Action::DistributeCenters(axis) => arrange::distribute_centers(&rects, axis),
            Action::Center => rects
                .iter()
                .map(|r| {
                    let offset = work.center();
                    r.translated(offset.x - bounds.center().x, offset.y - bounds.center().y)
                })
                .collect(),
            Action::Fit => rects.iter().map(|&r| r.fit(work)).collect(),
            Action::Tidy(columns, gap) => arrange::tidy(&rects, work, columns, gap),
            Action::Set { x, y, w, h } => rects
                .iter()
                .map(|r| {
                    Rect::new(
                        x.unwrap_or(r.left),
                        y.unwrap_or(r.top),
                        w.unwrap_or(r.width()),
                        h.unwrap_or(r.height()),
                    )
                })
                .collect(),
            Action::Ratio(ratio) => rects
                .iter()
                .map(|r| {
                    Rect::new(
                        r.left,
                        r.top,
                        r.width(),
                        (f64::from(r.width()) / ratio.clamp(0.01, 100.0))
                            .round()
                            .clamp(1.0, 65_535.0) as i32,
                    )
                })
                .collect(),
            Action::PlaceMonitor(index) => {
                let Some(monitor) = self.monitors.get(index) else {
                    return;
                };
                rects
                    .iter()
                    .map(|r| {
                        r.translated(monitor.work.left - work.left, monitor.work.top - work.top)
                            .fit(monitor.work)
                    })
                    .collect()
            }
            _ => return,
        };
        if requires_preview && self.worker.is_some() {
            let targets = frames
                .iter()
                .zip(targets)
                .map(|(&(id, old), target)| (id, self.constrained(id, old, target)))
                .collect();
            self.preview = Some(Preview {
                frames: targets,
                mapping: Vec::new(),
                layout: None,
                monitors: self.monitor_snapshot(),
            });
        } else {
            self.command_frames(frames, targets);
        }
    }
    fn guide_list(&mut self, axis: Axis) -> &mut Vec<i32> {
        if axis == Axis::X {
            &mut self.config.settings.vertical_guides
        } else {
            &mut self.config.settings.horizontal_guides
        }
    }
    pub fn down(&mut self, p: Point, shift: bool, ctrl: bool, scale: f32) -> bool {
        if self.finishing || self.preview.is_some() {
            return false;
        }
        let px = |x: i32| (x as f32 * scale).round() as i32;
        let threshold = px(4).max(1);
        let previous_selection = self.selected.clone();
        let work = platform::work_at(&self.monitors, p).map(|m| m.work);
        if let Some(work) = work
            && self.config.settings.rulers
            && !self.config.settings.guides_locked
        {
            let axis = if p.y < work.top + px(22) {
                Some(Axis::X)
            } else if p.x < work.left + px(22) {
                Some(Axis::Y)
            } else {
                None
            };
            if let Some(axis) = axis {
                let value = if axis == Axis::X { p.x } else { p.y };
                let guides = self.guide_list(axis);
                let index = guides.iter().position(|&g| (g - value).abs() <= px(8));
                if ctrl {
                    if let Some(index) = index {
                        guides.remove(index);
                        self.save();
                    }
                    return false;
                }
                if let Some(index) = index {
                    self.drag = Drag::Guide {
                        axis,
                        index,
                        previous: Some(guides[index]),
                    };
                    return true;
                }
                if guides.len() < 256 {
                    guides.push(value);
                    self.drag = Drag::Guide {
                        axis,
                        index: guides.len() - 1,
                        previous: None,
                    };
                    return true;
                }
                return false;
            }
        }
        let current = self.bounds();
        let handle = self.handle_at(p, scale);
        let mut clicked = None;
        if let (Some(bounds), Some(work)) = (current, work) {
            let buttons = toolbar(bounds, work, px(1), scale);
            if let Some((_, _, action)) = buttons.into_iter().find(|(r, _, _)| r.contains(p)) {
                self.action(action, Reference::First, [800, 600]);
                return false;
            }
        }
        if handle.is_none() {
            if let Some(id) = self.window_at(p) {
                if shift || ctrl {
                    self.select(id, true, ctrl);
                    return false;
                }
                clicked = Some(id);
                if !self.selected.contains(&id) {
                    self.select(id, false, false);
                }
            } else {
                let initial = if shift || ctrl {
                    self.selected.clone()
                } else {
                    Vec::new()
                };
                self.selected.clone_from(&initial);
                self.drag = Drag::Marquee {
                    origin: p,
                    end: p,
                    initial,
                    previous: previous_selection,
                    threshold,
                };
                return true;
            }
        }
        let before = self.selected_frames();
        if before.is_empty() {
            return false;
        }
        let bounds = before.iter().map(|&(_, r)| r).reduce(Rect::union).unwrap();
        let neighbors = self
            .windows
            .iter()
            .filter(|w| !self.selected.contains(&w.id))
            .map(|w| w.rect)
            .collect();
        self.drag = Drag::Transform(Box::new(Transform {
            anchor: p,
            threshold,
            clicked,
            previous_selection,
            started: false,
            bounds,
            preview: before.clone(),
            before,
            handle,
            state: State::default(),
            guides: Vec::new(),
            neighbors,
            live_sent: false,
        }));
        true
    }
    pub fn motion(&mut self, p: Point, shift: bool, center: bool, bypass: bool) {
        let mut drag = std::mem::take(&mut self.drag);
        match &mut drag {
            Drag::None => {}
            Drag::Marquee {
                origin,
                end,
                threshold,
                ..
            } => {
                if moved(*origin, p, *threshold) || *end != *origin {
                    *end = p;
                }
            }
            Drag::Guide { axis, index, .. } => {
                let value = if *axis == Axis::X { p.x } else { p.y };
                if let Some(guide) = self.guide_list(*axis).get_mut(*index) {
                    *guide = value;
                }
            }
            Drag::Transform(d) => {
                d.started |= moved(d.anchor, p, d.threshold);
                if !d.started {
                    self.drag = drag;
                    return;
                }
                let dx = p.x - d.anchor.x;
                let dy = p.y - d.anchor.y;
                let aspect = shift || self.config.settings.aspect;
                let raw = match d.handle {
                    Some(h) => h.resize(d.bounds, dx, dy, center, aspect),
                    None => d.bounds.translated(dx, dy),
                };
                let work = platform::work_at(&self.monitors, p).map_or(d.bounds, |m| m.work);
                let (snapped, guides) = if dx == 0 && dy == 0 {
                    (d.bounds, Vec::new())
                } else {
                    d.state.snap(
                        raw,
                        Scene {
                            neighbors: &d.neighbors,
                            work,
                            vertical_guides: &self.config.settings.vertical_guides,
                            horizontal_guides: &self.config.settings.horizontal_guides,
                        },
                        &self.config.settings.snap,
                        Gesture {
                            handle: d.handle,
                            centered: center,
                            aspect,
                            bypass,
                        },
                    )
                };
                d.guides = guides;
                d.preview.clear();
                for &(id, old) in &d.before {
                    let proposed = if d.handle.is_some() {
                        old.remap(d.bounds, snapped)
                    } else {
                        old.translated(snapped.left - d.bounds.left, snapped.top - d.bounds.top)
                    };
                    d.preview.push((id, self.constrained(id, old, proposed)));
                }
                if d.preview
                    .iter()
                    .map(|&(_, frame)| frame)
                    .reduce(Rect::union)
                    != Some(snapped)
                {
                    d.guides.clear();
                }
                if self.config.settings.live
                    && let Some(worker) = &self.worker
                {
                    d.live_sent |= worker.preview(&d.preview);
                }
            }
        }
        self.drag = drag;
    }
    pub fn up(&mut self) {
        match std::mem::take(&mut self.drag) {
            Drag::None => {}
            Drag::Marquee {
                origin,
                end,
                mut initial,
                ..
            } => {
                let area = Rect::from_points(origin, end);
                if area.valid() {
                    initial.extend(
                        self.windows
                            .iter()
                            .filter(|w| area.encloses(w.rect) && !self.selected.contains(&w.id))
                            .map(|w| w.id),
                    );
                }
                self.selected = initial;
            }
            Drag::Guide { .. } => self.save(),
            Drag::Transform(d) => {
                if !d.started {
                    if let Some(id) = d.clicked {
                        self.select(id, false, false);
                    }
                    return;
                }
                if let Some(worker) = &self.worker {
                    self.finishing = worker.finish(d.preview, d.before);
                    if self.finishing {
                        self.status = "Waiting for window frame verification…".into();
                    } else {
                        self.status = "Geometry worker unavailable".into();
                    }
                    return;
                }
                let after = self.apply(&d.preview, true);
                let before = d
                    .before
                    .into_iter()
                    .filter(|(id, _)| after.iter().any(|(actual, _)| id == actual))
                    .collect();
                self.history.record(before, after);
            }
        }
    }
    pub fn cancel(&mut self) {
        match std::mem::take(&mut self.drag) {
            Drag::Transform(d) => {
                self.selected = d.previous_selection;
                if d.live_sent
                    && let Some(worker) = &self.worker
                {
                    self.finishing = worker.finish(d.before, Vec::new());
                }
            }
            Drag::Marquee { previous, .. } => self.selected = previous,
            Drag::Guide {
                axis,
                index,
                previous,
            } => {
                let guides = self.guide_list(axis);
                if let Some(value) = previous {
                    guides[index] = value;
                } else {
                    guides.remove(index);
                }
            }
            Drag::None => {}
        }
    }
    pub fn draw(&self, canvas: &Canvas<'_>) {
        let work = canvas.area();
        let [r, g, b] = self.config.settings.accent;
        let purple = u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16);
        let highlight = self.accent_started.map_or(0.0, |start| {
            (1.0 - start.elapsed().as_secs_f32() / 0.14).clamp(0.0, 1.0) * 0.32
        });
        let polish = |color: u32| {
            let channel = |shift: u32| {
                let value = ((color >> shift) & 255) as f32;
                ((value + (255.0 - value) * highlight) as u32) << shift
            };
            channel(0) | channel(8) | channel(16)
        };
        let scale = canvas.px(96) as f32 / 96.0;
        let stroke = canvas.px(1).max(1);
        if let Some(preview) = &self.preview {
            for (_, target) in &preview.frames {
                canvas.outline(*target, MAGENTA, canvas.px(2).max(1));
            }
        }
        if self.config.settings.safe_area {
            let margin = self.config.settings.snap.margin;
            canvas.outline(
                Rect::new(
                    work.left + margin,
                    work.top + margin,
                    work.width() - 2 * margin,
                    work.height() - 2 * margin,
                ),
                purple,
                stroke,
            );
        }
        if self.config.settings.guides_visible {
            for &x in &self.config.settings.vertical_guides {
                canvas.line(
                    Point { x, y: work.top },
                    Point { x, y: work.bottom },
                    purple,
                );
            }
            for &y in &self.config.settings.horizontal_guides {
                canvas.line(
                    Point { x: work.left, y },
                    Point { x: work.right, y },
                    purple,
                );
            }
        }
        if let Drag::Marquee { origin, end, .. } = self.drag {
            canvas.outline(Rect::from_points(origin, end), purple, stroke);
        }
        if let Some(bounds) = self.bounds() {
            let grouped = self.selection_is_group();
            let group_color = if grouped { 0x00ff_b965 } else { purple };
            let member_frames = match &self.drag {
                Drag::Transform(drag) => drag.preview.clone(),
                _ => self
                    .windows
                    .iter()
                    .filter(|w| self.selected.contains(&w.id))
                    .map(|w| (w.id, w.rect))
                    .collect(),
            };
            for (id, rect) in member_frames {
                let lock = self.lock(id);
                if self.selected.len() > 1 || lock.position || lock.size {
                    canvas.outline(
                        rect,
                        if lock.position || lock.size {
                            0x004f_c7ff
                        } else {
                            group_color
                        },
                        stroke,
                    );
                }
                if lock.position || lock.size {
                    let label = match (lock.position, lock.size) {
                        (true, true) => "Position + size locked",
                        (true, false) => "Position locked",
                        _ => "Size locked",
                    };
                    canvas.label(
                        Rect::new(rect.left, rect.top, canvas.px(155), canvas.px(23)),
                        label,
                        WHITE,
                    );
                }
            }
            canvas.outline(bounds, polish(group_color), canvas.px(2).max(1));
            let size = canvas.px(9);
            for handle in HANDLES {
                let point = handle.point(bounds);
                let rect = Rect::new(point.x - size / 2, point.y - size / 2, size, size);
                canvas.fill(rect, WHITE);
                canvas.outline(rect, purple, stroke);
            }
            let y = (bounds.bottom + canvas.px(7)).min(work.bottom - canvas.px(24));
            canvas.label(
                Rect::new(
                    bounds.center().x - canvas.px(60),
                    y,
                    canvas.px(150),
                    canvas.px(23),
                ),
                &format!(
                    "{}{} × {} px",
                    if grouped { "Group · " } else { "" },
                    bounds.width(),
                    bounds.height()
                ),
                WHITE,
            );
            if matches!(self.drag, Drag::None) {
                for (rect, label, _) in toolbar(bounds, work, stroke, scale) {
                    canvas.label(rect, label, WHITE);
                }
            }
        } else if self
            .monitors
            .first()
            .is_some_and(|monitor| monitor.work == work)
        {
            canvas.label(
                Rect::new(
                    work.left + canvas.px(28),
                    work.top + canvas.px(25),
                    canvas.px(385),
                    canvas.px(25),
                ),
                "Deskframe   ·   Click a window or drag to select   ·   Esc exits",
                WHITE,
            );
        }
        if let Drag::Transform(d) = &self.drag {
            for guide in &d.guides {
                draw_guide(
                    canvas,
                    *guide,
                    d.preview
                        .iter()
                        .map(|(_, r)| *r)
                        .reduce(Rect::union)
                        .unwrap_or(d.bounds),
                    polish(MAGENTA),
                );
            }
        }
        let status = self
            .notice
            .as_ref()
            .map_or(self.status.as_str(), |(label, _)| label.as_str());
        if !status.is_empty()
            && !self.dragging()
            && self
                .monitors
                .first()
                .is_some_and(|monitor| monitor.work == work)
        {
            canvas.label(
                Rect::new(
                    work.left + canvas.px(26),
                    work.bottom - canvas.px(33),
                    canvas.px(570).min(work.width() - canvas.px(28)),
                    canvas.px(23),
                ),
                status,
                WHITE,
            );
        }
    }
    pub fn background(&self) -> crate::overlay::Background {
        crate::overlay::Background {
            grid_step: self
                .config
                .settings
                .grid
                .then_some(self.config.settings.snap.increment.max(4) as usize),
            rulers: self.config.settings.rulers,
        }
    }
}
impl Preview {
    fn make_layout_frames(&mut self, monitors: &[Monitor]) {
        if let Some(layout) = &self.layout {
            self.frames = self
                .mapping
                .iter()
                .zip(&layout.windows)
                .filter_map(|(row, entry)| {
                    row.selected.map(|id| (id, layout.target(entry, monitors)))
                })
                .collect();
        }
    }
}
fn parse_size(text: &str) -> Option<(i32, i32)> {
    let (width, height) = text.trim().split_once(['×', 'x', 'X'])?;
    let dimension = |value: &str| {
        value
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|value| (1..=65_535).contains(value))
    };
    Some((dimension(width)?, dimension(height)?))
}

fn moved(a: Point, b: Point, threshold: i32) -> bool {
    a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) >= threshold as u32
}

fn toolbar(bounds: Rect, work: Rect, stroke: i32, scale: f32) -> Vec<(Rect, &'static str, Action)> {
    let px = |x: i32| (x as f32 * scale).round() as i32;
    if !work.contains(bounds.center()) {
        return Vec::new();
    }
    let y = if bounds.top >= work.top + px(32) {
        bounds.top - px(31)
    } else {
        bounds.top + px(10)
    };
    let mut x = bounds
        .left
        .clamp(work.left, (work.right - px(285)).max(work.left));
    [
        (49, "Align", Action::Align(Axis::X, Edge::Start)),
        (56, "Match", Action::Match(true, true)),
        (55, "16 px", Action::Distribute(Axis::X, Some(16))),
        (53, "Group", Action::Group),
        (51, "Undo", Action::Undo),
    ]
    .into_iter()
    .map(|(width, label, action)| {
        let rect = Rect::new(x, y, px(width), px(23));
        x += px(width) + stroke;
        (rect, label, action)
    })
    .collect()
}
fn draw_guide(canvas: &Canvas<'_>, guide: Guide, selected: Rect, color: u32) {
    let point = |a, b| {
        if guide.axis == Axis::X {
            Point { x: a, y: b }
        } else {
            Point { x: b, y: a }
        }
    };
    if !matches!(guide.kind, Kind::Spacing | Kind::Size) {
        canvas.line(
            point(guide.coordinate, guide.span.0),
            point(guide.coordinate, guide.span.1),
            color,
        );
    }
    let perpendicular = guide.axis.other();
    let draw_measure = |a, b, c| {
        canvas.line(point(a, c), point(b, c), color);
        canvas.line(point(a, c - 4), point(a, c + 5), color);
        canvas.line(point(b, c - 4), point(b, c + 5), color);
        let label = point(a + (b - a) / 2, c);
        canvas.label(
            Rect::new(
                label.x + canvas.px(4),
                label.y + canvas.px(5),
                canvas.px(64),
                canvas.px(23),
            ),
            &format!("{} px", b - a),
            WHITE,
        );
    };
    if let Some((a, b)) = guide.measure {
        draw_measure(a, b, perpendicular.center(selected));
    }
    if let Some((a, b, c)) = guide.reference_measure {
        draw_measure(a, b, c);
    }
}

fn guide_damage(guide: &Guide, selected: Rect) -> Rect {
    let point = |a, b| {
        if guide.axis == Axis::X {
            Point { x: a, y: b }
        } else {
            Point { x: b, y: a }
        }
    };
    let mut area = Rect::from_points(
        point(guide.coordinate, guide.span.0),
        point(guide.coordinate, guide.span.1),
    );
    if let Some((a, b)) = guide.measure {
        let center = guide.axis.other().center(selected);
        area = area.union(Rect::from_points(point(a, center), point(b, center)));
    }
    if let Some((a, b, center)) = guide.reference_measure {
        area = area.union(Rect::from_points(point(a, center), point(b, center)));
    }
    area
}

#[cfg(test)]
mod clipboard_tests {
    use super::parse_size;

    #[test]
    fn accepts_dimensions_and_rejects_unrelated_or_out_of_range_text() {
        for size in ["800 × 600", "800x600", "800 X 600\r\n"] {
            assert_eq!(parse_size(size), Some((800, 600)));
        }
        for text in ["some copied text", "800x600x2", "0x600", "800x65536"] {
            assert_eq!(parse_size(text), None);
        }
    }
}
