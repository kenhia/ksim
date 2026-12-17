//! Barriers: straight bars that stand still, are solid and block shots.
//!
//! Every layout is its own image under a half turn of the field. A half turn
//! swaps the two sides, so no layout gives one of them the better ground.

/// A fixed arrangement of bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// One bar across the middle.
    Bar,
    /// Two bars, staggered, leaving a crooked way through.
    TwoBars,
    /// Two L shapes turned about the centre.
    Pinwheel,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Bar, Layout::TwoBars, Layout::Pinwheel];

    pub fn name(self) -> &'static str {
        match self {
            Layout::Bar => "Bar",
            Layout::TwoBars => "Two bars",
            Layout::Pinwheel => "Pinwheel",
        }
    }

    /// Matches the name with or without its space or a hyphen: `two-bars`.
    pub fn from_name(name: &str) -> Option<Layout> {
        let plain = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        };
        Self::ALL
            .into_iter()
            .find(|l| plain(l.name()) == plain(name))
    }

    /// The bars of this layout on a field of the given size.
    pub fn bars(self, w: f32, h: f32) -> Vec<Bar> {
        // Thick enough to read as a wall on any field.
        let t = (0.04 * w.min(h)).max(12.0);
        let turned = |b: [f32; 4]| [w - b[2], h - b[3], w - b[0], h - b[1]];
        let rects: Vec<[f32; 4]> = match self {
            Layout::Bar => vec![[w / 2.0 - t / 2.0, 0.3 * h, w / 2.0 + t / 2.0, 0.7 * h]],
            Layout::TwoBars => {
                let a = [0.4 * w, 0.12 * h, 0.4 * w + t, 0.56 * h];
                vec![a, turned(a)]
            }
            Layout::Pinwheel => {
                let top = [0.2 * w, 0.21 * h, 0.625 * w, 0.21 * h + t];
                let down = [0.625 * w - t, 0.21 * h, 0.625 * w, 0.555 * h];
                vec![top, down, turned(down), turned(top)]
            }
        };
        let mut bars: Vec<Bar> = rects
            .iter()
            .map(|r| Bar {
                min: [r[0], r[1]],
                max: [r[2], r[3]],
                open: [true; 2],
            })
            .collect();
        // An end that runs into another bar is a corner, not a way round.
        for i in 0..bars.len() {
            for end in 0..2 {
                let p = bars[i].end(end);
                bars[i].open[end] = !(0..bars.len()).any(|j| j != i && bars[j].holds(p, 0.5));
            }
        }
        bars
    }
}

/// One bar: a rectangle with its sides along the axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// Whether the low and the high end of the long axis are free to go round.
    pub(crate) open: [bool; 2],
}

impl Bar {
    /// The axis the bar is long in: 0 for x, 1 for y.
    pub(crate) fn long(&self) -> usize {
        usize::from(self.max[1] - self.min[1] > self.max[0] - self.min[0])
    }

    /// The middle of the low (0) or high (1) end.
    fn end(&self, end: usize) -> [f32; 2] {
        let a = self.long();
        let mut p = [
            (self.min[0] + self.max[0]) / 2.0,
            (self.min[1] + self.max[1]) / 2.0,
        ];
        p[a] = if end == 0 { self.min[a] } else { self.max[a] };
        p
    }

    /// Whether `p` is inside the bar or within `slack` of it.
    pub fn holds(&self, p: [f32; 2], slack: f32) -> bool {
        (0..2).all(|a| p[a] > self.min[a] - slack && p[a] < self.max[a] + slack)
    }

    /// The point of the bar nearest to `p`; `p` itself if it is inside.
    pub(crate) fn nearest(&self, p: [f32; 2]) -> [f32; 2] {
        [
            p[0].clamp(self.min[0], self.max[0]),
            p[1].clamp(self.min[1], self.max[1]),
        ]
    }

    /// For a point inside the bar: the nearest point on its surface, and the
    /// outward direction there.
    pub(crate) fn surface(&self, p: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let gaps = [
            (p[0] - self.min[0], [self.min[0], p[1]], [-1.0, 0.0]),
            (self.max[0] - p[0], [self.max[0], p[1]], [1.0, 0.0]),
            (p[1] - self.min[1], [p[0], self.min[1]], [0.0, -1.0]),
            (self.max[1] - p[1], [p[0], self.max[1]], [0.0, 1.0]),
        ];
        let mut best = gaps[0];
        for g in gaps {
            if g.0 < best.0 {
                best = g;
            }
        }
        (best.1, best.2)
    }

    /// Whether the straight line from `from` to `to` passes through the bar.
    pub fn crosses(&self, from: [f32; 2], to: [f32; 2]) -> bool {
        let (mut enter, mut leave) = (0.0f32, 1.0f32);
        for a in 0..2 {
            let d = to[a] - from[a];
            if d == 0.0 {
                if from[a] <= self.min[a] || from[a] >= self.max[a] {
                    return false;
                }
                continue;
            }
            let (u, v) = ((self.min[a] - from[a]) / d, (self.max[a] - from[a]) / d);
            enter = enter.max(u.min(v));
            leave = leave.min(u.max(v));
            if enter >= leave {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_is_its_own_half_turn_and_stays_clear_of_the_edges() {
        for (w, h) in [(640.0, 480.0), (1700.0, 1000.0), (936.0, 1018.0)] {
            for layout in Layout::ALL {
                let bars = layout.bars(w, h);
                assert!(!bars.is_empty());
                for b in &bars {
                    assert!(b.min[0] < b.max[0] && b.min[1] < b.max[1]);
                    assert!(b.min[0] > 0.1 * w && b.max[0] < 0.9 * w, "{layout:?}");
                    assert!(b.min[1] > 0.1 * h && b.max[1] < 0.9 * h, "{layout:?}");
                    let image = [w - b.max[0], h - b.max[1], w - b.min[0], h - b.min[1]];
                    let found = bars.iter().any(|o| {
                        let o = [o.min[0], o.min[1], o.max[0], o.max[1]];
                        (0..4).all(|k| (o[k] - image[k]).abs() < 0.01)
                    });
                    assert!(found, "{layout:?} on {w}x{h} is not its own half turn");
                }
            }
        }
    }

    #[test]
    fn only_the_corners_of_the_pinwheel_are_closed_ends() {
        for layout in [Layout::Bar, Layout::TwoBars] {
            assert!(layout
                .bars(1000.0, 700.0)
                .iter()
                .all(|b| b.open == [true; 2]));
        }
        let bars = Layout::Pinwheel.bars(1000.0, 700.0);
        // Each arm of each L has one free end and one end in the corner.
        assert!(bars.iter().all(|b| b.open[0] != b.open[1]), "{bars:?}");
    }

    #[test]
    fn a_bar_blocks_a_line_through_it_and_no_other() {
        let bar = Bar {
            min: [40.0, 0.0],
            max: [60.0, 100.0],
            open: [true; 2],
        };
        assert!(bar.crosses([0.0, 50.0], [100.0, 50.0]));
        assert!(bar.crosses([100.0, 10.0], [0.0, 90.0]));
        assert!(bar.crosses([50.0, -20.0], [50.0, 120.0]));
        // Short of it, past its end, alongside it, and clipping no corner.
        assert!(!bar.crosses([0.0, 50.0], [30.0, 50.0]));
        assert!(!bar.crosses([0.0, 110.0], [100.0, 110.0]));
        assert!(!bar.crosses([30.0, 0.0], [30.0, 100.0]));
        assert!(!bar.crosses([0.0, 120.0], [45.0, 101.0]));
        // Along a face is not through.
        assert!(!bar.crosses([40.0, -10.0], [40.0, 110.0]));
    }

    #[test]
    fn names_round_trip() {
        for l in Layout::ALL {
            assert_eq!(Layout::from_name(l.name()), Some(l));
        }
        assert_eq!(Layout::from_name("two-bars"), Some(Layout::TwoBars));
        assert_eq!(Layout::from_name("PINWHEEL"), Some(Layout::Pinwheel));
        assert_eq!(Layout::from_name("maze"), None);
    }
}
