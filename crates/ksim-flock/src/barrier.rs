//! Barriers: straight bars that stand still, are solid and block shots.
//!
//! The three fixed layouts are each their own image under a half turn of the
//! field. A half turn swaps the two sides, so none of them gives one side the
//! better ground. Rooms and the maze are drawn from the battle seed, and may
//! be drawn lopsided: then one battle's ground can suit a side, and it is the
//! draw, which favours neither, that keeps a run of battles even.

use crate::formation::Formation;
use crate::rng::Rng;

/// How far a wall that meets the edge of the field runs on past it. Drones
/// are not held to the field, so a wall that stopped at the edge could be
/// flown round.
const PAST_THE_EDGE: f32 = 400.0;
/// The share of the maze's spare walls that are built. The rest are left
/// out, so there is more than one way through.
const MAZE_WALLS: f32 = 0.9;

/// A fixed arrangement of bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// One bar across the middle.
    Bar,
    /// Two bars, staggered, leaving a crooked way through.
    TwoBars,
    /// Two L shapes turned about the centre.
    Pinwheel,
    /// A walled room round each fleet's start, with two doorways.
    Rooms,
    /// Walls on a coarse grid, with wide corridors between them.
    Maze,
}

impl Layout {
    pub const ALL: [Layout; 5] = [
        Layout::Bar,
        Layout::TwoBars,
        Layout::Pinwheel,
        Layout::Rooms,
        Layout::Maze,
    ];
    /// The layouts that are the same in every battle.
    pub const FIXED: [Layout; 3] = [Layout::Bar, Layout::TwoBars, Layout::Pinwheel];

    /// Whether the layout is drawn from the battle seed. Such a layout has
    /// dead ends, so drones among it are given routes.
    pub fn drawn(self) -> bool {
        matches!(self, Layout::Rooms | Layout::Maze)
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Bar => "Bar",
            Layout::TwoBars => "Two bars",
            Layout::Pinwheel => "Pinwheel",
            Layout::Rooms => "Rooms",
            Layout::Maze => "Maze",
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

    /// The bars of a fixed layout, or the even draw of another for seed 0.
    pub fn bars(self, w: f32, h: f32) -> Vec<Bar> {
        self.bars_for(w, h, 0, false)
    }

    /// The bars of this layout on a field of the given size. `seed` and
    /// `lopsided` only matter to the layouts that are drawn.
    pub fn bars_for(self, w: f32, h: f32, seed: u64, lopsided: bool) -> Vec<Bar> {
        let t = thickness(w, h);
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
            Layout::Rooms => rooms(w, h, t, seed, lopsided),
            Layout::Maze => maze(w, h, t, seed, lopsided),
        };
        let mut bars: Vec<Bar> = rects
            .iter()
            .map(|r| Bar {
                min: [r[0], r[1]],
                max: [r[2], r[3]],
                open: [true; 2],
            })
            .collect();
        // An end that runs into another bar is a corner, not a way round,
        // and neither is one that runs off the field.
        for i in 0..bars.len() {
            for end in 0..2 {
                let p = bars[i].end(end);
                let on_field = p[0] > 0.0 && p[0] < w && p[1] > 0.0 && p[1] < h;
                bars[i].open[end] =
                    on_field && !(0..bars.len()).any(|j| j != i && bars[j].holds(p, 0.5));
            }
        }
        bars
    }
}

/// How thick a bar is: enough to read as a wall on any field.
fn thickness(w: f32, h: f32) -> f32 {
    (0.04 * w.min(h)).max(12.0)
}

/// Move a drone's starting place into its fleet's room. The formation keeps
/// its shape and is drawn in to fit between the walls. The two formations
/// that are centred on the field are left where they are.
pub(crate) fn into_room(formation: Formation, team: u8, p: [f32; 2], w: f32, h: f32) -> [f32; 2] {
    let Some(depth) = formation.depth() else {
        return p;
    };
    let (plan, clear) = (RoomPlan::new(w, h), thickness(w, h) / 2.0 + 8.0);
    let across = ((plan.front - clear) / (depth * w)).min(1.0);
    let down = ((plan.bottom - plan.top) / 2.0 - clear) / (0.47 * h);
    let x = if team == 1 {
        w - (w - p[0]) * across
    } else {
        p[0] * across
    };
    [x, h / 2.0 + (p[1] - h / 2.0) * down.min(1.0)]
}

/// The seed of a layout's draw: the battle seed, kept apart from every other
/// use of it.
fn layout_rng(seed: u64) -> Rng {
    Rng::new(seed ^ 0x4C41_594F_5554_5F31)
}

/// Where a room stands: the wall across its front, its top and bottom walls,
/// and how wide a doorway is. Given for the left room; the right one is the
/// half turn.
#[derive(Clone, Copy)]
pub(crate) struct RoomPlan {
    pub front: f32,
    pub top: f32,
    pub bottom: f32,
    pub door: f32,
}

impl RoomPlan {
    pub(crate) fn new(w: f32, h: f32) -> RoomPlan {
        let top = (0.14 * h).max(100.0).min(0.25 * h);
        RoomPlan {
            front: 0.32 * w,
            top,
            bottom: h - top,
            door: (0.16 * h).max(80.0),
        }
    }
}

/// A room round each fleet's start. Each has two doorways, drawn from four
/// places: high or low in the front wall, or in the top or bottom wall, which
/// lead out sideways and leave the fleet to find its way round.
fn rooms(w: f32, h: f32, t: f32, seed: u64, lopsided: bool) -> Vec<[f32; 4]> {
    let plan = RoomPlan::new(w, h);
    let mut rng = layout_rng(seed);
    let room = |rng: &mut Rng| -> Vec<[f32; 4]> {
        let RoomPlan {
            front,
            top,
            bottom,
            door,
        } = plan;
        // Two different places out of the four.
        let first = (rng.next_u64() % 4) as usize;
        let second = (first + 1 + (rng.next_u64() % 3) as usize) % 4;
        let has = |place: usize| first == place || second == place;
        let mut between = |lo: f32, hi: f32| lo + rng.f32() * (hi - lo).max(0.0);
        let mut rects = Vec::new();
        // Top and bottom walls run from off the field to the front wall.
        for (place, y) in [(2, top), (3, bottom)] {
            let (x0, x1) = (-PAST_THE_EDGE, front + t / 2.0);
            if has(place) {
                let gap = between(0.06 * w, front - t - door - 0.02 * w);
                rects.push([x0, y - t / 2.0, gap, y + t / 2.0]);
                rects.push([gap + door, y - t / 2.0, x1, y + t / 2.0]);
            } else {
                rects.push([x0, y - t / 2.0, x1, y + t / 2.0]);
            }
        }
        // The front wall, in up to three pieces.
        let mut from = top - t / 2.0;
        let places = [
            (0, top + t + 10.0, h / 2.0 - door - 10.0),
            (1, h / 2.0 + 10.0, bottom - t - door - 10.0),
        ];
        for (place, lo, hi) in places {
            if has(place) {
                let gap = between(lo, hi);
                rects.push([front - t / 2.0, from, front + t / 2.0, gap]);
                from = gap + door;
            }
        }
        rects.push([front - t / 2.0, from, front + t / 2.0, bottom + t / 2.0]);
        rects
    };
    let turned = |b: &[f32; 4]| [w - b[2], h - b[3], w - b[0], h - b[1]];
    let left = room(&mut rng);
    let right = if lopsided {
        room(&mut rng)
    } else {
        left.clone()
    };
    left.iter()
        .copied()
        .chain(right.iter().map(turned))
        .collect()
}

/// The number of maze cells across and down a field: cells of about 210, so
/// a corridor takes a fleet.
pub(crate) fn maze_cells(w: f32, h: f32) -> (usize, usize) {
    let across = ((w / 210.0).round() as usize).clamp(4, 9);
    let down = ((h / 210.0).round() as usize).clamp(3, 6);
    (across, down)
}

/// Walls on the lines of a coarse grid.
///
/// Every cell can be reached from every other: walls are only put where the
/// two cells they part are already joined some other way. The first and last
/// columns, where the fleets start, have no walls across them.
fn maze(w: f32, h: f32, t: f32, seed: u64, lopsided: bool) -> Vec<[f32; 4]> {
    let (cols, rows) = maze_cells(w, h);
    let mut rng = layout_rng(seed);
    // An edge parts two cells. Upright edges come first: edge (c, r) stands
    // between columns c and c + 1 in row r. Then the level ones: edge (c, r)
    // lies between rows r and r + 1 in column c.
    let uprights = (cols - 1) * rows;
    let levels = cols * (rows - 1);
    let cells = |e: usize| -> (usize, usize) {
        if e < uprights {
            let (c, r) = (e % (cols - 1), e / (cols - 1));
            (r * cols + c, r * cols + c + 1)
        } else {
            let (c, r) = ((e - uprights) % cols, (e - uprights) / cols);
            (r * cols + c, (r + 1) * cols + c)
        }
    };
    // The same edge after a half turn of the field.
    let twin = |e: usize| -> usize {
        if e < uprights {
            let (c, r) = (e % (cols - 1), e / (cols - 1));
            (rows - 1 - r) * (cols - 1) + (cols - 2 - c)
        } else {
            let (c, r) = ((e - uprights) % cols, (e - uprights) / cols);
            uprights + (rows - 2 - r) * cols + (cols - 1 - c)
        }
    };
    let mut group: Vec<usize> = (0..cols * rows).collect();
    fn find(group: &mut [usize], mut a: usize) -> usize {
        while group[a] != a {
            group[a] = group[group[a]];
            a = group[a];
        }
        a
    }
    let join = |group: &mut Vec<usize>, e: usize| -> bool {
        let (a, b) = cells(e);
        let (a, b) = (find(group, a), find(group, b));
        group[a.max(b)] = a.min(b);
        a != b
    };
    // The fleets' own columns stay open from top to bottom.
    let mut order = Vec::new();
    for e in 0..uprights + levels {
        let own_column =
            e >= uprights && matches!((e - uprights) % cols, c if c == 0 || c == cols - 1);
        if own_column {
            join(&mut group, e);
        } else if lopsided || e <= twin(e) {
            order.push(e);
        }
    }
    for i in (1..order.len()).rev() {
        order.swap(i, (rng.next_u64() % (i as u64 + 1)) as usize);
    }
    let mut wall = vec![false; uprights + levels];
    for e in order {
        // An even draw decides an edge and its twin together.
        let pair = if lopsided || twin(e) == e {
            vec![e]
        } else {
            vec![e, twin(e)]
        };
        let mut joined = false;
        for &p in &pair {
            joined |= join(&mut group, p);
        }
        let build = rng.f32() < MAZE_WALLS;
        if !joined && build {
            for p in pair {
                wall[p] = true;
            }
        }
    }

    // Walls in a line become one bar. Each runs half a thickness past its
    // ends so corners close, and off the field where it meets the edge.
    let (cw, ch) = (w / cols as f32, h / rows as f32);
    let reach = |k: usize, of: usize, size: f32| -> f32 {
        if k == 0 {
            -PAST_THE_EDGE
        } else if k == of {
            size * of as f32 + PAST_THE_EDGE
        } else {
            size * k as f32
        }
    };
    let mut rects = Vec::new();
    for c in 0..cols - 1 {
        let x = cw * (c + 1) as f32;
        let mut r = 0;
        while r < rows {
            if !wall[r * (cols - 1) + c] {
                r += 1;
                continue;
            }
            let start = r;
            while r < rows && wall[r * (cols - 1) + c] {
                r += 1;
            }
            rects.push([
                x - t / 2.0,
                reach(start, rows, ch) - t / 2.0,
                x + t / 2.0,
                reach(r, rows, ch) + t / 2.0,
            ]);
        }
    }
    for r in 0..rows - 1 {
        let y = ch * (r + 1) as f32;
        let mut c = 0;
        while c < cols {
            if !wall[uprights + r * cols + c] {
                c += 1;
                continue;
            }
            let start = c;
            while c < cols && wall[uprights + r * cols + c] {
                c += 1;
            }
            rects.push([
                reach(start, cols, cw) - t / 2.0,
                y - t / 2.0,
                reach(c, cols, cw) + t / 2.0,
                y + t / 2.0,
            ]);
        }
    }
    rects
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
            for layout in Layout::FIXED {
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

    const DRAWN: [Layout; 2] = [Layout::Rooms, Layout::Maze];
    const FIELDS: [(f32, f32); 4] = [
        (640.0, 480.0),
        (1280.0, 800.0),
        (1700.0, 1000.0),
        (936.0, 1018.0),
    ];

    fn own_half_turn(bars: &[Bar], w: f32, h: f32) -> bool {
        let rect = |b: &Bar| [b.min[0], b.min[1], b.max[0], b.max[1]];
        bars.iter().all(|b| {
            let image = [w - b.max[0], h - b.max[1], w - b.min[0], h - b.min[1]];
            bars.iter()
                .any(|o| (0..4).all(|k| (rect(o)[k] - image[k]).abs() < 0.01))
        })
    }

    #[test]
    fn an_even_draw_is_its_own_half_turn_and_a_lopsided_one_seldom_is() {
        for layout in DRAWN {
            let mut even = 0;
            for seed in 0..40 {
                for (w, h) in FIELDS {
                    let bars = layout.bars_for(w, h, seed, false);
                    assert!(own_half_turn(&bars, w, h), "{layout:?} seed {seed}");
                }
                let (w, h) = FIELDS[2];
                even += u32::from(own_half_turn(&layout.bars_for(w, h, seed, true), w, h));
            }
            assert!(
                even < 4,
                "{layout:?}: {even} of 40 lopsided draws were even"
            );
        }
    }

    #[test]
    fn a_draw_follows_from_its_seed() {
        for layout in DRAWN {
            for lopsided in [false, true] {
                let draw = |seed| layout.bars_for(1280.0, 800.0, seed, lopsided);
                assert_eq!(draw(7), draw(7));
                let different = (1..20).filter(|&seed| draw(seed) != draw(0)).count();
                assert!(different > 15, "{layout:?}: {different} of 19 differ");
            }
        }
    }

    /// The promise that no fleet is ever walled off from the other.
    #[test]
    fn every_drawn_layout_can_be_crossed() {
        for layout in DRAWN {
            for lopsided in [false, true] {
                for seed in 0..60 {
                    for (w, h) in FIELDS {
                        let bars = layout.bars_for(w, h, seed, lopsided);
                        assert!(
                            crate::route::Routes::new(w, h, &bars).joined(),
                            "{layout:?} seed {seed} on {w}x{h}, lopsided {lopsided}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_room_has_two_doorways() {
        for seed in 0..40 {
            for lopsided in [false, true] {
                // Three walls a room, and each doorway cuts one in two.
                let bars = Layout::Rooms.bars_for(1280.0, 800.0, seed, lopsided);
                assert_eq!(bars.len(), 10, "seed {seed}");
                assert!(bars
                    .iter()
                    .all(|b| b.min[0] < b.max[0] && b.min[1] < b.max[1]));
            }
        }
    }

    #[test]
    fn a_maze_has_walls_and_leaves_the_fleets_columns_open() {
        for seed in 0..40 {
            for (w, h) in FIELDS {
                let bars = Layout::Maze.bars_for(w, h, seed, seed % 2 == 1);
                // A small field has few cells, and a draw may wall almost none.
                assert!(
                    bars.len() >= if w >= 1280.0 { 3 } else { 1 },
                    "seed {seed} on {w}x{h}: {}",
                    bars.len()
                );
                let (across, _) = maze_cells(w, h);
                let column = w / across as f32;
                let t = thickness(w, h);
                for b in bars.iter().filter(|b| b.long() == 0) {
                    assert!(b.min[0] > column - t && b.max[0] < w - column + t, "{b:?}");
                }
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for l in Layout::ALL {
            assert_eq!(Layout::from_name(l.name()), Some(l));
        }
        assert_eq!(Layout::from_name("two-bars"), Some(Layout::TwoBars));
        assert_eq!(Layout::from_name("PINWHEEL"), Some(Layout::Pinwheel));
        assert_eq!(Layout::from_name("maze"), Some(Layout::Maze));
        assert_eq!(Layout::from_name("moat"), None);
    }
}
