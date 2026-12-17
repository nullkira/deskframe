use crate::{
    config::{Config, Identity, Lock, Settings},
    platform::WindowId,
};
use desk_geometry::Rect;

pub type Frames = Vec<(WindowId, Rect)>;
struct Entry {
    before: Snapshot,
    after: Snapshot,
}
#[derive(Clone, PartialEq)]
pub struct Preferences {
    pub groups: Vec<Vec<Identity>>,
    pub locks: Vec<(Identity, Lock)>,
    pub settings: Settings,
}
impl Preferences {
    pub fn capture(config: &Config) -> Self {
        Self {
            groups: config.groups.clone(),
            locks: config.locks.clone(),
            settings: config.settings.clone(),
        }
    }
    pub fn restore(mut self, config: &mut Config) {
        self.settings.animations = config.settings.animations;
        self.settings.fps_limit = config.settings.fps_limit;
        self.settings.shortcut_mods = config.settings.shortcut_mods;
        self.settings.shortcut_key = config.settings.shortcut_key;
        config.groups = self.groups;
        config.locks = self.locks;
        config.settings = self.settings;
    }
}
#[derive(Clone)]
pub struct Snapshot {
    pub frames: Frames,
    pub preferences: Option<Preferences>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}
impl History {
    pub fn record(&mut self, before: Frames, after: Frames) {
        self.record_with_preferences(before, after, None);
    }
    pub fn record_with_preferences(
        &mut self,
        before: Frames,
        after: Frames,
        preferences: Option<(Preferences, Preferences)>,
    ) {
        let (before, after): (Frames, Frames) = before
            .into_iter()
            .filter_map(|(id, old)| {
                let new = after.iter().find(|entry| entry.0 == id)?.1;
                (old != new).then_some(((id, old), (id, new)))
            })
            .unzip();
        let preferences = preferences.filter(|(a, b)| a != b);
        if after.is_empty() && preferences.is_none() {
            return;
        }
        let (old, new) = preferences.map_or((None, None), |(a, b)| (Some(a), Some(b)));
        self.undo.push(Entry {
            before: Snapshot {
                frames: before,
                preferences: old,
            },
            after: Snapshot {
                frames: after,
                preferences: new,
            },
        });
        self.redo.clear();
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
    pub fn undo(&mut self) -> Option<Snapshot> {
        let entry = self.undo.pop()?;
        let frames = entry.before.clone();
        self.redo.push(entry);
        Some(frames)
    }
    pub fn redo(&mut self) -> Option<Snapshot> {
        let entry = self.redo.pop()?;
        let frames = entry.after.clone();
        self.undo.push(entry);
        Some(frames)
    }
}
