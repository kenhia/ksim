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
        Routes {
            cols,
            rows,
            closed,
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
            ok.then(|| ((y + dy) as usize * self.cols + (x + dx) as usize, cost))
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
