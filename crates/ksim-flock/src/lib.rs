//! Flocking drone combat: two fleets of drones that flock, dogfight and win or
//! lose on local superiority.
//!
//! This crate is the headless simulation core. It must never depend on a
//! window or a GPU, so it can run in tests, benchmarks and balance sweeps.
//! The rules are a port of `poc/flock.html`, written up in
//! `docs/flock-poc.md`.
//!
//! A battle is a pure function of its [`Config`]: the same config replays
//! exactly on the same machine. Replays are not promised across platforms,
//! because `sin` and `cos` may differ in their last bit.
//!
//! Two properties are deliberate and tested:
//!
//! - **Nothing depends on the order drones are visited in.** Every drone reads
//!   the previous step's positions and writes into separate buffers, damage is
//!   applied after everyone has acted, and per-drone randomness is hashed, not
//!   drawn from a shared generator.
//! - **Neighbour scans are never capped.** The prototype capped them, scanned
//!   cells in a fixed order, and handed one side mirror-match wins like 454–0.

// The step is numeric code over parallel arrays, where an index is clearer
// than zipping eight iterators together.
#![allow(clippy::needless_range_loop)]

mod formation;
mod rng;
mod score;

pub use formation::Formation;
pub use rng::hash01;
use rng::Rng;
pub use score::Tally;
use std::f32::consts::TAU;

/// Seconds of simulated time per [`Flock::step`].
pub const DT: f32 = 1.0 / 60.0;

/// Spatial grid cell size, which is also how far a drone can see.
const CELL: f32 = 48.0;
const SIGHT2: f32 = CELL * CELL;
/// Drones closer than this push apart, friend or foe.
const SEPARATION: f32 = 13.0;
const SEPARATION2: f32 = SEPARATION * SEPARATION;
/// Weapon range. Must not exceed [`CELL`].
const RANGE: f32 = 44.0;
const RANGE2: f32 = RANGE * RANGE;
/// An enemy this close with its nose on a drone makes that drone break away.
const THREAT2: f32 = (RANGE * 1.3) * (RANGE * 1.3);
/// Cosine of half the firing arc, about 23 degrees either side of the nose.
const ARC: f32 = 0.92;
/// Cosine of the cone within which an enemy counts as lined up on a drone.
const THREAT_ARC: f32 = 0.8;
const COOLDOWN: f32 = 0.55;
const HIT_POINTS: f32 = 6.0;
const MAX_SPEED: f32 = 95.0;
/// Drones cannot stop, like aircraft.
pub(crate) const MIN_SPEED: f32 = 45.0;
const MAX_ACCEL: f32 = 260.0;
/// Seconds of target lead when pursuing.
const LEAD: f32 = 0.25;
/// Width of the soft wall that turns drones back from the field's edge.
const WALL: f32 = 36.0;
/// How far ahead, in seconds, a drone looks when steering around rocks.
const ROCK_LOOKAHEAD: f32 = 0.3;
const ROCK_MARGIN: f32 = 28.0;
/// A side below this fraction of its starting strength stops retreating.
const LAST_STAND: f32 = 0.06;
/// A battle still undecided after this many simulated seconds is called.
pub const TIME_LIMIT: f32 = 240.0;

/// How a fleet weighs the rules every drone follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doctrine {
    pub name: &'static str,
    /// Pull toward nearby teammates.
    pub cohesion: f32,
    /// Matching nearby teammates' velocity.
    pub alignment: f32,
    /// Push away from anything too close.
    pub separation: f32,
    /// Eagerness to pursue the chosen target.
    pub attack: f32,
    /// How badly outnumbered nearby before a drone breaks off to regroup.
    pub nerve: f32,
    /// How wide the two wings swing on the approach.
    pub flank: f32,
    /// Multiplier on top speed.
    pub speed: f32,
}

impl Doctrine {
    pub const SWARM: Doctrine = Doctrine::new("Swarm", [0.5, 0.6, 1.6, 1.4, 3.0, 0.0, 1.00]);
    pub const PHALANX: Doctrine = Doctrine::new("Phalanx", [1.3, 1.2, 1.3, 0.9, 1.6, 0.0, 0.88]);
    pub const PINCER: Doctrine = Doctrine::new("Pincer", [0.8, 1.0, 1.4, 1.2, 1.9, 1.0, 1.00]);
    pub const SKIRMISH: Doctrine = Doctrine::new("Skirmish", [0.9, 0.9, 1.5, 1.2, 1.0, 0.4, 1.08]);

    pub const ALL: [Doctrine; 4] = [Self::SWARM, Self::PHALANX, Self::PINCER, Self::SKIRMISH];

    const fn new(name: &'static str, w: [f32; 7]) -> Doctrine {
        Doctrine {
            name,
            cohesion: w[0],
            alignment: w[1],
            separation: w[2],
            attack: w[3],
            nerve: w[4],
            flank: w[5],
            speed: w[6],
        }
    }

    pub fn from_name(name: &str) -> Option<Doctrine> {
        Self::ALL
            .into_iter()
            .find(|d| d.name.eq_ignore_ascii_case(name))
    }
}

/// Everything that determines a battle.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub width: f32,
    pub height: f32,
    /// Drones on team 0 (left) and team 1 (right). The sides need not match.
    pub size: [usize; 2],
    /// Doctrine for team 0 (left) and team 1 (right).
    pub doctrine: [Doctrine; 2],
    pub formation: [Formation; 2],
    /// Number of drifting rocks.
    pub rocks: usize,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            width: 1024.0,
            height: 768.0,
            size: [700; 2],
            doctrine: [Doctrine::SWARM, Doctrine::PINCER],
            formation: [Formation::Block, Formation::Block],
            rocks: 0,
            seed: 1,
        }
    }
}

/// A drifting obstacle. Solid, and it blocks line of fire.
#[derive(Clone, Debug, PartialEq)]
pub struct Rock {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    /// Current rotation in radians. Cosmetic.
    pub rotation: f32,
    pub spin: f32,
    /// Outline radii as fractions of `radius`, evenly spaced. Cosmetic.
    pub outline: [f32; 11],
}

/// A living drone, as handed to a renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drone {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub team: u8,
}

/// A shot fired during the last step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub team: u8,
}

/// A drone destroyed during the last step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Death {
    pub at: [f32; 2],
    pub team: u8,
}

/// How a finished battle ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The team with more drones left, by elimination or at the time limit.
    Win(u8),
    Draw,
}

/// One battle in progress.
/// `Act::fired_at` when the drone did not fire.
const NO_TARGET: u32 = u32::MAX;
/// Below this many drones per thread, starting a thread costs more than it saves.
const MIN_DRONES_PER_THREAD: usize = 300;

/// One drone's decision for a step: where it will be, and whom it shot.
#[derive(Clone, Copy, Debug, Default)]
struct Act {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    cooldown: f32,
    fired_at: u32,
}

/// What every drone knows about the battle as a whole during one step.
#[derive(Clone, Copy)]
struct Frame {
    /// Each fleet's centre.
    cx: [f32; 2],
    cy: [f32; 2],
    /// True for a fleet reduced so far that it no longer retreats.
    last_stand: [bool; 2],
}

#[derive(Clone, Debug)]
pub struct Flock {
    pub width: f32,
    pub height: f32,
    /// Starting strength of each side.
    pub start: [usize; 2],
    /// May be changed between steps; takes effect on the next one.
    pub doctrine: [Doctrine; 2],
    pub rocks: Vec<Rock>,
    /// Living drones on each team.
    pub count: [usize; 2],
    /// Simulated seconds elapsed.
    pub time: f32,
    /// Shots fired during the last step.
    pub shots: Vec<Shot>,
    /// Drones destroyed during the last step.
    pub deaths: Vec<Death>,

    seed: u64,
    step_no: u64,
    px: Vec<f32>,
    py: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    // Next-step state, written during a step and swapped in at its end.
    /// What each drone decided this step; applied once all have decided.
    acts: Vec<Act>,
    /// Threads the step may use. Results never depend on it.
    pub threads: usize,
    hp: Vec<f32>,
    cooldown: Vec<f32>,
    damage: Vec<f32>,
    team: Vec<u8>,
    alive: Vec<bool>,
    wing: Vec<f32>,
    // Spatial hash, rebuilt every step by counting sort.
    cols: usize,
    rows: usize,
    cell_of: Vec<u32>,
    cell_start: Vec<u32>,
    cell_cursor: Vec<u32>,
    cell_items: Vec<u32>,
    // Copies of position, velocity and team in cell order, so a neighbour
    // scan reads memory in sequence. Same values as the arrays above.
    gx: Vec<f32>,
    gy: Vec<f32>,
    gvx: Vec<f32>,
    gvy: Vec<f32>,
    gteam: Vec<u8>,
}

/// Unit vector and length; a zero vector yields a zero direction, not NaN.
fn unit(x: f32, y: f32) -> (f32, f32, f32) {
    let len = x.hypot(y);
    if len > 0.0 {
        (x / len, y / len, len)
    } else {
        (0.0, 0.0, 0.0)
    }
}

fn shot_blocked(rocks: &[Rock], from: [f32; 2], to: [f32; 2]) -> bool {
    let (sx, sy) = (to[0] - from[0], to[1] - from[1]);
    let len2 = sx * sx + sy * sy;
    rocks.iter().any(|o| {
        let u = if len2 > 0.0 {
            (((o.x - from[0]) * sx + (o.y - from[1]) * sy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (dx, dy) = (from[0] + sx * u - o.x, from[1] + sy * u - o.y);
        dx * dx + dy * dy < o.radius * o.radius * 0.85
    })
}

impl Flock {
    pub fn new(cfg: &Config) -> Flock {
        let mut rng = Rng::new(cfg.seed);
        let n = cfg.size[0] + cfg.size[1];
        let (w, h) = (cfg.width, cfg.height);
        let cols = ((w / CELL).ceil() as usize).max(1);
        let rows = ((h / CELL).ceil() as usize).max(1);

        let mut flock = Flock {
            width: w,
            height: h,
            start: cfg.size,
            doctrine: cfg.doctrine,
            rocks: Vec::with_capacity(cfg.rocks),
            count: cfg.size,
            time: 0.0,
            shots: Vec::new(),
            deaths: Vec::new(),
            seed: cfg.seed,
            step_no: 0,
            px: vec![0.0; n],
            py: vec![0.0; n],
            vx: vec![0.0; n],
            vy: vec![0.0; n],
            acts: vec![Act::default(); n],
            threads: std::thread::available_parallelism().map_or(1, |t| t.get()),
            hp: vec![HIT_POINTS; n],
            cooldown: vec![0.0; n],
            damage: vec![0.0; n],
            team: vec![0; n],
            alive: vec![true; n],
            wing: vec![0.0; n],
            cols,
            rows,
            cell_of: vec![0; n],
            cell_start: vec![0; cols * rows + 1],
            cell_cursor: vec![0; cols * rows],
            cell_items: vec![0; n],
            gx: vec![0.0; n],
            gy: vec![0.0; n],
            gvx: vec![0.0; n],
            gvy: vec![0.0; n],
            gteam: vec![0; n],
        };

        // Teams are interleaved for as long as both have drones left to place,
        // and each drone belongs to one of two wings. `k` counts within a team.
        let order = (0..cfg.size[0].max(cfg.size[1]))
            .flat_map(|k| [(0u8, k), (1u8, k)])
            .filter(|&(team, k)| k < cfg.size[team as usize]);
        for (i, (team, k)) in order.enumerate() {
            let [x, y, vx, vy] = cfg.formation[team as usize].place(team, k, w, h, &mut rng);
            flock.team[i] = team;
            flock.wing[i] = if k % 2 == 1 { 1.0 } else { -1.0 };
            flock.px[i] = x;
            flock.py[i] = y;
            flock.vx[i] = vx;
            flock.vy[i] = vy;
            flock.cooldown[i] = rng.f32() * COOLDOWN;
        }

        for _ in 0..cfg.rocks {
            let (sin, cos) = (rng.f32() * TAU).sin_cos();
            let speed = 8.0 + rng.f32() * 16.0;
            let mut outline = [0.0; 11];
            for o in &mut outline {
                *o = 0.78 + rng.f32() * 0.27;
            }
            flock.rocks.push(Rock {
                x: w * (0.3 + 0.4 * rng.f32()),
                y: h * (0.15 + 0.7 * rng.f32()),
                vx: cos * speed,
                vy: sin * speed,
                radius: 22.0 + rng.f32() * 40.0,
                rotation: rng.f32() * TAU,
                spin: (rng.f32() - 0.5) * 0.4,
                outline,
            });
        }
        flock
    }

    /// Living drones, for drawing.
    pub fn drones(&self) -> impl Iterator<Item = Drone> + '_ {
        (0..self.px.len())
            .filter(|&i| self.alive[i])
            .map(|i| Drone {
                x: self.px[i],
                y: self.py[i],
                vx: self.vx[i],
                vy: self.vy[i],
                team: self.team[i],
            })
    }

    pub fn finished(&self) -> bool {
        self.count[0] == 0 || self.count[1] == 0 || self.time > TIME_LIMIT
    }

    pub fn outcome(&self) -> Option<Outcome> {
        if !self.finished() {
            return None;
        }
        Some(match self.count[0].cmp(&self.count[1]) {
            std::cmp::Ordering::Greater => Outcome::Win(0),
            std::cmp::Ordering::Less => Outcome::Win(1),
            std::cmp::Ordering::Equal => Outcome::Draw,
        })
    }

    /// Starting and remaining strength, for scoring.
    pub fn tally(&self) -> Tally {
        Tally {
            start: self.start,
            left: self.count,
        }
    }

    /// Step until the battle is decided or the time limit passes.
    pub fn run(&mut self) -> Outcome {
        loop {
            if let Some(outcome) = self.outcome() {
                return outcome;
            }
            self.step();
        }
    }

    /// A fingerprint of the whole state, for checking that a battle replays.
    pub fn checksum(&self) -> u64 {
        let mut h = 0xCBF2_9CE4_8422_2325u64 ^ self.step_no;
        for i in 0..self.px.len() {
            let word = if self.alive[i] {
                ((self.px[i].to_bits() as u64) << 32) | self.py[i].to_bits() as u64
            } else {
                u64::MAX
            };
            h = (h ^ word).wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }

    fn build_grid(&mut self) {
        self.cell_start.fill(0);
        for i in 0..self.px.len() {
            if !self.alive[i] {
                continue;
            }
            let gx = ((self.px[i] / CELL) as usize).min(self.cols - 1);
            let gy = ((self.py[i] / CELL) as usize).min(self.rows - 1);
            let c = gy * self.cols + gx;
            self.cell_of[i] = c as u32;
            self.cell_start[c + 1] += 1;
        }
        for c in 0..self.cols * self.rows {
            self.cell_start[c + 1] += self.cell_start[c];
            self.cell_cursor[c] = self.cell_start[c];
        }
        for i in 0..self.px.len() {
            if self.alive[i] {
                let c = self.cell_of[i] as usize;
                let slot = self.cell_cursor[c] as usize;
                self.cell_items[slot] = i as u32;
                self.gx[slot] = self.px[i];
                self.gy[slot] = self.py[i];
                self.gvx[slot] = self.vx[i];
                self.gvy[slot] = self.vy[i];
                self.gteam[slot] = self.team[i];
                self.cell_cursor[c] += 1;
            }
        }
    }

    /// Advance the battle by [`DT`] seconds.
    pub fn step(&mut self) {
        self.shots.clear();
        self.deaths.clear();
        let (w, h) = (self.width, self.height);
        let n = self.px.len();

        // Rocks drift and wrap around the field.
        for o in &mut self.rocks {
            let m = o.radius + 12.0;
            o.x += o.vx * DT;
            o.y += o.vy * DT;
            o.rotation += o.spin * DT;
            if o.x > w + m {
                o.x = -m;
            } else if o.x < -m {
                o.x = w + m;
            }
            if o.y > h + m {
                o.y = -m;
            } else if o.y < -m {
                o.y = h + m;
            }
        }

        // Fleet centroids: the only global knowledge a drone has.
        let (mut cx, mut cy) = ([0.0f32; 2], [0.0f32; 2]);
        for i in 0..n {
            if self.alive[i] {
                let t = self.team[i] as usize;
                cx[t] += self.px[i];
                cy[t] += self.py[i];
            }
        }
        for t in 0..2 {
            let c = self.count[t].max(1) as f32;
            cx[t] /= c;
            cy[t] /= c;
        }
        let last_stand = [0, 1].map(|t| (self.count[t] as f32) < self.start[t] as f32 * LAST_STAND);

        self.build_grid();

        // Every drone decides from the same picture of the world. Deciding
        // only reads, so it can be shared out across threads.
        let frame = Frame { cx, cy, last_stand };
        let mut acts = std::mem::take(&mut self.acts);
        self.decide(&mut acts, &frame);

        // Shots first, while positions are still the ones everyone aimed at.
        // This pass is serial and in drone order, so the list of shots and
        // the damage never depend on how the deciding was shared out.
        for i in 0..n {
            if !self.alive[i] || acts[i].fired_at == NO_TARGET {
                continue;
            }
            let j = acts[i].fired_at as usize;
            self.damage[j] += 1.0;
            self.shots.push(Shot {
                from: [self.px[i], self.py[i]],
                to: [self.px[j], self.py[j]],
                team: self.team[i],
            });
        }

        // Then move everyone and apply the damage, so shots are simultaneous.
        for i in 0..n {
            if !self.alive[i] {
                continue;
            }
            let act = acts[i];
            self.px[i] = act.x;
            self.py[i] = act.y;
            self.vx[i] = act.vx;
            self.vy[i] = act.vy;
            self.cooldown[i] = act.cooldown;
            if self.damage[i] > 0.0 {
                self.hp[i] -= self.damage[i];
                self.damage[i] = 0.0;
                if self.hp[i] <= 0.0 {
                    self.alive[i] = false;
                    self.count[self.team[i] as usize] -= 1;
                    self.deaths.push(Death {
                        at: [self.px[i], self.py[i]],
                        team: self.team[i],
                    });
                }
            }
        }
        self.acts = acts;

        self.time += DT;
        self.step_no += 1;
    }

    /// Fill `acts` for every living drone, on up to `self.threads` threads.
    fn decide(&self, acts: &mut [Act], frame: &Frame) {
        let n = acts.len();
        let living = self.count[0] + self.count[1];
        let threads = self
            .threads
            .clamp(1, (living / MIN_DRONES_PER_THREAD).max(1));
        let chunk = n.div_ceil(threads).max(1);
        let work = |first: usize, part: &mut [Act]| {
            for (k, act) in part.iter_mut().enumerate() {
                if self.alive[first + k] {
                    *act = self.act(first + k, frame);
                }
            }
        };
        if threads == 1 {
            return work(0, acts);
        }
        std::thread::scope(|scope| {
            let mut parts = acts.chunks_mut(chunk).enumerate();
            // This thread takes the first share itself.
            let mine = parts.next();
            for (c, part) in parts {
                let work = &work;
                scope.spawn(move || work(c * chunk, part));
            }
            if let Some((_, part)) = mine {
                work(0, part);
            }
        });
    }

    /// What drone `i` does this step. Reads the world, changes nothing.
    fn act(&self, i: usize, frame: &Frame) -> Act {
        let (w, h) = (self.width, self.height);
        let Frame { cx, cy, last_stand } = *frame;
        let mut cooldown = self.cooldown[i];
        let mut fired_at = NO_TARGET;
        {
            let t = self.team[i] as usize;
            let d = self.doctrine[t];
            let (x, y, vxi, vyi) = (self.px[i], self.py[i], self.vx[i], self.vy[i]);
            let (hx, hy, _) = unit(vxi, vyi);
            let c = self.cell_of[i] as usize;
            let (gx, gy) = (c % self.cols, c / self.cols);

            let (mut sep_x, mut sep_y) = (0.0f32, 0.0f32);
            let (mut ali_x, mut ali_y, mut coh_x, mut coh_y) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let (mut friends, mut enemies) = (0u32, 0u32);
            let (mut ex, mut ey) = (0.0f32, 0.0f32);
            let mut target: Option<usize> = None;
            let (mut best_score, mut target_d2) = (f32::INFINITY, SIGHT2);
            // The nearest enemy with its nose on this drone: heading and side.
            let mut threat: Option<(f32, f32, f32)> = None;
            let mut threat_d2 = THREAT2;

            for yy in gy.saturating_sub(1)..=(gy + 1).min(self.rows - 1) {
                for xx in gx.saturating_sub(1)..=(gx + 1).min(self.cols - 1) {
                    let cc = yy * self.cols + xx;
                    let (lo, hi) = (
                        self.cell_start[cc] as usize,
                        self.cell_start[cc + 1] as usize,
                    );
                    for k in lo..hi {
                        let j = self.cell_items[k] as usize;
                        if j == i {
                            continue;
                        }
                        let (dx, dy) = (self.gx[k] - x, self.gy[k] - y);
                        let d2 = dx * dx + dy * dy;
                        if d2 > SIGHT2 {
                            continue;
                        }
                        // The square root is only needed up close or for an enemy.
                        if d2 < SEPARATION2 && d2 > 0.0001 {
                            let dist = d2.sqrt();
                            let f = (1.0 - dist / SEPARATION) / dist;
                            sep_x -= dx * f;
                            sep_y -= dy * f;
                        }
                        if self.gteam[k] as usize == t {
                            friends += 1;
                            ali_x += self.gvx[k];
                            ali_y += self.gvy[k];
                            coh_x += self.gx[k];
                            coh_y += self.gy[k];
                            continue;
                        }
                        enemies += 1;
                        ex += self.gx[k];
                        ey += self.gy[k];
                        let dist = d2.sqrt().max(1e-6);
                        // Prefer targets ahead of the nose over ones merely close.
                        let score = d2 * (1.7 - (hx * dx + hy * dy) / dist);
                        if score < best_score {
                            best_score = score;
                            target_d2 = d2;
                            target = Some(j);
                        }
                        if d2 < threat_d2 {
                            let (ehx, ehy, _) = unit(self.gvx[k], self.gvy[k]);
                            if (ehx * -dx + ehy * -dy) / dist > THREAT_ARC {
                                threat_d2 = d2;
                                let side = if ehy * dx - ehx * dy >= 0.0 {
                                    1.0
                                } else {
                                    -1.0
                                };
                                threat = Some((ehx, ehy, side));
                            }
                        }
                    }
                }
            }

            // Steering: a weighted sum of roughly unit-length intentions.
            let (mut sx, mut sy) = (0.0f32, 0.0f32);
            if friends > 0 {
                let f = friends as f32;
                sx += (ali_x / f - vxi) / MAX_SPEED * d.alignment
                    + (coh_x / f - x) / CELL * d.cohesion;
                sy += (ali_y / f - vyi) / MAX_SPEED * d.alignment
                    + (coh_y / f - y) / CELL * d.cohesion;
            }
            if let Some((ehx, ehy, side)) = threat {
                // Someone is lined up on this drone: break across their nose.
                sx += -ehy * side * 1.1;
                sy += ehx * side * 1.1;
            }

            if let Some(j) = target {
                let e = enemies as f32;
                if !last_stand[t] && e > d.nerve * (friends as f32 + 1.0) {
                    // Outnumbered here: break off and fall back on the fleet.
                    let (ax, ay, _) = unit(x - ex / e, y - ey / e);
                    let (bx, by, _) = unit(cx[t] - x, cy[t] - y);
                    sx += ax * 1.3 + bx * 0.7;
                    sy += ay * 1.3 + by * 0.7;
                } else {
                    let (tx, ty, _) = unit(
                        self.px[j] + self.vx[j] * LEAD - x,
                        self.py[j] + self.vy[j] * LEAD - y,
                    );
                    sx += tx * d.attack;
                    sy += ty * d.attack;
                }
                // Firing needs the cooldown, the range, the target inside the
                // nose arc, and no rock in the way.
                if cooldown <= 0.0 && target_d2 < RANGE2 {
                    let to = [self.px[j], self.py[j]];
                    let dist = target_d2.sqrt().max(1e-6);
                    let on_nose = (hx * (to[0] - x) + hy * (to[1] - y)) / dist > ARC;
                    if on_nose && !shot_blocked(&self.rocks, [x, y], to) {
                        fired_at = j as u32;
                        let jitter = hash01(self.seed, i as u64, self.step_no);
                        cooldown = COOLDOWN * (0.8 + 0.4 * jitter);
                    }
                }
            } else {
                // Nothing in sight: head for the enemy fleet, wings swinging wide.
                let e = 1 - t;
                let (ax, ay, dist) = unit(cx[e] - cx[t], cy[e] - cy[t]);
                let off = self.wing[i] * d.flank * (h * 0.45).min(dist * 0.6);
                let (ox, oy, _) = unit(cx[e] - ay * off - x, cy[e] + ax * off - y);
                sx += ox * 0.6;
                sy += oy * 0.6;
            }
            cooldown -= DT;

            // Soft walls.
            if x < WALL {
                sx += (WALL - x) / WALL * 2.0;
            } else if x > w - WALL {
                sx -= (x - (w - WALL)) / WALL * 2.0;
            }
            if y < WALL {
                sy += (WALL - y) / WALL * 2.0;
            } else if y > h - WALL {
                sy -= (y - (h - WALL)) / WALL * 2.0;
            }

            let len = sx.hypot(sy);
            if len > 1.0 {
                sx /= len;
                sy /= len;
            }
            // Separation and rocks are added after the clamp, so intent can
            // never squeeze drones together or push them into a rock.
            sx += sep_x * d.separation;
            sy += sep_y * d.separation;
            for o in &self.rocks {
                let reach = o.radius + ROCK_MARGIN;
                let (dx, dy) = (
                    x + vxi * ROCK_LOOKAHEAD - o.x,
                    y + vyi * ROCK_LOOKAHEAD - o.y,
                );
                let d2 = dx * dx + dy * dy;
                if d2 < reach * reach {
                    let (ux, uy, dist) = unit(dx, dy);
                    let f = (reach - dist) / ROCK_MARGIN * 2.5;
                    sx += ux * f;
                    sy += uy * f;
                }
            }
            let len = sx.hypot(sy);
            if len > 2.2 {
                sx *= 2.2 / len;
                sy *= 2.2 / len;
            }

            let (mut nvx, mut nvy) = (vxi + sx * MAX_ACCEL * DT, vyi + sy * MAX_ACCEL * DT);
            let speed = nvx.hypot(nvy);
            let top = MAX_SPEED * d.speed;
            if speed > top {
                nvx *= top / speed;
                nvy *= top / speed;
            } else if speed < MIN_SPEED && speed > 0.0 {
                nvx *= MIN_SPEED / speed;
                nvy *= MIN_SPEED / speed;
            }

            // Rocks are solid. Two passes, because being pushed out of one
            // rock can push a drone into another that overlaps it.
            let (mut nx, mut ny) = (x + nvx * DT, y + nvy * DT);
            for _ in 0..2 {
                for o in &self.rocks {
                    let (ux, uy, dist) = unit(nx - o.x, ny - o.y);
                    if dist < o.radius {
                        nx = o.x + ux * o.radius;
                        ny = o.y + uy * o.radius;
                    }
                }
            }
            Act {
                x: nx,
                y: ny,
                vx: nvx,
                vy: nvy,
                cooldown,
                fired_at,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(seed: u64) -> Config {
        Config {
            width: 640.0,
            height: 480.0,
            size: [120; 2],
            seed,
            ..Config::default()
        }
    }

    #[test]
    fn a_battle_replays_exactly_from_its_seed() {
        let cfg = Config {
            rocks: 3,
            formation: [Formation::Wedge, Formation::Squadrons],
            ..small(9)
        };
        let (mut a, mut b) = (Flock::new(&cfg), Flock::new(&cfg));
        for _ in 0..600 {
            a.step();
            b.step();
        }
        assert_eq!(a.checksum(), b.checksum());
        assert_eq!(a.count, b.count);

        let mut other = Flock::new(&Config { seed: 10, ..cfg });
        for _ in 0..600 {
            other.step();
        }
        assert_ne!(a.checksum(), other.checksum());
    }

    #[test]
    fn a_battle_is_fought_and_decided() {
        let mut flock = Flock::new(&small(1));
        let outcome = flock.run();
        assert!(
            matches!(outcome, Outcome::Win(_)),
            "{outcome:?} at {}s",
            flock.time
        );
        assert!(flock.time < TIME_LIMIT, "ran to the time limit");
        assert!(flock.count[0] == 0 || flock.count[1] == 0);
    }

    /// Sharing the step out across threads must never change a battle.
    #[test]
    fn the_thread_count_never_changes_the_result() {
        let cfg = Config {
            size: [900, 700],
            rocks: 4,
            formation: [Formation::Wedge, Formation::Ring],
            ..small(5)
        };
        let run = |threads: usize| {
            let mut flock = Flock::new(&cfg);
            flock.threads = threads;
            let mut shots = 0;
            for _ in 0..400 {
                flock.step();
                shots += flock.shots.len();
            }
            (flock.checksum(), flock.count, shots)
        };
        let single = run(1);
        assert!(single.2 > 0, "nobody fired");
        for threads in [2, 3, 5, 16] {
            assert_eq!(run(threads), single, "{threads} threads");
        }
    }

    /// The regression test for the prototype's fairness bug, where an
    /// order-dependent neighbour cap gave the left side wins like 454-0.
    /// With identical doctrine and formation, neither side may be favoured.
    #[test]
    fn mirror_matches_favour_neither_side() {
        for doctrine in [Doctrine::SWARM, Doctrine::PHALANX] {
            let battles = 24;
            let mut wins = [0u32; 2];
            let mut survivors = [0usize; 2];
            for seed in 0..battles {
                let cfg = Config {
                    doctrine: [doctrine; 2],
                    ..small(seed)
                };
                let mut flock = Flock::new(&cfg);
                if let Outcome::Win(team) = flock.run() {
                    wins[team as usize] += 1;
                }
                survivors[0] += flock.count[0];
                survivors[1] += flock.count[1];
            }
            // For a fair coin, 24 flips land outside 5..=19 about once in 650.
            assert!(
                (5..=19).contains(&wins[0]),
                "{}: left won {} of {battles}, right {} (survivors {survivors:?})",
                doctrine.name,
                wins[0],
                wins[1],
            );
        }
    }

    /// Unequal sides must not bring a side bias back: the bigger fleet should
    /// do as well from the right as from the left.
    #[test]
    fn the_bigger_side_does_as_well_from_either_side() {
        let battles = 16;
        let mut wins = [0u32; 2];
        let mut survivors = [0usize; 2];
        for big_side in 0..2 {
            for seed in 0..battles {
                let mut size = [80; 2];
                size[big_side] = 110;
                let cfg = Config {
                    size,
                    doctrine: [Doctrine::SWARM; 2],
                    ..small(seed)
                };
                let mut flock = Flock::new(&cfg);
                assert_eq!(flock.count, size);
                if flock.run() == Outcome::Win(big_side as u8) {
                    wins[big_side] += 1;
                }
                survivors[big_side] += flock.count[big_side];
            }
        }
        assert!(
            wins[0] >= 14 && wins[1] >= 14,
            "the bigger side won {wins:?} of {battles}"
        );
        let (lo, hi) = (
            survivors[0].min(survivors[1]),
            survivors[0].max(survivors[1]),
        );
        assert!(
            hi as f32 <= lo as f32 * 1.2,
            "survivors when bigger on the left and right: {survivors:?}"
        );
    }

    #[test]
    fn a_one_sided_field_is_already_decided() {
        let flock = Flock::new(&Config {
            size: [40, 0],
            ..small(1)
        });
        assert_eq!(flock.outcome(), Some(Outcome::Win(0)));
        assert_eq!(flock.drones().count(), 40);
    }

    #[test]
    fn drones_stay_out_of_rocks_and_on_the_field() {
        let cfg = Config {
            rocks: 8,
            formation: [Formation::Scatter, Formation::Ring],
            ..small(4)
        };
        let mut flock = Flock::new(&cfg);
        for _ in 0..900 {
            flock.step();
            for d in flock.drones() {
                assert!(d.x.is_finite() && d.y.is_finite());
                assert!((-50.0..=cfg.width + 50.0).contains(&d.x), "x = {}", d.x);
                assert!((-50.0..=cfg.height + 50.0).contains(&d.y), "y = {}", d.y);
                // Rocks drift up to 0.4 a step after drones are placed, so the
                // edge is soft by that much. Where two rocks overlap, a drone
                // pushed out of one ends on the surface of the other, which can
                // be well inside the first. Anything else inside a rock is a bug.
                let gaps = flock
                    .rocks
                    .iter()
                    .map(|o| (d.x - o.x).hypot(d.y - o.y) - o.radius);
                let deepest = gaps.clone().fold(f32::INFINITY, f32::min);
                let on_a_surface = gaps.clone().any(|gap| gap.abs() <= 1.5);
                assert!(
                    deepest > -1.5 || on_a_surface,
                    "drone {deepest} inside a rock"
                );
            }
        }
    }

    #[test]
    fn rocks_block_line_of_fire() {
        let rock = Rock {
            x: 50.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            radius: 10.0,
            rotation: 0.0,
            spin: 0.0,
            outline: [1.0; 11],
        };
        let rocks = [rock];
        assert!(shot_blocked(&rocks, [0.0, 0.0], [100.0, 0.0]));
        assert!(!shot_blocked(&rocks, [0.0, 30.0], [100.0, 30.0]));
        assert!(!shot_blocked(&rocks, [0.0, 0.0], [30.0, 0.0]));
        assert!(!shot_blocked(&[], [0.0, 0.0], [100.0, 0.0]));
    }

    #[test]
    fn shots_and_deaths_are_reported_per_step() {
        let mut flock = Flock::new(&small(2));
        let (mut shots, mut deaths) = (0, 0);
        while !flock.finished() {
            flock.step();
            shots += flock.shots.len();
            deaths += flock.deaths.len();
        }
        let lost = flock.start[0] + flock.start[1] - flock.count[0] - flock.count[1];
        assert_eq!(deaths, lost);
        assert!(shots >= lost * HIT_POINTS as usize);
    }
}
