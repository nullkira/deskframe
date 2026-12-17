use crate::{
    config::{Lock, Settings},
    editor::{Action, Reference, View},
};
use desk_geometry::{
    Point,
    arrange::{Axis, Edge},
};
use eframe::egui::{self, Color32, RichText, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, PostMessageW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, ShowWindowAsync,
};
use winit::platform::windows::EventLoopBuilderExtWindows;

pub enum Command {
    Edit,
    Action(Box<Action>, Reference, [i32; 2]),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Current,
    Properties(Point),
}
const PROPERTIES_TAB: usize = 1;

struct Shared {
    view: Mutex<Option<View>>,
    context: Mutex<Option<egui::Context>>,
    focus: Mutex<Option<Target>>,
    alive: AtomicBool,
    escape: AtomicBool,
    cancelable: AtomicBool,
    hwnd: AtomicUsize,
}
pub struct Connection {
    shared: Arc<Shared>,
    out: Receiver<Command>,
}
impl Connection {
    pub fn focus(&self, target: Target, view: View) -> bool {
        if !self.shared.alive.load(Ordering::Acquire) {
            return false;
        }
        *self.shared.view.lock().unwrap() = Some(view);
        *self.shared.focus.lock().unwrap() = Some(target);
        let hwnd = self.shared.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: The UI thread owns the HWND. This call requests a show without blocking that thread.
            unsafe { ShowWindowAsync(hwnd as _, SW_SHOWNORMAL) };
        }
        if let Some(ctx) = self.shared.context.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
        true
    }
    pub fn publish(&self, view: View) {
        *self.shared.view.lock().unwrap() = Some(view);
        if let Some(ctx) = self.shared.context.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
    }
    pub fn commands(&self) -> Vec<Command> {
        self.out.try_iter().collect()
    }
    pub fn cancel_if_focused(&self) -> bool {
        if !self.shared.cancelable.load(Ordering::Acquire) || !self.is_focused() {
            return false;
        }
        self.shared.escape.store(true, Ordering::Release);
        if let Some(ctx) = self.shared.context.lock().unwrap().as_ref() {
            ctx.request_repaint();
        }
        true
    }
    pub fn is_focused(&self) -> bool {
        let hwnd = self.shared.hwnd.load(Ordering::Acquire);
        // SAFETY: This queries the foreground HWND without accessing foreign memory.
        hwnd != 0 && unsafe { GetForegroundWindow() } as usize == hwnd
    }
}
pub fn open(hwnd: usize, message: u32, view: View, target: Target) -> Connection {
    let shared = Arc::new(Shared {
        view: Mutex::new(None),
        context: Mutex::new(None),
        focus: Mutex::new(Some(target)),
        alive: AtomicBool::new(true),
        escape: AtomicBool::new(false),
        cancelable: AtomicBool::new(false),
        hwnd: AtomicUsize::new(0),
    });
    let thread_shared = shared.clone();
    let (sender, out) = mpsc::channel();
    std::thread::spawn(move || {
        let settings = view.config.settings.clone();
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([590.0, 610.0])
                .with_min_inner_size([470.0, 480.0])
                .with_always_on_top(),
            event_loop_builder: Some(Box::new(|builder| {
                builder.with_any_thread(true);
            })),
            persist_window: false,
            centered: true,
            ..Default::default()
        };
        let done = thread_shared.clone();
        let result = eframe::run_native(
            "Deskframe",
            options,
            Box::new(move |context| {
                *thread_shared.context.lock().unwrap() = Some(context.egui_ctx.clone());
                if let Ok(handle) = context.window_handle()
                    && let RawWindowHandle::Win32(window) = handle.as_raw()
                {
                    thread_shared
                        .hwnd
                        .store(window.hwnd.get() as usize, Ordering::Release);
                }
                Ok(Box::new(Panel {
                    view,
                    shared: thread_shared,
                    sender,
                    hwnd,
                    message,
                    tab: 0,
                    reference: Reference::First,
                    custom: [800, 600],
                    gap: 16,
                    columns: 2,
                    name: String::new(),
                    proportional: false,
                    file: String::new(),
                    settings,
                    confirm_delete: None,
                    topmost: true,
                    compact: false,
                    draft: Default::default(),
                    opened_at: None,
                    focus_draft: false,
                }))
            }),
        );
        if let Err(error) = result {
            tracing::error!(%error,"opening settings panel");
        }
        *done.context.lock().unwrap() = None;
        done.hwnd.store(0, Ordering::Release);
        done.alive.store(false, Ordering::Release);
    });
    Connection { shared, out }
}
struct Panel {
    view: View,
    shared: Arc<Shared>,
    sender: Sender<Command>,
    hwnd: usize,
    message: u32,
    tab: usize,
    reference: Reference,
    custom: [i32; 2],
    gap: i32,
    columns: usize,
    name: String,
    proportional: bool,
    file: String,
    settings: Settings,
    confirm_delete: Option<usize>,
    topmost: bool,
    compact: bool,
    draft: [String; 4],
    opened_at: Option<std::time::Instant>,
    focus_draft: bool,
}
impl Panel {
    fn send(&self, command: Command) {
        if self.sender.send(command).is_ok() {
            // SAFETY: Only the registered numeric message is posted. The channel owns the Rust payload.
            unsafe { PostMessageW(self.hwnd as _, self.message, 0, 0) };
        }
    }
    fn action(&self, action: Action) {
        self.send(Command::Action(
            Box::new(action),
            self.reference,
            self.custom,
        ));
    }
    fn visual_settings(&self, ctx: &egui::Context) {
        let [r, g, b] = self.settings.accent;
        let accent = Color32::from_rgb(r, g, b);
        let mut dark = egui::Visuals::dark();
        dark.panel_fill = Color32::from_rgb(23, 21, 29);
        dark.widgets.inactive.bg_fill = Color32::from_rgb(43, 40, 52);
        dark.widgets.hovered.bg_fill = Color32::from_rgb(59, 53, 71);
        dark.selection.bg_fill = accent.gamma_multiply(0.46);
        dark.widgets.active.bg_fill = accent.gamma_multiply(0.43);
        dark.hyperlink_color = accent;
        let mut light = egui::Visuals::light();
        light.panel_fill = Color32::from_rgb(250, 248, 252);
        light.selection.bg_fill = accent.gamma_multiply(0.58);
        light.widgets.active.bg_fill = accent.gamma_multiply(0.20);
        ctx.set_visuals_of(egui::Theme::Dark, dark);
        ctx.set_visuals_of(egui::Theme::Light, light);
        ctx.set_theme(match self.settings.theme {
            1 => egui::ThemePreference::Dark,
            2 => egui::ThemePreference::Light,
            _ => egui::ThemePreference::System,
        });
    }
    fn render(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(9.0, 8.0);
        ui.spacing_mut().button_padding = egui::vec2(11.0, 6.0);
        if let Some(preview) = &self.view.preview {
            self.render_preview(ui, preview);
            return;
        }
        if self.compact {
            self.render_compact(ui);
            return;
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Deskframe").size(26.0).strong());
                ui.small(crate::release_label());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = egui::Button::new(if self.view.editing {
                    "Exit editing"
                } else {
                    "Start editing"
                })
                .fill(ui.visuals().selection.bg_fill);
                if ui.add(button).clicked() {
                    self.send(Command::Edit);
                }
            });
        });
        ui.horizontal(|ui| {
            for (i, label) in ["Windows", "Properties", "Layouts", "Settings"]
                .into_iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.tab, i, label);
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                0 => self.windows(ui),
                PROPERTIES_TAB => self.properties(ui),
                2 => self.layouts(ui),
                _ => self.settings(ui),
            });
    }
    fn render_compact(&mut self, ui: &mut Ui) {
        let selected: Vec<_> = self
            .view
            .windows
            .iter()
            .filter(|w| self.view.selected.contains(&w.id))
            .collect();
        let Some(first) = selected.first() else {
            ui.label("Select a window");
            return;
        };
        ui.heading(if selected.len() == 1 {
            first.title.clone()
        } else {
            format!("{} windows", selected.len())
        });
        let values = |w: &crate::platform::Window| {
            [w.rect.left, w.rect.top, w.rect.width(), w.rect.height()]
        };
        let mut enter = false;
        egui::Grid::new("compact dimensions")
            .num_columns(2)
            .show(ui, |ui| {
                for (i, label) in ["X", "Y", "Width", "Height"].into_iter().enumerate() {
                    ui.label(label);
                    let current = values(first)[i];
                    let hint = if selected.iter().all(|w| values(w)[i] == current) {
                        current.to_string()
                    } else {
                        "Mixed".into()
                    };
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.draft[i])
                            .hint_text(hint)
                            .desired_width(105.0),
                    );
                    if i == 0 && std::mem::take(&mut self.focus_draft) {
                        response.request_focus();
                    }
                    enter |= response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.end_row();
                }
            });
        let values = self
            .draft
            .each_ref()
            .map(|value| value.trim().parse::<i32>().ok());
        let valid = self
            .draft
            .iter()
            .zip(values)
            .enumerate()
            .all(|(i, (draft, value))| {
                draft.trim().is_empty()
                    || value.is_some_and(|value| {
                        if i < 2 {
                            (-65_536..=65_536).contains(&value)
                        } else {
                            (1..=65_535).contains(&value)
                        }
                    })
            });
        ui.horizontal(|ui| {
            if (ui
                .add_enabled(
                    valid && values.iter().any(Option::is_some),
                    egui::Button::new("Apply"),
                )
                .clicked()
                || enter)
                && valid
                && values.iter().any(Option::is_some)
            {
                let [x, y, w, h] = values;
                self.action(Action::Set { x, y, w, h });
                self.draft = Default::default();
            }
            if ui.button("Full controls").clicked() {
                self.compact = false;
                set_panel_size(ui.ctx(), false);
            }
        });
    }
    fn render_preview(&self, ui: &mut Ui, preview: &crate::editor::Preview) {
        ui.heading("Layout preview");
        ui.label(format!("{} window(s) ready to apply", preview.frames.len()));
        egui::ScrollArea::vertical()
            .max_height(370.0)
            .show(ui, |ui| {
                for (i, row) in preview.mapping.iter().enumerate() {
                    ui.label(&row.title);
                    ui.small(&row.monitor);
                    let label = |id| {
                        self.view.windows.iter().find(|w| w.id == id).map_or_else(
                            || "Closed window".into(),
                            |w| format!("{} · {}, {}", w.title, w.rect.left, w.rect.top),
                        )
                    };
                    egui::ComboBox::from_id_salt(("mapping", i))
                        .selected_text(
                            row.selected
                                .map_or_else(|| "Skip or choose a window".into(), label),
                        )
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(row.selected.is_none(), "Skip this window")
                                .clicked()
                            {
                                self.action(Action::MapPreview(i, None));
                            }
                            for &id in &row.candidates {
                                if ui
                                    .selectable_label(row.selected == Some(id), label(id))
                                    .clicked()
                                {
                                    self.action(Action::MapPreview(i, Some(id)));
                                }
                            }
                        });
                }
                if preview.mapping.is_empty() {
                    for (id, rect) in &preview.frames {
                        let title = self
                            .view
                            .windows
                            .iter()
                            .find(|w| w.id == *id)
                            .map_or("Window", |w| w.title.as_str());
                        ui.label(format!(
                            "{title} · {}, {} · {} × {}",
                            rect.left,
                            rect.top,
                            rect.width(),
                            rect.height()
                        ));
                    }
                }
            });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!preview.frames.is_empty(), egui::Button::new("Apply"))
                .clicked()
            {
                self.action(Action::ApplyPreview);
            }
            if ui.button("Cancel").clicked() {
                self.action(Action::CancelPreview);
            }
        });
    }
    fn windows(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} windows", self.view.windows.len())).strong());
            if ui.button("Refresh").clicked() {
                self.action(Action::Refresh);
            }
        });
        if self.view.windows.is_empty() {
            ui.label("Open a desktop application to start arranging windows.");
        }
        let count = self.view.selected.len();
        if count != 0 {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{count} selected"));
                    if ui.button("Properties").clicked() {
                        self.tab = PROPERTIES_TAB;
                    }
                    if ui
                        .add_enabled(count > 1, egui::Button::new("Match size"))
                        .clicked()
                    {
                        self.action(Action::Match(true, true));
                    }
                    if ui
                        .add_enabled(count > 1, egui::Button::new("16 px gap"))
                        .clicked()
                    {
                        self.action(Action::Distribute(Axis::X, Some(16)));
                    }
                });
            });
        }
        for window in &self.view.windows {
            ui.group(|ui| {
                let selected = self.view.selected.contains(&window.id);
                let response = ui.selectable_label(selected, &window.title);
                if response.clicked() {
                    let modifiers = ui.input(|state| state.modifiers);
                    self.action(Action::Select(window.id, modifiers.shift || modifiers.ctrl));
                }
                let app = std::path::Path::new(&window.exe)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(&window.class);
                ui.small(format!(
                    "{app}   ·   {} × {} px   ·   {} DPI",
                    window.rect.width(),
                    window.rect.height(),
                    window.dpi
                ));
                if window.maximized {
                    ui.small("Restore the window to move or resize it.");
                } else if !window.resizable {
                    ui.small("Fixed size");
                }
            });
        }
        ui.separator();
        ui.label(RichText::new("Monitors").strong());
        for monitor in &self.view.monitors {
            ui.label(format!(
                "{}   ·   {} × {} px",
                monitor.name,
                monitor.work.width(),
                monitor.work.height()
            ));
        }
    }
    fn properties(&mut self, ui: &mut Ui) {
        let selected: Vec<_> = self
            .view
            .selected
            .iter()
            .filter_map(|id| self.view.windows.iter().find(|w| w.id == *id))
            .collect();
        if selected.is_empty() {
            ui.label("Select a window on the desktop or in Windows.");
            return;
        }
        let selected_count = selected.len();
        let first = selected[0];
        ui.label(
            RichText::new(if selected.len() == 1 {
                first.title.clone()
            } else {
                format!("{} selected", selected.len())
            })
            .strong(),
        );
        if selected.len() == 1 {
            ui.small(if first.exe.is_empty() {
                &first.class
            } else {
                &first.exe
            });
        }
        let mut updates = [None; 4];
        egui::Grid::new("frames").num_columns(2).show(ui, |ui| {
            for (i, label) in ["X", "Y", "Width", "Height"].into_iter().enumerate() {
                let property = |w: &crate::platform::Window| {
                    [w.rect.left, w.rect.top, w.rect.width(), w.rect.height()][i]
                };
                ui.label(label);
                let value = property(first);
                let mut value = if selected.iter().all(|w| property(w) == value) {
                    f64::from(value)
                } else {
                    f64::NAN
                };
                let range = if i < 2 {
                    -100_000.0..=100_000.0
                } else {
                    1.0..=65_535.0
                };
                let edit = egui::DragValue::new(&mut value)
                    .speed(1.0)
                    .range(range)
                    .clamp_existing_to_range(false)
                    .custom_formatter(|value, _| {
                        if value.is_finite() {
                            format!("{value:.0} px")
                        } else {
                            "Mixed".into()
                        }
                    })
                    .custom_parser(|text| text.trim_end_matches(" px").trim().parse().ok());
                if ui.add(edit).changed() && value.is_finite() {
                    updates[i] = Some(value as i32);
                }
                ui.end_row();
            }
        });
        if updates.iter().any(Option::is_some) {
            self.action(Action::Set {
                x: updates[0],
                y: updates[1],
                w: updates[2],
                h: updates[3],
            });
        }
        let width = first.rect.width();
        let height = first.rect.height();
        let same_aspect = selected.iter().all(|w| {
            i64::from(w.rect.width()) * i64::from(height)
                == i64::from(w.rect.height()) * i64::from(width)
        });
        let mut ratio = if same_aspect {
            f64::from(width) / f64::from(height)
        } else {
            f64::NAN
        };
        ui.horizontal(|ui| {
            ui.label("Aspect ratio");
            if ui
                .add(
                    egui::DragValue::new(&mut ratio)
                        .speed(0.01)
                        .range(0.01..=100.0)
                        .clamp_existing_to_range(false)
                        .custom_formatter(|value, _| {
                            if value.is_finite() {
                                format!("{value:.3}:1")
                            } else {
                                "Mixed".into()
                            }
                        })
                        .custom_parser(|text| text.trim_end_matches(":1").trim().parse().ok()),
                )
                .changed()
                && ratio.is_finite()
            {
                self.action(Action::Ratio(ratio));
            }
        });
        let mut on_top = selected.iter().all(|w| w.topmost);
        let mut position = selected
            .iter()
            .all(|w| self.view.locks.get(&w.id).is_some_and(|lock| lock.position));
        let mut size = selected
            .iter()
            .all(|w| self.view.locks.get(&w.id).is_some_and(|lock| lock.size));
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut on_top, "Always on top").changed() {
                self.action(Action::Topmost(on_top));
            }
            if ui.checkbox(&mut position, "Lock position").changed()
                | ui.checkbox(&mut size, "Lock size").changed()
            {
                self.action(Action::Lock(Lock { position, size }));
            }
            if ui.button("Group").clicked() {
                self.action(Action::Group);
            }
            if ui.button("Ungroup").clicked() {
                self.action(Action::Ungroup);
            }
        });
        let monitor = crate::platform::work_at(&self.view.monitors, first.rect.center());
        egui::ComboBox::from_label("Monitor assignment")
            .selected_text(monitor.map_or("Unknown", |m| &m.name))
            .show_ui(ui, |ui| {
                for (i, monitor) in self.view.monitors.iter().enumerate() {
                    if ui.button(&monitor.name).clicked() {
                        self.action(Action::PlaceMonitor(i));
                    }
                }
            });
        let [mut left, mut top, mut right, mut bottom] = monitor.map_or([0; 4], |m| {
            [
                first.rect.left - m.work.left,
                first.rect.top - m.work.top,
                m.work.right - first.rect.right,
                m.work.bottom - first.rect.bottom,
            ]
        });
        if selected.len() == 1
            && let Some(monitor) = monitor
        {
            ui.horizontal_wrapped(|ui| {
                for (i, (value, label)) in [
                    (&mut left, "L "),
                    (&mut top, "T "),
                    (&mut right, "R "),
                    (&mut bottom, "B "),
                ]
                .into_iter()
                .enumerate()
                {
                    if ui
                        .add(egui::DragValue::new(value).prefix(label).suffix(" px"))
                        .changed()
                    {
                        let coordinate = match i {
                            0 => monitor.work.left + *value,
                            1 => monitor.work.top + *value,
                            2 => monitor.work.right - width - *value,
                            _ => monitor.work.bottom - height - *value,
                        };
                        self.action(Action::Set {
                            x: (i % 2 == 0).then_some(coordinate),
                            y: (i % 2 != 0).then_some(coordinate),
                            w: None,
                            h: None,
                        });
                    }
                }
            });
        }
        ui.separator();
        egui::ComboBox::from_label("Reference")
            .selected_text(reference_name(self.reference))
            .show_ui(ui, |ui| {
                for reference in [
                    Reference::First,
                    Reference::Last,
                    Reference::Largest,
                    Reference::Smallest,
                    Reference::Bounds,
                    Reference::Monitor,
                    Reference::Custom,
                ] {
                    ui.selectable_value(&mut self.reference, reference, reference_name(reference));
                }
            });
        if self.reference == Reference::Custom {
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut self.custom[0])
                        .range(1..=32768)
                        .prefix("Width ")
                        .suffix(" px"),
                );
                ui.add(
                    egui::DragValue::new(&mut self.custom[1])
                        .range(1..=32768)
                        .prefix("Height ")
                        .suffix(" px"),
                );
            });
        }
        self.buttons(
            ui,
            [
                ("Same width", Action::Match(true, false)),
                ("Same height", Action::Match(false, true)),
                ("Same size", Action::Match(true, true)),
            ],
        );
        self.buttons(
            ui,
            [
                ("Left", Action::Align(Axis::X, Edge::Start)),
                ("Center X", Action::Align(Axis::X, Edge::Center)),
                ("Right", Action::Align(Axis::X, Edge::End)),
                ("Top", Action::Align(Axis::Y, Edge::Start)),
                ("Center Y", Action::Align(Axis::Y, Edge::Center)),
                ("Bottom", Action::Align(Axis::Y, Edge::End)),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut self.gap)
                    .range(0..=1024)
                    .prefix("Gap ")
                    .suffix(" px"),
            );
            if ui.button("Set horizontal gap").clicked() {
                self.action(Action::Distribute(Axis::X, Some(self.gap)));
            }
            if ui.button("Set vertical gap").clicked() {
                self.action(Action::Distribute(Axis::Y, Some(self.gap)));
            }
        });
        self.buttons(
            ui,
            [
                ("Equal horizontal gaps", Action::Distribute(Axis::X, None)),
                ("Equal vertical gaps", Action::Distribute(Axis::Y, None)),
                (
                    "Distribute horizontally",
                    Action::DistributeCenters(Axis::X),
                ),
                ("Distribute vertically", Action::DistributeCenters(Axis::Y)),
                ("Center on monitor", Action::Center),
                ("Fit to work area", Action::Fit),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut self.columns)
                    .range(1..=32)
                    .prefix("Columns "),
            );
            if ui.button("Tidy up").clicked() {
                self.action(Action::Tidy(self.columns, self.gap));
            }
            if ui.button("Auto columns").clicked() {
                self.action(Action::Tidy(
                    (selected_count as f64).sqrt().ceil() as usize,
                    self.gap,
                ));
            }
        });
        self.buttons(ui, [("Undo", Action::Undo), ("Redo", Action::Redo)]);
    }
    fn buttons<const N: usize>(&self, ui: &mut Ui, buttons: [(&str, Action); N]) {
        ui.horizontal_wrapped(|ui| {
            for (label, action) in buttons {
                if ui.button(label).clicked() {
                    self.action(action);
                }
            }
        });
    }
    fn layouts(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Layout name")
                    .desired_width(180.0),
            );
            ui.checkbox(&mut self.proportional, "Proportional");
            if ui
                .add_enabled(
                    !self.name.trim().is_empty(),
                    egui::Button::new("Save desktop"),
                )
                .clicked()
            {
                self.action(Action::Save(self.name.trim().into(), self.proportional));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.file)
                    .hint_text("JSON file path")
                    .desired_width(290.0),
            );
            if ui
                .add_enabled(!self.file.trim().is_empty(), egui::Button::new("Import"))
                .clicked()
            {
                self.action(Action::Import(PathBuf::from(self.file.trim())));
            }
        });
        let layouts = self.view.config.layouts.clone();
        for (i, layout) in layouts.iter().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&layout.name).strong());
                    ui.small(format!(
                        "{} windows · {}",
                        layout.windows.len(),
                        if layout.proportional {
                            "proportional"
                        } else {
                            "pixels"
                        }
                    ));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Restore").clicked() {
                        self.action(Action::Restore(i));
                    }
                    if ui
                        .add_enabled(!self.name.trim().is_empty(), egui::Button::new("Rename"))
                        .clicked()
                    {
                        self.action(Action::Rename(i, self.name.trim().into()));
                    }
                    if ui.button("Duplicate").clicked() {
                        self.action(Action::Duplicate(i, format!("{} copy", layout.name)));
                    }
                    if ui
                        .add_enabled(!self.file.trim().is_empty(), egui::Button::new("Export"))
                        .clicked()
                    {
                        self.action(Action::Export(i, PathBuf::from(self.file.trim())));
                    }
                    if ui.button("Delete").clicked() {
                        self.confirm_delete = Some(i);
                    }
                });
                if self.confirm_delete == Some(i) {
                    ui.horizontal(|ui| {
                        if ui.button("Confirm deletion").clicked() {
                            self.action(Action::Delete(i));
                            self.confirm_delete = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_delete = None;
                        }
                    });
                }
                let mut shortcut = layout.shortcut;
                egui::ComboBox::from_id_salt(("layout-key", i))
                    .selected_text(shortcut.map_or("No shortcut".into(), |key| {
                        format!("Ctrl + Alt + {}", key - 0x30)
                    }))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut shortcut, None, "No shortcut");
                        for digit in 1..=9 {
                            ui.selectable_value(
                                &mut shortcut,
                                Some(0x30 + digit),
                                format!("Ctrl + Alt + {digit}"),
                            );
                        }
                    });
                if shortcut != layout.shortcut {
                    self.action(Action::LayoutKey(i, shortcut));
                }
            });
        }
    }
    fn settings(&mut self, ui: &mut Ui) {
        let settings = &mut self.settings;
        ui.label(RichText::new("Appearance").strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut settings.theme, 0, "System");
            ui.selectable_value(&mut settings.theme, 1, "Dark");
            ui.selectable_value(&mut settings.theme, 2, "Light");
            ui.color_edit_button_srgb(&mut settings.accent);
            if ui.checkbox(&mut self.topmost, "Panel on top").changed() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.topmost {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    }));
            }
        });
        ui.separator();
        ui.label(RichText::new("Desktop interaction").strong());
        ui.checkbox(&mut settings.animations, "Animations");
        ui.horizontal(|ui| {
            ui.label("Overlay FPS limit");
            let mut automatic = settings.fps_limit == 0;
            if ui
                .checkbox(&mut automatic, "Auto · display refresh")
                .changed()
            {
                settings.fps_limit = if automatic { 0 } else { 60 };
            }
            if !automatic {
                ui.add(
                    egui::DragValue::new(&mut settings.fps_limit)
                        .range(15..=500)
                        .suffix(" FPS"),
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut settings.live, "Live updates");
            ui.checkbox(&mut settings.aspect, "Lock aspect ratio");
            ui.checkbox(&mut settings.grid, "Show grid");
            ui.checkbox(&mut settings.rulers, "Show rulers");
            ui.checkbox(&mut settings.safe_area, "Show safe area");
            ui.checkbox(&mut settings.guides_visible, "Show guides");
            ui.checkbox(&mut settings.guides_locked, "Lock guides");
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut settings.snap.increment)
                    .range(4..=2048)
                    .prefix("Grid increment ")
                    .suffix(" px"),
            );
            ui.add(
                egui::DragValue::new(&mut settings.snap.margin)
                    .range(0..=1024)
                    .prefix("Margin ")
                    .suffix(" px"),
            );
            if ui.button("Clear guides").clicked() {
                settings.horizontal_guides.clear();
                settings.vertical_guides.clear();
            }
        });
        ui.separator();
        ui.label(RichText::new("Smart guides").strong());
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut settings.snap.horizontal, "Horizontal");
            ui.checkbox(&mut settings.snap.vertical, "Vertical");
            ui.checkbox(&mut settings.snap.edges, "Edges");
            ui.checkbox(&mut settings.snap.centers, "Centers");
            ui.checkbox(&mut settings.snap.sizes, "Dimensions");
            ui.checkbox(&mut settings.snap.spacing, "Equal gaps");
            ui.checkbox(&mut settings.snap.margins, "Margins");
            ui.checkbox(&mut settings.snap.guides, "Custom guides");
            ui.checkbox(&mut settings.snap.grid, "Grid");
        });
        ui.add(egui::Slider::new(&mut settings.snap.distance, 0..=64).text("Snap distance (px)"));
        ui.add(egui::Slider::new(&mut settings.snap.strength, 0.0..=2.0).text("Snap strength"));
        ui.separator();
        ui.label(RichText::new("Editing shortcut").strong());
        ui.horizontal_wrapped(|ui| {
            for (mask, label) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
                let mut set = settings.shortcut_mods & mask != 0;
                if ui.checkbox(&mut set, label).changed() {
                    if set {
                        settings.shortcut_mods |= mask;
                    } else {
                        settings.shortcut_mods &= !mask;
                    }
                }
            }
            egui::ComboBox::from_id_salt("toggle-key")
                .selected_text(key_name(settings.shortcut_key))
                .show_ui(ui, |ui| {
                    for key in [0x20].into_iter().chain(0x41..=0x5a).chain(0x70..=0x87) {
                        ui.selectable_value(&mut settings.shortcut_key, key, key_name(key));
                    }
                });
        });
        ui.small("Esc exits editing · Ctrl + Alt + Shift + F12 releases the overlay · Space pauses snapping while dragging");
        let commit = ui.button("Apply settings").clicked();
        if commit {
            let settings = settings.clone();
            self.action(Action::Settings(settings));
        }
    }
}
impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if ui.ctx().input(|input| input.viewport().close_requested()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        if let Some(view) = self.shared.view.lock().unwrap().take() {
            if view.selected != self.view.selected {
                self.draft = Default::default();
            }
            if view.config.settings != self.view.config.settings {
                self.settings = view.config.settings.clone();
            }
            self.view = view;
        }
        if let Some(target) = self.shared.focus.lock().unwrap().take() {
            self.opened_at = (self.settings.animations && crate::platform::animations_allowed())
                .then(std::time::Instant::now);
            self.compact = matches!(target, Target::Properties(_));
            set_panel_size(ui.ctx(), self.compact);
            if let Target::Properties(at) = target {
                self.tab = PROPERTIES_TAB;
                self.draft = Default::default();
                self.focus_draft = true;
                if let Some(monitor) = crate::platform::work_at(&self.view.monitors, at) {
                    let scale = self
                        .view
                        .windows
                        .iter()
                        .find(|w| self.view.selected.contains(&w.id))
                        .map_or(1.0, |w| w.dpi as f32 / 96.0);
                    let width = (310.0 * scale).round() as i32;
                    let height = (330.0 * scale).round() as i32;
                    let x = (at.x + 12).clamp(
                        monitor.work.left,
                        (monitor.work.right - width).max(monitor.work.left),
                    );
                    let y = (at.y + 12).clamp(
                        monitor.work.top,
                        (monitor.work.bottom - height).max(monitor.work.top),
                    );
                    let hwnd = self.shared.hwnd.load(Ordering::Acquire);
                    if hwnd != 0 {
                        // SAFETY: The HWND belongs to this UI thread. Coordinates are physical screen pixels.
                        unsafe {
                            SetWindowPos(
                                hwnd as _,
                                std::ptr::null_mut(),
                                x,
                                y,
                                0,
                                0,
                                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                            )
                        };
                    }
                }
            }
            let layer = if self.compact || self.topmost {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::WindowLevel(layer));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.shared.escape.swap(false, Ordering::AcqRel)
            || ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            if self.view.preview.is_some() {
                self.action(Action::CancelPreview);
            } else if self.compact && self.draft.iter().any(|value| !value.is_empty()) {
                self.draft = Default::default();
            } else if self.compact {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        self.visual_settings(ui.ctx());
        egui::Panel::bottom("status").show_inside(ui, |ui| {
            if !self.view.status.is_empty() {
                ui.label(&self.view.status);
            }
        });
        let openness = self
            .opened_at
            .filter(|_| self.settings.animations)
            .map_or(1.0, |start| (start.elapsed().as_secs_f32() / 0.14).min(1.0));
        if openness < 1.0 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            self.opened_at = None;
        }
        egui::CentralPanel::default().show_inside(ui, |ui| {
            let remaining = (1.0 - openness).powi(3);
            ui.add_space(6.0 * remaining);
            ui.multiply_opacity(1.0 - 0.55 * remaining);
            self.render(ui);
        });
        self.shared.cancelable.store(
            self.view.preview.is_some()
                || (self.compact && self.draft.iter().any(|value| !value.is_empty())),
            Ordering::Release,
        );
    }
}
fn set_panel_size(context: &egui::Context, compact: bool) {
    let (minimum, size) = if compact {
        ([270.0, 250.0], [310.0, 324.0])
    } else {
        ([470.0, 480.0], [590.0, 610.0])
    };
    context.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(minimum.into()));
    context.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
}
fn reference_name(reference: Reference) -> &'static str {
    match reference {
        Reference::First => "First selected",
        Reference::Last => "Last selected",
        Reference::Largest => "Largest visible area",
        Reference::Smallest => "Smallest visible area",
        Reference::Bounds => "Selection bounds",
        Reference::Monitor => "Monitor work area",
        Reference::Custom => "Custom dimensions",
    }
}
fn key_name(key: u32) -> String {
    match key {
        0x20 => "Space".into(),
        0x70..=0x87 => format!("F{}", key - 0x6f),
        _ => char::from_u32(key).unwrap_or('?').to_string(),
    }
}
