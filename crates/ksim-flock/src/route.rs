//! Routes through a layout with dead ends.
//!
//! A fine grid lies over the field. For each fleet it holds how far every
//! open cell is, by the shortest way round the walls, from the nearest enemy
//! drone. A drone whose straight line is blocked reads its own cell and
//! heads downhill. A drone with a clear line never looks at the grid.
//!
//! The grid is filled in the serial part of the step, from positions alone
//! and in a fixed order, and only read while drones decide. So it never
//! makes a result depend on the thread count.

use crate::barrier::Bar;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The side of a grid cell. Smaller than the thinnest wall is not needed:
/// any cell a wall touches is closed, so no wall can be stepped through.
const CELL: f32 = 16.0;
/// A cell no route reaches: inside a wall, or not yet filled in.
const FAR: u32 = u32::MAX;
/// How many cells downhill a drone aims, so its heading is not held to the
/// eight directions of the grid.
const LOOK: usize = 4;
/// The extra cost of a step into a cell touching a wall's cells, and into
/// one a cell further off, in tenths of a cell.
const BESIDE: [u32; 2] = [12, 5];
/// The eight neighbours of a cell and what a step to each costs, in tenths
/// of a cell.
const STEPS: [(i32, i32, u32); 8] = [
    (1, 0, 10),
    (-1, 0, 10),
    (0, 1, 10),
    (0, -1, 10),
    (1, 1, 14),
    (-1, 1, 14),
    (1, -1, 14),
    (-1, -1, 14),
];

#[derive(Clone, Debug)]
pub(crate) struct Routes {
    cols: usize,
    rows: usize,
    /// Cells a wall touches.
    closed: Vec<bool>,
    /// What it costs extra to step into a cell beside a wall, so routes
    /// keep a little clear of walls and corners where there is room to.
    beside: Vec<u32>,
    /// For each fleet, each cell's distance from the nearest enemy drone.
    dist: [Vec<u32>; 2],
    /// Kept between fills so they do not allocate.
    heap: BinaryHeap<Reverse<(u32, u32)>>,
}

impl Routes {
    pub(crate) fn new(w: f32, h: f32, bars: &[Bar]) -> Routes {
        let cols = ((w / CELL).ceil() as usize).max(1);
        let rows = ((h / CELL).ceil() as usize).max(1);
        let mut closed = vec![false; cols * rows];
        for (c, cell) in closed.iter_mut().enumerate() {
            let min = [(c % cols) as f32 * CELL, (c / cols) as f32 * CELL];
            *cell = bars
                .iter()
                .any(|b| (0..2).all(|a| b.min[a] < min[a] + CELL && b.max[a] > min[a]));
        }
        let mut beside = vec![0; cols * rows];
        for (c, extra) in beside.iter_mut().enumerate() {
            let (x, y) = ((c % cols) as i32, (c / cols) as i32);
            let wall_within = |reach: i32| {
                (-reach..=reach).any(|dy| {
                    (-reach..=reach).any(|dx| {
                        let (nx, ny) = (x + dx, y + dy);
                        nx >= 0
                            && ny >= 0
                            && (nx as usize) < cols
                            && (ny as usize) < rows
                            && closed[ny as usize * cols + nx as usize]
                    })
                })
            };
            *extra = if wall_within(1) {
                BESIDE[0]
            } else if wall_within(2) {
                BESIDE[1]
            } else {
                0
            };
        }
        Routes {
            cols,
            rows,
            closed,
            beside,
            dist: [vec![FAR; cols * rows], vec![FAR; cols * rows]],
            heap: BinaryHeap::new(),
        }
    }

    /// The cell a point is in. A point off the field counts as on its edge.
    fn cell(&self, p: [f32; 2]) -> usize {
        let x = ((p[0] / CELL).max(0.0) as usize).min(self.cols - 1);
        let y = ((p[1] / CELL).max(0.0) as usize).min(self.rows - 1);
        y * self.cols + x
    }

    fn centre(&self, c: usize) -> [f32; 2] {
        [
            ((c % self.cols) as f32 + 0.5) * CELL,
            ((c / self.cols) as f32 + 0.5) * CELL,
        ]
    }

    /// The open cells one step from `c`, with the cost of the step. A step
    /// across a corner needs both cells beside it open, so no route cuts
    /// the corner of a wall.
    fn around(&self, c: usize) -> impl Iterator<Item = (usize, u32)> + '_ {
        let (x, y) = ((c % self.cols) as i32, (c / self.cols) as i32);
        let open = move |x: i32, y: i32| {
            x >= 0
                && y >= 0
                && (x as usize) < self.cols
                && (y as usize) < self.rows
                && !self.closed[y as usize * self.cols + x as usize]
        };
        STEPS.iter().filter_map(move |&(dx, dy, cost)| {
            let ok = open(x + dx, y + dy)
                && (dx == 0 || dy == 0 || (open(x + dx, y) && open(x, y + dy)));
            ok.then(|| {
                let n = (y + dy) as usize * self.cols + (x + dx) as usize;
                (n, cost + self.beside[n])
            })
        })
    }

    /// Fill in `team`'s distances from where its enemies are now.
    pub(crate) fn fill(
        &mut self,
        team: usize,
        enemies: impl Iterator<Item = [f32; 2]>,
        bars: &[Bar],
    ) {
        let mut dist = std::mem::take(&mut self.dist[team]);
        let mut heap = std::mem::take(&mut self.heap);
        dist.fill(FAR);
        heap.clear();
        for p in enemies {
            let c = self.cell(p);
            if !self.closed[c] {
                if dist[c] != 0 {
                    dist[c] = 0;
                    heap.push(Reverse((0, c as u32)));
                }
                continue;
            }
            // An enemy hard against a wall is in a closed cell. Start from
            // the open cells beside it that are on its own side of the wall.
            for (n, cost) in self.around_closed(c) {
                let to = self.centre(n);
                if cost < dist[n] && !bars.iter().any(|b| b.crosses(p, to)) {
                    dist[n] = cost;
                    heap.push(Reverse((cost, n as u32)));
                }
            }
        }
        while let Some(Reverse((d, c))) = heap.pop() {
            let c = c as usize;
            if d > dist[c] {
                continue;
            }
            for (n, cost) in self.around(c) {
                if d + cost < dist[n] {
                    dist[n] = d + cost;
                    heap.push(Reverse((d + cost, n as u32)));
                }
            }
        }
        self.dist[team] = dist;
        self.heap = heap;
    }

    /// The open cells beside a closed one. No corner rule: the cell itself
    /// is in a wall, and the caller checks the line to each.
    fn around_closed(&self, c: usize) -> impl Iterator<Item = (usize, u32)> + '_ {
        let (x, y) = ((c % self.cols) as i32, (c / self.cols) as i32);
        STEPS.iter().filter_map(move |&(dx, dy, cost)| {
            let (nx, ny) = (x + dx, y + dy);
            let inside =
                nx >= 0 && ny >= 0 && (nx as usize) < self.cols && (ny as usize) < self.rows;
            if !inside {
                return None;
            }
            let n = ny as usize * self.cols + nx as usize;
            (!self.closed[n]).then_some((n, cost))
        })
    }

    /// The neighbour of `c` nearest the enemy, if any is nearer than `c`.
    /// Ties go to the first in a fixed order.
    fn downhill(&self, dist: &[u32], c: usize) -> Option<usize> {
        let mut best = (dist[c], None);
        for (n, _) in self.around(c) {
            if dist[n] < best.0 {
                best = (dist[n], Some(n));
            }
        }
        best.1
    }

    /// Where a drone of `team` at `from` should head to reach the nearest
    /// enemy round the walls: a point a few cells along the way. `None` if
    /// there is no way, or the enemy is in the drone's own cell.
    pub(crate) fn toward(&self, team: usize, from: [f32; 2], bars: &[Bar]) -> Option<[f32; 2]> {
        let dist = &self.dist[team];
        let mut at = self.cell(from);
        let mut first = None;
        if self.closed[at] || dist[at] == FAR {
            // Hard against a wall: step off it, on this side of it.
            let mut best = (FAR, None);
            for (n, _) in self.around_closed(at) {
                let to = self.centre(n);
                if dist[n] < best.0 && !bars.iter().any(|b| b.crosses(from, to)) {
                    best = (dist[n], Some(n));
                }
            }
            at = best.1?;
            first = Some(at);
        } else if dist[at] == 0 {
            return None;
        }
        for _ in 0..LOOK {
            let Some(next) = self.downhill(dist, at) else {
                break;
            };
            first.get_or_insert(next);
            at = next;
        }
        let ahead = self.centre(at);
        if bars.iter().any(|b| b.crosses(from, ahead)) {
            return first.map(|c| self.centre(c));
        }
        first.map(|_| ahead)
    }

    /// Whether every open cell can be reached from every other.
    #[cfg(test)]
    pub(crate) fn joined(&self) -> bool {
        let Some(start) = self.closed.iter().position(|&c| !c) else {
            return false;
        };
        let mut seen = vec![false; self.closed.len()];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(c) = stack.pop() {
            for (n, _) in self.around(c) {
                if !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        (0..seen.len()).all(|c| seen[c] || self.closed[c])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::barrier::Layout;

    /// One wall down the middle of a 400 by 300 field, with a way round at
    /// the bottom only: the wall runs off the top.
    fn walled() -> (Routes, Vec<Bar>) {
        let mut bars = Layout::Bar.bars(400.0, 300.0);
        bars[0].min[1] = -100.0;
        bars[0].max[1] = 200.0;
        (Routes::new(400.0, 300.0, &bars), bars)
    }

    #[test]
    fn a_route_leads_round_the_end_of_a_wall() {
        let (mut routes, bars) = walled();
        routes.fill(0, [[300.0, 60.0]].into_iter(), &bars);
        // Follow the route from the far side of the wall, a few cells at a
        // time. It must arrive, and never pass through the wall.
        let mut at = [100.0, 60.0];
        let mut lowest = at[1];
        for _ in 0..200 {
            let Some(next) = routes.toward(0, at, &bars) else {
                break;
            };
            assert!(!bars[0].crosses(at, next), "{at:?} to {next:?}");
            at = next;
            lowest = lowest.max(at[1]);
        }
        // The wall ends at 200, and a line along its end is not through it.
        assert!(lowest >= 200.0, "never went round the bottom: {lowest}");
        assert!(
            (at[0] - 300.0).abs() < 16.0 && (at[1] - 60.0).abs() < 16.0,
            "{at:?}"
        );
    }

    #[test]
    fn a_drone_against_a_wall_steps_off_it_on_its_own_side() {
        let (mut routes, bars) = walled();
        routes.fill(0, [[300.0, 60.0]].into_iter(), &bars);
        // Touching the left face of the wall, level with the enemy.
        let from = [bars[0].min[0] - 0.5, 60.0];
        let to = routes.toward(0, from, &bars).expect("a way");
        assert!(to[0] < bars[0].min[0], "{to:?}");
        // And an enemy touching the right face is reached from the right.
        routes.fill(0, [[bars[0].max[0] + 0.5, 60.0]].into_iter(), &bars);
        let near = routes.cell([bars[0].max[0] + 20.0, 60.0]);
        let over = routes.cell([bars[0].min[0] - 20.0, 60.0]);
        assert!(routes.dist[0][near] < 60, "{}", routes.dist[0][near]);
        assert!(routes.dist[0][over] > 200, "{}", routes.dist[0][over]);
    }

    #[test]
    fn there_is_no_route_without_an_enemy_or_through_a_closed_wall() {
        let (mut routes, mut bars) = walled();
        routes.fill(0, std::iter::empty(), &bars);
        assert_eq!(routes.toward(0, [100.0, 60.0], &bars), None);
        // In the enemy's own cell there is nowhere further to go.
        routes.fill(0, [[100.0, 60.0]].into_iter(), &bars);
        assert_eq!(routes.toward(0, [101.0, 61.0], &bars), None);
        // Close the gap at the bottom: the two halves no longer join.
        bars[0].max[1] = 400.0;
        let mut shut = Routes::new(400.0, 300.0, &bars);
        assert!(!shut.joined());
        shut.fill(0, [[300.0, 60.0]].into_iter(), &bars);
        assert_eq!(shut.toward(0, [100.0, 60.0], &bars), None);
        assert!(routes.joined());
    }
}
