use crate::{Handle, Rect, arrange::Axis};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub distance: i32,
    pub strength: f32,
    pub horizontal: bool,
    pub vertical: bool,
    pub edges: bool,
    pub centers: bool,
    pub sizes: bool,
    pub spacing: bool,
    pub margins: bool,
    pub guides: bool,
    pub grid: bool,
    pub margin: i32,
    pub increment: i32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            distance: 9,
            strength: 1.0,
            horizontal: true,
            vertical: true,
            edges: true,
            centers: true,
            sizes: true,
            spacing: true,
            margins: false,
            guides: true,
            grid: false,
            margin: 24,
            increment: 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Edge,
    Center,
    Size,
    Spacing,
    Margin,
    Guide,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub axis: Axis,
    pub kind: Kind,
    pub coordinate: i32,
    pub span: (i32, i32),
    pub measure: Option<(i32, i32)>,
    pub reference_measure: Option<(i32, i32, i32)>,
}
#[derive(Clone, Copy)]
struct Candidate {
    guide: Guide,
    anchor: i32,
    displacement: i32,
}
type Rank = (bool, i32, i32, Kind, i32, i32);
type RankedCandidate = (Rank, Candidate, Latch);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Latch {
    kind: Kind,
    coordinate: i32,
    anchor: i32,
    measure_length: i32,
}
#[derive(Default)]
pub struct State {
    latched: [Option<Latch>; 2],
}
pub struct Scene<'a> {
    pub neighbors: &'a [Rect],
    pub work: Rect,
    pub vertical_guides: &'a [i32],
    pub horizontal_guides: &'a [i32],
}
#[derive(Clone, Copy, Default)]
pub struct Gesture {
    pub handle: Option<Handle>,
    pub centered: bool,
    pub aspect: bool,
    pub bypass: bool,
}
impl State {
    pub fn snap(
        &mut self,
        raw: Rect,
        scene: Scene<'_>,
        options: &Options,
        gesture: Gesture,
    ) -> (Rect, Vec<Guide>) {
        let mut result = raw;
        let mut guides = Vec::with_capacity(4);
        if gesture.bypass || options.distance == 0 || options.strength <= 0.0 {
            self.latched = [None; 2];
            return (result, guides);
        }
        let mut aspect_snap: Option<(Rank, usize, Candidate, Latch)> = None;
        for (index, axis) in [Axis::X, Axis::Y].into_iter().enumerate() {
            let direction = gesture.handle.map(|h| if index == 0 { h.0 } else { h.1 });
            if (index == 0 && !options.horizontal)
                || (index == 1 && !options.vertical)
                || direction == Some(0)
            {
                self.latched[index] = None;
                continue;
            }
            let capture = ((options.distance as f32 * options.strength).round() as i32).max(1);
            let release = capture + (capture / 2).max(3);
            let mut best: Option<RankedCandidate> = None;
            let perpendicular = axis.other();
            let span = |target: Rect| {
                (
                    perpendicular.start(raw).min(perpendicular.start(target)),
                    perpendicular.end(raw).max(perpendicular.end(target)),
                )
            };
            let mut offer = |kind,
                             coordinate,
                             anchor,
                             displacement: i32,
                             line: (i32, i32),
                             measure: Option<(i32, i32)>,
                             reference_measure| {
                let latch = Latch {
                    kind,
                    coordinate,
                    anchor,
                    measure_length: measure.map_or(0, |(a, b)| b - a),
                };
                let retained = self.latched[index] == Some(latch);
                let distance = displacement.abs();
                if distance > if retained { release } else { capture } {
                    return;
                }
                let span_extension = (line.1 - line.0) - perpendicular.length(raw);
                let rank = (
                    !retained,
                    distance,
                    span_extension,
                    kind,
                    coordinate,
                    anchor,
                );
                if best.as_ref().is_none_or(|entry| rank < entry.0) {
                    best = Some((
                        rank,
                        Candidate {
                            guide: Guide {
                                axis,
                                kind,
                                coordinate,
                                span: line,
                                measure,
                                reference_measure,
                            },
                            anchor,
                            displacement,
                        },
                        latch,
                    ));
                }
            };
            let edge_anchors = if let Some(dir) = direction {
                [dir, dir]
            } else {
                [-1, 1]
            };
            let at = |r, anchor| match anchor {
                -1 => axis.start(r),
                1 => axis.end(r),
                _ => axis.center(r),
            };
            for &neighbor in scene.neighbors.iter().chain(std::iter::once(&scene.work)) {
                let line = span(neighbor);
                if options.edges {
                    for a in edge_anchors {
                        for b in [-1, 1] {
                            let target = at(neighbor, b);
                            offer(Kind::Edge, target, a, target - at(raw, a), line, None, None);
                        }
                    }
                }
                if options.centers {
                    for a in if direction.is_some() {
                        edge_anchors
                    } else {
                        [0, 0]
                    } {
                        let target = axis.center(neighbor);
                        offer(
                            Kind::Center,
                            target,
                            a,
                            target - at(raw, a),
                            line,
                            None,
                            None,
                        );
                    }
                }
                if options.sizes && neighbor != scene.work {
                    let incoming = axis.length(raw);
                    let wanted = axis.length(neighbor);
                    let delta = wanted - incoming;
                    match direction {
                        Some(dir) if !gesture.centered || delta % 2 == 0 => {
                            let target = at(raw, dir)
                                + dir * (if gesture.centered { delta / 2 } else { delta });
                            let measure = if dir > 0 {
                                (target - wanted, target)
                            } else {
                                (target, target + wanted)
                            };
                            offer(
                                Kind::Size,
                                target,
                                dir,
                                target - at(raw, dir),
                                line,
                                Some(measure),
                                Some((
                                    axis.start(neighbor),
                                    axis.end(neighbor),
                                    perpendicular.center(neighbor),
                                )),
                            );
                        }
                        _ => {}
                    }
                }
            }
            for anchor in edge_anchors {
                let source = at(raw, anchor);
                if options.margins {
                    for target in [
                        axis.start(scene.work) + options.margin,
                        axis.end(scene.work) - options.margin,
                    ] {
                        offer(
                            Kind::Margin,
                            target,
                            anchor,
                            target - source,
                            span(scene.work),
                            None,
                            None,
                        );
                    }
                }
                if options.guides {
                    let custom = if axis == Axis::X {
                        scene.vertical_guides
                    } else {
                        scene.horizontal_guides
                    };
                    for &target in custom {
                        offer(
                            Kind::Guide,
                            target,
                            anchor,
                            target - source,
                            span(scene.work),
                            None,
                            None,
                        );
                    }
                }
                if options.grid && options.increment > 0 {
                    let start = axis.start(scene.work);
                    let target = start
                        + (((source - start) as f64 / f64::from(options.increment)).round() as i32)
                            * options.increment;
                    offer(
                        Kind::Grid,
                        target,
                        anchor,
                        target - source,
                        span(scene.work),
                        None,
                        None,
                    );
                }
            }
            if options.spacing && direction.is_none() {
                let overlap = |a, b| {
                    perpendicular.start(a).max(perpendicular.start(b))
                        < perpendicular.end(a).min(perpendicular.end(b))
                };
                let length = axis.length(raw);
                let mut lane: Vec<_> = scene
                    .neighbors
                    .iter()
                    .copied()
                    .filter(|&n| overlap(raw, n))
                    .collect();
                lane.sort_unstable_by_key(|&r| {
                    (
                        axis.start(r),
                        axis.end(r),
                        perpendicular.start(r),
                        perpendicular.end(r),
                    )
                });
                for pair in lane.windows(2) {
                    let (left, right) = (pair[0], pair[1]);
                    let gap = axis.start(right) - axis.end(left);
                    if gap <= 0 || !overlap(left, right) {
                        continue;
                    }
                    let shared = perpendicular.start(left).max(perpendicular.start(right));
                    let existing = Some((axis.end(left), axis.start(right), shared));
                    let target = axis.end(right) + gap;
                    offer(
                        Kind::Spacing,
                        target,
                        -1,
                        target - axis.start(raw),
                        span(right),
                        Some((axis.end(right), target)),
                        existing,
                    );
                    let target = axis.start(left) - gap;
                    offer(
                        Kind::Spacing,
                        target,
                        1,
                        target - axis.end(raw),
                        span(left),
                        Some((target, axis.start(left))),
                        existing,
                    );
                    if gap >= length && (gap - length) % 2 == 0 {
                        let even = (gap - length) / 2;
                        let target = axis.end(left) + even;
                        offer(
                            Kind::Spacing,
                            target,
                            -1,
                            target - axis.start(raw),
                            span(left.union(right)),
                            Some((axis.end(left), target)),
                            Some((target + length, axis.start(right), shared)),
                        );
                    }
                }
            }
            self.latched[index] = None;
            if let Some((rank, winner, latch)) = best {
                let modifier = winner.displacement;
                if let Some(dir) = direction {
                    let proposed = axis.length(result)
                        + dir * modifier * (if gesture.centered { 2 } else { 1 });
                    if proposed < 1 {
                        continue;
                    }
                    if gesture.aspect {
                        if aspect_snap
                            .as_ref()
                            .is_none_or(|existing| rank < existing.0)
                        {
                            aspect_snap = Some((rank, index, winner, latch));
                        }
                        continue;
                    }
                    if axis == Axis::X {
                        if winner.anchor == -1 || gesture.centered {
                            result.left += if dir < 0 { modifier } else { -modifier };
                        }
                        if winner.anchor == 1 || gesture.centered {
                            result.right += if dir > 0 { modifier } else { -modifier };
                        }
                    } else {
                        if winner.anchor == -1 || gesture.centered {
                            result.top += if dir < 0 { modifier } else { -modifier };
                        }
                        if winner.anchor == 1 || gesture.centered {
                            result.bottom += if dir > 0 { modifier } else { -modifier };
                        }
                    }
                } else {
                    result = axis.shift(result, modifier);
                }
                self.latched[index] = Some(latch);
                guides.push(winner.guide);
            }
        }
        if let Some((_, index, winner, latch)) = aspect_snap
            && let Some(handle) = gesture.handle
        {
            let (dx, dy) = if index == 0 {
                (winner.displacement, 0)
            } else {
                (0, winner.displacement)
            };
            result = handle.resize(raw, dx, dy, gesture.centered, true);
            self.latched[index] = Some(latch);
            guides.push(winner.guide);
        }
        if options.sizes && gesture.handle.is_none() {
            for axis in [Axis::X, Axis::Y] {
                if (axis == Axis::X && !options.horizontal)
                    || (axis == Axis::Y && !options.vertical)
                {
                    continue;
                }
                let cross = axis.other();
                let nearby = scene
                    .neighbors
                    .iter()
                    .filter(|&&neighbor| axis.length(neighbor) == axis.length(result))
                    .min_by_key(|&&neighbor| {
                        i64::from((neighbor.center().x - result.center().x).abs())
                            + i64::from((neighbor.center().y - result.center().y).abs())
                    });
                if let Some(&neighbor) = nearby {
                    guides.push(Guide {
                        axis,
                        kind: Kind::Size,
                        coordinate: axis.end(result),
                        span: (
                            cross.start(result).min(cross.start(neighbor)),
                            cross.end(result).max(cross.end(neighbor)),
                        ),
                        measure: Some((axis.start(result), axis.end(result))),
                        reference_measure: Some((
                            axis.start(neighbor),
                            axis.end(neighbor),
                            cross.center(neighbor),
                        )),
                    });
                }
            }
        }
        (result, guides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(neighbors: &[Rect]) -> Scene<'_> {
        Scene {
            neighbors,
            work: Rect::new(-1800, -160, 4000, 2300),
            vertical_guides: &[],
            horizontal_guides: &[],
        }
    }
    #[test]
    fn latches_then_releases_without_incremental_error() {
        let targets = [Rect::new(200, 50, 103, 310)];
        let mut state = State::default();
        let config = Options {
            sizes: false,
            centers: false,
            spacing: false,
            ..Options::default()
        };
        for (x, expected) in [(96, 100), (89, 100), (86, 86)] {
            let frame = Rect::new(x, 400, 100, 135);
            assert_eq!(
                state
                    .snap(frame, scene(&targets), &config, Gesture::default())
                    .0
                    .left,
                expected
            );
        }
    }
    #[test]
    fn extends_existing_sixteen_pixel_gap_on_negative_monitor() {
        let targets = [
            Rect::new(-700, 100, 100, 200),
            Rect::new(-584, 110, 140, 180),
        ];
        let mut state = State::default();
        let config = Options {
            vertical: false,
            ..Options::default()
        };
        let (r, guides) = state.snap(
            Rect::new(-424, 120, 103, 250),
            scene(&targets),
            &config,
            Gesture::default(),
        );
        assert_eq!(r.left, -428);
        assert_eq!(guides[0].measure, Some((-444, -428)));
        assert_eq!(guides[0].kind, Kind::Spacing);
    }
    #[test]
    fn size_matches_when_resizing_with_fixed_opposite_edge() {
        let targets = [Rect::new(700, 0, 200, 200)];
        let (r, guides) = State::default().snap(
            Rect::new(20, 500, 195, 120),
            scene(&targets),
            &Options::default(),
            Gesture {
                handle: Some(Handle(1, 0)),
                ..Gesture::default()
            },
        );
        assert_eq!(r, Rect::new(20, 500, 200, 120));
        assert_eq!(guides[0].kind, Kind::Size);
    }
}
