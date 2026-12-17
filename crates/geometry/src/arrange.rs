use crate::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn start(self, r: Rect) -> i32 {
        match self {
            Self::X => r.left,
            Self::Y => r.top,
        }
    }
    pub fn end(self, r: Rect) -> i32 {
        match self {
            Self::X => r.right,
            Self::Y => r.bottom,
        }
    }
    pub fn length(self, r: Rect) -> i32 {
        self.end(r) - self.start(r)
    }
    pub fn center(self, r: Rect) -> i32 {
        self.start(r) + self.length(r) / 2
    }
    pub fn other(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }
    pub fn shift(self, r: Rect, offset: i32) -> Rect {
        match self {
            Self::X => r.translated(offset, 0),
            Self::Y => r.translated(0, offset),
        }
    }
}
#[derive(Clone, Copy)]
pub enum Edge {
    Start,
    Center,
    End,
}
pub fn align(rects: &[Rect], axis: Axis, edge: Edge, reference: Rect) -> Vec<Rect> {
    let coordinate = |r| match edge {
        Edge::Start => axis.start(r),
        Edge::Center => axis.center(r),
        Edge::End => axis.end(r),
    };
    rects
        .iter()
        .map(|&r| axis.shift(r, coordinate(reference) - coordinate(r)))
        .collect()
}
pub fn equal_size(rects: &[Rect], reference: Rect, width: bool, height: bool) -> Vec<Rect> {
    rects
        .iter()
        .map(|r| {
            Rect::new(
                r.left,
                r.top,
                if width { reference.width() } else { r.width() },
                if height {
                    reference.height()
                } else {
                    r.height()
                },
            )
        })
        .collect()
}
pub fn distribute(rects: &[Rect], axis: Axis, exact_gap: Option<i32>) -> Vec<Rect> {
    let mut result = rects.to_vec();
    if rects.len() < 2 {
        return result;
    }
    let mut indices: Vec<_> = (0..rects.len()).collect();
    indices.sort_by_key(|&i| (axis.start(rects[i]), i));
    let first = rects[indices[0]];
    let last = rects[*indices.last().unwrap()];
    let occupied: i64 = rects.iter().map(|&r| i64::from(axis.length(r))).sum();
    let gap = exact_gap.map(f64::from).unwrap_or_else(|| {
        (i64::from(axis.end(last) - axis.start(first)) - occupied) as f64 / (rects.len() - 1) as f64
    });
    let mut x = f64::from(axis.start(first));
    for i in indices {
        result[i] = axis.shift(rects[i], x.round() as i32 - axis.start(rects[i]));
        x += f64::from(axis.length(rects[i])) + gap;
    }
    result
}
pub fn distribute_centers(rects: &[Rect], axis: Axis) -> Vec<Rect> {
    let mut result = rects.to_vec();
    if result.len() < 3 {
        return result;
    }
    let mut indices: Vec<_> = (0..rects.len()).collect();
    indices.sort_by_key(|&i| (axis.center(rects[i]), i));
    let first = axis.center(rects[indices[0]]);
    let span = axis.center(rects[*indices.last().unwrap()]) - first;
    let steps = (indices.len() - 1) as f64;
    for (step, i) in indices.into_iter().enumerate() {
        let target = first + (f64::from(span) * step as f64 / steps).round() as i32;
        result[i] = axis.shift(rects[i], target - axis.center(rects[i]));
    }
    result
}
pub fn tidy(rects: &[Rect], work: Rect, columns: usize, gap: i32) -> Vec<Rect> {
    if rects.is_empty() || !work.valid() {
        return rects.to_vec();
    }
    let columns = columns.clamp(1, rects.len()) as i32;
    let rows = rects.len().div_ceil(columns as usize) as i32;
    let max_gap_x = (work.width() - columns).max(0) / (columns - 1).max(1);
    let max_gap_y = (work.height() - rows).max(0) / (rows - 1).max(1);
    let gap = gap.clamp(0, max_gap_x.min(max_gap_y));
    let usable_width = work.width() - (columns - 1) * gap;
    let usable_height = work.height() - (rows - 1) * gap;
    let cell_offset = |index: i32, usable: i32, slots: i32| {
        (i64::from(index) * i64::from(usable) / i64::from(slots)) as i32
    };
    rects
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let x = i as i32 % columns;
            let y = i as i32 / columns;
            let left = cell_offset(x, usable_width, columns);
            let top = cell_offset(y, usable_height, rows);
            Rect::new(
                work.left + left + x * gap,
                work.top + top + y * gap,
                cell_offset(x + 1, usable_width, columns) - left,
                cell_offset(y + 1, usable_height, rows) - top,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_gap_uses_visible_edges_in_spatial_order() {
        let a = Rect::new(-900, 30, 330, 190);
        let b = Rect::new(-120, 40, 270, 190);
        let c = Rect::new(200, 50, 210, 190);
        let result = distribute(&[c, a, b], Axis::X, Some(16));
        assert_eq!(result[2].left - result[1].right, 16);
        assert_eq!(result[0].left - result[2].right, 16);
        assert_eq!(result[1], a);
    }
    #[test]
    fn tidy_handles_asymmetric_grid_and_rounding() {
        let work = Rect::new(-1200, 0, 1001, 701);
        let result = tidy(&[Rect::new(0, 0, 100, 100); 6], work, 3, 16);
        assert_eq!(result[2].right, work.right);
        assert_eq!(result[5].bottom, work.bottom);
        assert_eq!(result[2].left - result[1].right, 16);
    }
}
