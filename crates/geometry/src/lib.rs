use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            right: left.saturating_add(width),
            bottom: top.saturating_add(height),
        }
    }
    pub fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub fn valid(self) -> bool {
        self.width() > 0 && self.height() > 0
    }
    pub fn center(self) -> Point {
        Point {
            x: self.left + self.width() / 2,
            y: self.top + self.height() / 2,
        }
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    pub fn encloses(self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
    pub fn translated(self, dx: i32, dy: i32) -> Self {
        Self::new(
            self.left.saturating_add(dx),
            self.top.saturating_add(dy),
            self.width(),
            self.height(),
        )
    }
    pub fn from_points(a: Point, b: Point) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        }
    }
    pub fn union(self, rhs: Self) -> Self {
        Self {
            left: self.left.min(rhs.left),
            top: self.top.min(rhs.top),
            right: self.right.max(rhs.right),
            bottom: self.bottom.max(rhs.bottom),
        }
    }
    pub fn fit(self, work: Self) -> Self {
        let w = self.width().min(work.width());
        let h = self.height().min(work.height());
        Self::new(
            self.left.clamp(work.left, work.right - w),
            self.top.clamp(work.top, work.bottom - h),
            w,
            h,
        )
    }
    pub fn remap(self, from: Self, to: Self) -> Self {
        fn map(value: i32, lo: i32, len: i32, new_lo: i32, new_len: i32) -> i32 {
            (f64::from(new_lo)
                + (f64::from(value) - f64::from(lo)) * f64::from(new_len) / f64::from(len))
            .round() as i32
        }
        Self {
            left: map(self.left, from.left, from.width(), to.left, to.width()),
            right: map(self.right, from.left, from.width(), to.left, to.width()),
            top: map(self.top, from.top, from.height(), to.top, to.height()),
            bottom: map(self.bottom, from.top, from.height(), to.top, to.height()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(pub i32, pub i32);

pub const HANDLES: [Handle; 8] = [
    Handle(-1, -1),
    Handle(0, -1),
    Handle(1, -1),
    Handle(-1, 0),
    Handle(1, 0),
    Handle(-1, 1),
    Handle(0, 1),
    Handle(1, 1),
];

impl Handle {
    pub fn point(self, r: Rect) -> Point {
        Point {
            x: match self.0 {
                -1 => r.left,
                1 => r.right,
                _ => r.center().x,
            },
            y: match self.1 {
                -1 => r.top,
                1 => r.bottom,
                _ => r.center().y,
            },
        }
    }
    pub fn resize(self, r: Rect, dx: i32, dy: i32, center: bool, aspect: bool) -> Rect {
        let factor = if center { 2 } else { 1 };
        let mut width = (r.width() + self.0 * dx * factor).max(1);
        let mut height = (r.height() + self.1 * dy * factor).max(1);
        if aspect {
            let sx = f64::from(width) / f64::from(r.width());
            let sy = f64::from(height) / f64::from(r.height());
            if self.0 != 0 && (self.1 == 0 || (sx - 1.0).abs() >= (sy - 1.0).abs()) {
                height = ((f64::from(r.height()) * sx).round() as i32).max(1);
            } else {
                width = ((f64::from(r.width()) * sy).round() as i32).max(1);
            }
        }
        let x = if center || self.0 == 0 {
            r.left + (r.width() - width) / 2
        } else if self.0 < 0 {
            r.right - width
        } else {
            r.left
        };
        let y = if center || self.1 == 0 {
            r.top + (r.height() - height) / 2
        } else if self.1 < 0 {
            r.bottom - height
        } else {
            r.top
        };
        Rect::new(x, y, width, height)
    }
}

pub mod arrange;
pub mod snap;
