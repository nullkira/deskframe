use crate::platform::{Monitor, Window};
use desk_geometry::{Rect, snap::Options};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};
use thiserror::Error;
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    exe: String,
    class: String,
    title: String,
}
impl Identity {
    pub fn of(window: &Window) -> Self {
        Self {
            exe: window.exe.clone(),
            class: window.class.clone(),
            title: window.title.clone(),
        }
    }
    pub fn resolve<'a>(&self, windows: &'a [Window]) -> Option<&'a Window> {
        let mut candidates = self.candidates(windows);
        let first = candidates.next()?;
        let Some(second) = candidates.next() else {
            return Some(first);
        };
        let mut titled = [first, second]
            .into_iter()
            .chain(candidates)
            .filter(|w| w.title == self.title);
        let best = titled.next()?;
        titled.next().is_none().then_some(best)
    }
    pub fn candidates<'a, 'b>(
        &'b self,
        windows: &'a [Window],
    ) -> impl Iterator<Item = &'a Window> + use<'a, 'b> {
        windows.iter().filter(move |w| {
            !self.exe.is_empty() && w.exe.eq_ignore_ascii_case(&self.exe) && w.class == self.class
        })
    }
    pub fn title(&self) -> &str {
        &self.title
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub position: bool,
    pub size: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayoutWindow {
    pub identity: Identity,
    pub rect: Rect,
    pub monitor: String,
    pub work: Rect,
    pub lock: Lock,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layout {
    pub version: u32,
    pub name: String,
    pub proportional: bool,
    pub windows: Vec<LayoutWindow>,
    pub groups: Vec<Vec<Identity>>,
    pub settings: Settings,
    #[serde(default)]
    pub shortcut: Option<u16>,
}
impl Layout {
    pub fn target(&self, window: &LayoutWindow, monitors: &[Monitor]) -> Rect {
        let monitor = monitors
            .iter()
            .find(|m| m.name == window.monitor)
            .or_else(|| crate::platform::work_at(monitors, window.rect.center()));
        let Some(monitor) = monitor else {
            return window.rect;
        };
        if self.proportional {
            window
                .rect
                .remap(window.work, monitor.work)
                .fit(monitor.work)
        } else {
            window
                .rect
                .translated(
                    monitor.work.left - window.work.left,
                    monitor.work.top - window.work.top,
                )
                .fit(monitor.work)
        }
    }
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != 1
            || self.name.trim().is_empty()
            || self.name.len() > 120
            || self.windows.len() > 1024
            || self.groups.len() > 1024
            || self.shortcut.is_some_and(|v| !(0x31..=0x39).contains(&v))
            || self
                .windows
                .iter()
                .any(|w| !valid_frame(w.rect) || !valid_frame(w.work) || w.identity.exe.is_empty())
        {
            Err(ConfigError::Invalid)
        } else {
            self.settings.validate()
        }
    }
}
fn valid_frame(rect: Rect) -> bool {
    rect.valid()
        && [rect.left, rect.top, rect.right, rect.bottom]
            .into_iter()
            .all(|x| (-100_000..=100_000).contains(&x))
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub snap: Options,
    pub live: bool,
    pub animations: bool,
    pub fps_limit: u32,
    pub aspect: bool,
    pub grid: bool,
    pub rulers: bool,
    pub guides_visible: bool,
    pub guides_locked: bool,
    pub safe_area: bool,
    pub vertical_guides: Vec<i32>,
    pub horizontal_guides: Vec<i32>,
    pub accent: [u8; 3],
    pub theme: u8,
    pub shortcut_mods: u32,
    pub shortcut_key: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            snap: Options::default(),
            live: false,
            animations: true,
            fps_limit: 0,
            aspect: false,
            grid: false,
            rulers: false,
            guides_visible: true,
            guides_locked: false,
            safe_area: false,
            vertical_guides: Vec::new(),
            horizontal_guides: Vec::new(),
            accent: [170, 101, 250],
            theme: 0,
            shortcut_mods: 3,
            shortcut_key: 0x20,
        }
    }
}
impl Settings {
    fn validate(&self) -> Result<(), ConfigError> {
        if !(0..=64).contains(&self.snap.distance)
            || (self.fps_limit != 0 && !(15..=500).contains(&self.fps_limit))
            || !(0.0..=2.0).contains(&self.snap.strength)
            || !(4..=2048).contains(&self.snap.increment)
            || !(0..=1024).contains(&self.snap.margin)
            || self.theme > 2
            || self.shortcut_mods == 0
            || self.shortcut_mods & !15 != 0
            || !(0x20..=0x87).contains(&self.shortcut_key)
            || [&self.vertical_guides, &self.horizontal_guides]
                .into_iter()
                .any(|g| g.len() > 256 || g.iter().any(|&x| !(-100_000..=100_000).contains(&x)))
        {
            Err(ConfigError::Invalid)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    pub settings: Settings,
    pub layouts: Vec<Layout>,
    #[serde(default)]
    pub groups: Vec<Vec<Identity>>,
    #[serde(default)]
    pub locks: Vec<(Identity, Lock)>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            settings: Settings::default(),
            layouts: Vec::new(),
            groups: Vec::new(),
            locks: Vec::new(),
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != 1
            || self.layouts.len() > 128
            || self.groups.len() > 1024
            || self.locks.len() > 1024
        {
            return Err(ConfigError::Invalid);
        }
        self.settings.validate()?;
        for layout in &self.layouts {
            layout.validate()?;
        }
        let mut keys = std::collections::HashSet::new();
        if self
            .layouts
            .iter()
            .any(|layout| layout.shortcut.is_some_and(|key| !keys.insert(key)))
        {
            return Err(ConfigError::Invalid);
        }
        Ok(())
    }
}
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("configuration I/O: {0}")]
    Io(#[from] io::Error),
    #[error("configuration JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid or unsupported settings or layout")]
    Invalid,
}
pub fn path() -> PathBuf {
    std::env::var_os("DESKFRAME_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("Deskframe")
                .join("config.json")
        })
}
pub fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ConfigError> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > 8 * 1024 * 1024 {
        return Err(ConfigError::Invalid);
    }
    use io::Read;
    let mut bytes = Vec::new();
    file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(ConfigError::Invalid);
    }
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn load() -> Result<Config, ConfigError> {
    let settings: Config = match read(&path()) {
        Ok(value) => value,
        Err(ConfigError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Config::default());
        }
        Err(e) => return Err(e),
    };
    settings.validate()?;
    Ok(settings)
}
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    static ID: AtomicU32 = AtomicU32::new(0);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        let wide = |os: &OsStr| os.encode_wide().chain([0]).collect::<Vec<_>>();
        let source = wide(temp.as_os_str());
        let target = wide(path.as_os_str());
        // SAFETY: Paths are NUL-terminated and live through the call. The temp file is on the target volume.
        if unsafe {
            MoveFileExW(
                source.as_ptr(),
                target.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
