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

mod barrier;
mod formation;
mod rng;
mod route;
mod score;

pub use barrier::{Bar, Door, Doors, Layout, Phase, SLIDE, WARNING};
pub use formation::Formation;
pub use rng::hash01;
use rng::Rng;
use route::Routes;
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
/// How close to a bar a drone starts steering away from it.
const BAR_MARGIN: f32 = 28.0;
/// The most rocks a field holds. A rock that would break past this only bounces.
pub const MAX_ROCKS: usize = 40;
/// A rock smaller than this never breaks.
const ROCK_BREAK_RADIUS: f32 = 26.0;
/// A rock at least this big may break into three pieces rather than two.
const ROCK_THREE_RADIUS: f32 = 40.0;
/// Rocks closing slower than this, in units a second, only bounce.
const ROCK_BREAK_SPEED: f32 = 5.0;
/// How much of the closing speed a bounce gives back.
const ROCK_BOUNCE: f32 = 0.9;
/// No rock moves faster than this, however it has been knocked about. It is
/// below [`MIN_SPEED`], so a drone can always outrun a rock.
const ROCK_MAX_SPEED: f32 = 40.0;
/// How far, in units a step, two overlapping rocks are eased apart.
const ROCK_EASE: f32 = 0.6;
/// Half the width of an asteroid flow's lane.
const FLOW_HALF_WIDTH: f32 = 70.0;
/// A flow keeps about this many rocks on the field, on a field big enough
/// for them to be [`FLOW_SPACING`] apart.
const FLOW_ROCKS: f32 = 16.0;
const FLOW_SPACING: f32 = 80.0;
/// What a stream rock's speed averages, in units a second.
const FLOW_SPEED: f32 = 32.0;
/// In a flow, rocks stop breaking once this many loose ones are drifting
/// about, so the pieces never crowd the stream out of the field.
pub const FLOW_LOOSE_ROCKS: usize = MAX_ROCKS / 2;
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
    /// An asteroid flow: a stream of rocks crossing the field along one lane.
    pub flow: bool,
    /// Bars in a fixed layout. They may share a field with rocks and a flow:
    /// drones answer to both, and rocks pass through bars as if they were not
    /// there.
    pub barriers: Option<Layout>,
    /// Rooms and the maze are drawn from the seed. An even draw is its own
    /// image under a half turn; a lopsided one is not, so its ground may suit
    /// a side. The fixed layouts take no notice.
    pub lopsided: bool,
    /// Rooms and the maze may have doors, which open and shut on one timer
    /// through the battle. The fixed layouts take no notice.
    pub doors: bool,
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
            flow: false,
            barriers: None,
            lopsided: false,
            doors: false,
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
    /// Part of an asteroid flow: it leaves the field instead of wrapping.
    pub stream: bool,
}

/// The lane an asteroid flow follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    /// Where the middle of the lane meets the edge its rocks come in over.
    pub entry: [f32; 2],
    /// Unit direction of travel.
    pub dir: [f32; 2],
    /// Unit normal of the entry edge, pointing into the field.
    pub inward: [f32; 2],
}

impl Lane {
    /// The lane for a battle: a function of the seed and the field.
    ///
    /// A lane starts on the top or the right edge and passes near the centre.
    /// Half the time it is then turned half way round, so it starts on the
    /// bottom or the left instead. That makes a lane and its half-turn image
    /// equally likely, and a half turn is what swaps the two sides: one
    /// battle's lane may suit a side, a session's lanes do not.
    pub fn pick(seed: u64, w: f32, h: f32) -> Lane {
        let mut rng = Rng::new(seed ^ 0x464C_4F57_4C41_4E45);
        let through = [w * (0.38 + 0.24 * rng.f32()), h * (0.38 + 0.24 * rng.f32())];
        let along = 0.15 + 0.7 * rng.f32();
        let (entry, inward) = if rng.f32() < 0.5 {
            ([w * along, 0.0], [0.0, 1.0])
        } else {
            ([w, h * along], [-1.0, 0.0])
        };
        let (dx, dy, _) = unit(through[0] - entry[0], through[1] - entry[1]);
        let lane = Lane {
            entry,
            dir: [dx, dy],
            inward,
        };
        if rng.f32() < 0.5 {
            lane.half_turn(w, h)
        } else {
            lane
        }
    }

    /// The same lane after turning the field half way round.
    pub fn half_turn(self, w: f32, h: f32) -> Lane {
        Lane {
            entry: [w - self.entry[0], h - self.entry[1]],
            dir: [-self.dir[0], -self.dir[1]],
            inward: [-self.inward[0], -self.inward[1]],
        }
    }

    /// How far the lane runs before it leaves the field.
    fn length(&self, w: f32, h: f32) -> f32 {
        let reach = |from: f32, d: f32, size: f32| {
            if d > 0.0 {
                (size - from) / d
            } else if d < 0.0 {
                -from / d
            } else {
                f32::INFINITY
            }
        };
        reach(self.entry[0], self.dir[0], w).min(reach(self.entry[1], self.dir[1], h))
    }
}

/// An asteroid flow in progress.
#[derive(Clone, Copy, Debug)]
struct Flow {
    lane: Lane,
    /// Steps between one arrival and the next.
    interval: u64,
    /// The number of the next rock to arrive; rock `k` arrives at step
    /// `k * interval`.
    next: u64,
}

/// A rock that broke during a step, as it was just before breaking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Break {
    pub at: [f32; 2],
    pub radius: f32,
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
    /// One living drone of each fleet, the one nearest the other fleet's centre.
    beacon: [Option<[f32; 2]>; 2],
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
    /// Barriers: the walls, which never move, and after them the doors as
    /// far shut as they are now.
    pub bars: Vec<Bar>,
    /// How many of `bars` are walls.
    walls: usize,
    /// The doors and their timer, in a layout that has them.
    pub doors: Option<Doors>,
    /// Routes round the walls, for the layouts that have dead ends.
    routes: Option<Routes>,
    /// Living drones on each team.
    pub count: [usize; 2],
    /// Simulated seconds elapsed.
    pub time: f32,
    /// Shots fired during the last step.
    pub shots: Vec<Shot>,
    /// Drones destroyed during the last step.
    pub deaths: Vec<Death>,
    /// Rocks that broke during the last step.
    pub breaks: Vec<Break>,

    flow: Option<Flow>,
    seed: u64,
    /// Drawn from in a fixed order, and only by the serial rock pass.
    rock_rng: Rng,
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

fn shot_blocked(rocks: &[Rock], bars: &[Bar], from: [f32; 2], to: [f32; 2]) -> bool {
    if bars.iter().any(|b| b.crosses(from, to)) {
        return true;
    }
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
            bars: cfg.barriers.map_or(Vec::new(), |layout| {
                layout.bars_for(w, h, cfg.seed, cfg.lopsided)
            }),
            walls: 0,
            doors: cfg
                .barriers
                .filter(|_| cfg.doors)
                .and_then(|layout| layout.doors_for(w, h, cfg.seed, cfg.lopsided)),
            routes: None,
            count: cfg.size,
            time: 0.0,
            shots: Vec::new(),
            deaths: Vec::new(),
            breaks: Vec::new(),
            flow: None,
            seed: cfg.seed,
            rock_rng: Rng::new(cfg.seed ^ 0x524F_434B_5F52_4E47),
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
            let [x, y] = match cfg.barriers {
                Some(Layout::Rooms) => {
                    barrier::into_room(cfg.formation[team as usize], team, [x, y], w, h)
                }
                _ => [x, y],
            };
            flock.team[i] = team;
            flock.wing[i] = if k % 2 == 1 { 1.0 } else { -1.0 };
            flock.px[i] = x;
            flock.py[i] = y;
            flock.vx[i] = vx;
            flock.vy[i] = vy;
            flock.cooldown[i] = rng.f32() * COOLDOWN;
        }

        flock.walls = flock.bars.len();
        if cfg.barriers.is_some_and(Layout::drawn) {
            flock.routes = Some(match &flock.doors {
                None => Routes::new(w, h, &flock.bars),
                Some(doors) => {
                    let shut: Vec<Bar> = flock.bars.iter().copied().chain(doors.shut()).collect();
                    Routes::with_doors(w, h, &flock.bars, &shut)
                }
            });
        }
        flock.set_doors();
        if cfg.flow {
            flock.start_flow();
        }
        for _ in 0..cfg.rocks {
            let (sin, cos) = (rng.f32() * TAU).sin_cos();
            let speed = 8.0 + rng.f32() * 16.0;
            let mut outline = [0.0; 11];
            for o in &mut outline {
                *o = 0.78 + rng.f32() * 0.27;
            }
            let radius = 22.0 + rng.f32() * 40.0;
            // Rocks start clear of each other, or the battle would open with
            // a round of collisions nobody saw coming. A crowded field gives
            // up after a few tries and lets the first step ease them apart.
            let (mut x, mut y) = (0.0, 0.0);
            for _ in 0..16 {
                x = w * (0.3 + 0.4 * rng.f32());
                y = h * (0.15 + 0.7 * rng.f32());
                let clear = flock
                    .rocks
                    .iter()
                    .all(|o| (o.x - x).hypot(o.y - y) >= o.radius + radius);
                if clear {
                    break;
                }
            }
            flock.rocks.push(Rock {
                x,
                y,
                vx: cos * speed,
                vy: sin * speed,
                radius,
                rotation: rng.f32() * TAU,
                spin: (rng.f32() - 0.5) * 0.4,
                outline,
                stream: false,
            });
        }
        flock
    }

    /// The lane of this battle's asteroid flow, if it has one.
    pub fn lane(&self) -> Option<Lane> {
        self.flow.map(|flow| flow.lane)
    }

    /// Pick the lane and put the rocks on it that would be there had the
    /// flow been running all along, so a battle does not open on an empty
    /// lane. Only the middle of the field is filled: the fleets form up at
    /// the two ends, and a rock must not appear on top of them.
    fn start_flow(&mut self) {
        let (w, h) = (self.width, self.height);
        let lane = Lane::pick(self.seed, w, h);
        let length = lane.length(w, h);
        let spacing = (length / FLOW_ROCKS).max(FLOW_SPACING);
        let interval = ((spacing / FLOW_SPEED / DT) as u64).max(1);
        self.flow = Some(Flow {
            lane,
            interval,
            next: 0,
        });
        for back in 1..=(length / spacing) as u64 + 4 {
            let mut o = self.stream_rock(&lane, 0u64.wrapping_sub(back));
            let age = (back * interval) as f32 * DT;
            o.x += o.vx * age;
            o.y += o.vy * age;
            let middle = o.x > w * 0.27 && o.x < w * 0.73;
            if middle && o.y > -o.radius && o.y < h + o.radius {
                self.rocks.push(o);
            }
        }
    }

    /// Rock number `k` of the stream, as it arrives: just off the field and
    /// heading along the lane. A function of the seed and `k` alone, so the
    /// stream is the same whatever else has happened in the battle.
    fn stream_rock(&self, lane: &Lane, k: u64) -> Rock {
        let mut rng =
            Rng::new(self.seed ^ 0x5354_5245_414D ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        // Mostly too small to break; one in five is a big one.
        let radius = if rng.f32() < 0.2 {
            26.0 + 12.0 * rng.f32()
        } else {
            12.0 + 13.0 * rng.f32()
        };
        let speed = FLOW_SPEED - 6.0 + 12.0 * rng.f32();
        let across = (rng.f32() * 2.0 - 1.0) * FLOW_HALF_WIDTH;
        let [dx, dy] = lane.dir;
        let (x, y) = (lane.entry[0] - dy * across, lane.entry[1] + dx * across);
        // Back along the lane until the whole rock is off the field.
        let depth = (x - lane.entry[0]) * lane.inward[0] + (y - lane.entry[1]) * lane.inward[1];
        let slope = (dx * lane.inward[0] + dy * lane.inward[1]).max(0.2);
        let back = ((depth + radius + 2.0) / slope).max(0.0) + 30.0 * rng.f32();
        let mut outline = [0.0; 11];
        for o in &mut outline {
            *o = 0.78 + rng.f32() * 0.27;
        }
        Rock {
            x: x - dx * back,
            y: y - dy * back,
            vx: dx * speed,
            vy: dy * speed,
            radius,
            rotation: rng.f32() * 6.0,
            spin: (rng.f32() - 0.5) * 0.8,
            outline,
            stream: true,
        }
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
        // Rocks too, so a battle whose rocks went differently cannot pass for
        // the same battle. A field without rocks hashes as it always did.
        for o in &self.rocks {
            let word = ((o.x.to_bits() as u64) << 32) | o.y.to_bits() as u64;
            h = (h ^ word).wrapping_mul(0x0000_0100_0000_01B3);
            h = (h ^ o.radius.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01B3);
        }
        // And how far shut the doors are. A field without doors hashes as
        // it always did.
        if let Some(doors) = &self.doors {
            let word = doors.share(self.step_no).to_bits() as u64;
            h = (h ^ word).wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }

    /// The walls: the bars that never move.
    pub fn walls(&self) -> &[Bar] {
        &self.bars[..self.walls]
    }

    /// The doors as bars, as far shut as they are now.
    pub fn door_bars(&self) -> &[Bar] {
        &self.bars[self.walls..]
    }

    /// What the doors are doing now, and whether they are about to move.
    pub fn door_phase(&self) -> Option<(Phase, bool)> {
        let doors = self.doors.as_ref()?;
        Some((doors.phase(self.step_no), doors.about_to_move(self.step_no)))
    }

    /// Put the doors where the timer says they are at this step. Serial, and
    /// a function of the seed and the step number alone.
    fn set_doors(&mut self) {
        if let Some(doors) = &self.doors {
            self.bars.truncate(self.walls);
            self.bars.extend(doors.bars(self.step_no));
        }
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
        self.breaks.clear();
        let n = self.px.len();

        self.move_rocks();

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
            if self.count[t] == 0 {
                // Nobody left: the winners gather in the middle of the field
                // rather than chase a centre that would otherwise be the
                // top left corner.
                (cx[t], cy[t]) = (self.width / 2.0, self.height / 2.0);
            } else {
                let c = self.count[t] as f32;
                cx[t] /= c;
                cy[t] /= c;
            }
        }
        let last_stand = [0, 1].map(|t| (self.count[t] as f32) < self.start[t] as f32 * LAST_STAND);

        self.build_grid();

        // Every drone decides from the same picture of the world. Deciding
        // only reads, so it can be shared out across threads.
        // Among barriers a fleet mopping up needs a real drone to head for:
        // the centre of a few scattered survivors is often empty ground
        // behind a wall. Ties go to the lower number, whatever the threads.
        let mut beacon = [None; 2];
        let mut best = [f32::INFINITY; 2];
        for i in 0..n {
            if !self.bars.is_empty() && self.alive[i] {
                let t = self.team[i] as usize;
                let (dx, dy) = (self.px[i] - cx[1 - t], self.py[i] - cy[1 - t]);
                let d2 = dx * dx + dy * dy;
                if d2 < best[t] {
                    best[t] = d2;
                    beacon[t] = Some([self.px[i], self.py[i]]);
                }
            }
        }
        let frame = Frame {
            cx,
            cy,
            last_stand,
            beacon,
        };
        // Routes are refreshed for one fleet at a time, each every fourth
        // step: drones move a tenth of a cell in a step.
        // When the doors start to close or to open the ground changes, and
        // both fleets are refreshed at once.
        if let Some(mut routes) = self.routes.take() {
            let in_the_way = self
                .doors
                .as_ref()
                .is_some_and(|d| d.in_the_way(self.step_no));
            let changed = routes.set_shut(in_the_way);
            for t in 0..2 {
                if self.step_no == 0 || changed || self.step_no % 4 == 2 * t as u64 {
                    let enemies = (0..n)
                        .filter(|&i| self.alive[i] && self.team[i] as usize != t)
                        .map(|i| [self.px[i], self.py[i]]);
                    let own = (0..n)
                        .filter(|&i| self.alive[i] && self.team[i] as usize == t)
                        .map(|i| [self.px[i], self.py[i]]);
                    routes.fill(t, enemies, own, &self.bars);
                }
            }
            self.routes = Some(routes);
        }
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
        self.set_doors();
        self.clear_doorways();
    }

    /// A door that slides shut moves a little each step, and may come to
    /// overlap a drone that was standing in the doorway. Such a drone is put
    /// out to whichever side of the door is nearer, never along it: the end
    /// of a door runs into walls, and a drone swept there would be cornered.
    /// So nobody is ever left inside a door. Serial and in drone order.
    fn clear_doorways(&mut self) {
        let Some(doors) = &self.doors else {
            return;
        };
        if doors.phase(self.step_no) != Phase::Closing {
            return;
        }
        let share = doors.share(self.step_no);
        for i in 0..self.px.len() {
            if !self.alive[i] {
                continue;
            }
            let mut p = [self.px[i], self.py[i]];
            // Stepping out of a door beside a wall can mean entering the
            // wall, and leaving that can mean entering the door again.
            for _ in 0..3 {
                let mut moved = false;
                for door in &doors.doors {
                    if let Some(to) = door.put_out(share, p) {
                        (p, moved) = (to, true);
                    }
                }
                if !moved {
                    break;
                }
                for b in self.walls() {
                    if b.holds(p, 0.0) {
                        p = b.surface(p).0;
                    }
                }
            }
            [self.px[i], self.py[i]] = p;
        }
    }

    /// Rocks drift, wrap around the field, bounce off each other and break.
    ///
    /// Serial and in rock order, with its own random source, so what the
    /// rocks do depends on the seed and nothing else.
    fn move_rocks(&mut self) {
        let (w, h) = (self.width, self.height);
        // The stream: arrivals are due by the step number alone. One that
        // finds the field full is skipped, not put off.
        if let Some(mut flow) = self.flow {
            while flow.next * flow.interval <= self.step_no {
                if self.rocks.len() < MAX_ROCKS {
                    let o = self.stream_rock(&flow.lane, flow.next);
                    self.rocks.push(o);
                }
                flow.next += 1;
            }
            self.flow = Some(flow);
        }
        for o in &mut self.rocks {
            let m = o.radius + 12.0;
            o.x += o.vx * DT;
            o.y += o.vy * DT;
            o.rotation += o.spin * DT;
            if o.stream {
                continue;
            }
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

        // A stream rock is gone once it is off the field and still heading
        // away from it, wherever it has been knocked to.
        self.rocks.retain(|o| {
            let m = o.radius + 12.0;
            let leaving = (o.x > w + m && o.vx > 0.0)
                || (o.x < -m && o.vx < 0.0)
                || (o.y > h + m && o.vy > 0.0)
                || (o.y < -m && o.vy < 0.0);
            !(o.stream && leaving)
        });

        // Every pair, lower index first. `breaking[i]` holds the direction
        // rock `i` was hit from, for the rocks this step breaks.
        let count = self.rocks.len();
        let mut breaking: Vec<Option<[f32; 2]>> = vec![None; count];
        for a in 0..count {
            for b in a + 1..count {
                let (ra, rb) = (self.rocks[a].radius, self.rocks[b].radius);
                let (dx, dy) = (
                    self.rocks[b].x - self.rocks[a].x,
                    self.rocks[b].y - self.rocks[a].y,
                );
                let reach = ra + rb;
                if dx * dx + dy * dy >= reach * reach {
                    continue;
                }
                // Two rocks on the same spot part along a fixed axis.
                let (mut nx, mut ny, dist) = unit(dx, dy);
                if dist == 0.0 {
                    (nx, ny) = (1.0, 0.0);
                }
                // A rock weighs as much as its area.
                let (ia, ib) = (1.0 / (ra * ra), 1.0 / (rb * rb));
                let ease = (reach - dist).min(ROCK_EASE) / (ia + ib);
                self.rocks[a].x -= nx * ease * ia;
                self.rocks[a].y -= ny * ease * ia;
                self.rocks[b].x += nx * ease * ib;
                self.rocks[b].y += ny * ease * ib;

                let closing = (self.rocks[a].vx - self.rocks[b].vx) * nx
                    + (self.rocks[a].vy - self.rocks[b].vy) * ny;
                if closing <= 0.0 {
                    continue;
                }
                let push = (1.0 + ROCK_BOUNCE) * closing / (ia + ib);
                self.rocks[a].vx -= nx * push * ia;
                self.rocks[a].vy -= ny * push * ia;
                self.rocks[b].vx += nx * push * ib;
                self.rocks[b].vy += ny * push * ib;

                // Both rocks roll, hit or miss, so the rolls a battle makes
                // never depend on which rocks were big enough to break.
                let chance = (closing / 40.0).clamp(0.2, 0.75);
                for (i, from) in [(a, [-nx, -ny]), (b, [nx, ny])] {
                    let roll = self.rock_rng.f32();
                    if closing > ROCK_BREAK_SPEED
                        && roll < chance
                        && self.rocks[i].radius >= ROCK_BREAK_RADIUS
                    {
                        breaking[i].get_or_insert(from);
                    }
                }
            }
        }

        for i in 0..count {
            if let Some(from) = breaking[i] {
                self.break_rock(i, from);
            }
        }
        for o in &mut self.rocks {
            let speed = o.vx.hypot(o.vy);
            if speed > ROCK_MAX_SPEED {
                o.vx *= ROCK_MAX_SPEED / speed;
                o.vy *= ROCK_MAX_SPEED / speed;
            }
        }
    }

    /// Replace rock `i` with two or three pieces that fly apart. `from` is
    /// the unit direction the blow came from.
    ///
    /// The pieces together cover the area the rock did, and all start inside
    /// its outline, so nothing nearby is suddenly inside a rock.
    fn break_rock(&mut self, i: usize, from: [f32; 2]) {
        let rng = &mut self.rock_rng;
        let parent = self.rocks[i].clone();
        let three = parent.radius >= ROCK_THREE_RADIUS && rng.f32() < 0.4;
        let pieces = if three { 3 } else { 2 };
        // The rolls are made either way; only the room is checked afterwards.
        let mut share = [0.0f32; 3];
        for s in share.iter_mut().take(pieces) {
            *s = 0.7 + 0.6 * rng.f32();
        }
        let total: f32 = share.iter().sum();
        let lean = (rng.f32() - 0.5) * 0.6;
        if self.rocks.len() + pieces - 1 > MAX_ROCKS {
            return;
        }
        // The pieces of a stream rock stay, as ordinary rocks. A flow stops
        // making them once enough are about.
        if self.flow.is_some() {
            let loose = self.rocks.iter().filter(|o| !o.stream).count();
            if loose + pieces - usize::from(!parent.stream) > FLOW_LOOSE_ROCKS {
                return;
            }
        }
        self.breaks.push(Break {
            at: [parent.x, parent.y],
            radius: parent.radius,
        });

        // Two pieces part across the blow; three fan out away from it. The
        // directions come from the blow by rotation with fixed constants and a
        // square root, never from `sin` or `cos`, so they match on any machine.
        let (ax, ay) = if three {
            (-from[0], -from[1])
        } else {
            (-from[1], from[0])
        };
        let (ax, ay, _) = unit(ax - ay * lean, ay + ax * lean);
        const TURN: [[f32; 2]; 3] = [[1.0, 0.0], [-0.5, 0.866_025_4], [-0.5, -0.866_025_4]];
        const HALF: [[f32; 2]; 2] = [[1.0, 0.0], [-1.0, 0.0]];
        for k in 0..pieces {
            let [c, s] = if three { TURN[k] } else { HALF[k] };
            let (ux, uy) = (ax * c - ay * s, ax * s + ay * c);
            let radius = parent.radius * (share[k] / total).sqrt();
            let off = parent.radius - radius;
            let burst = 14.0 + 16.0 * rng.f32();
            let mut outline = [0.0; 11];
            for o in &mut outline {
                *o = 0.78 + rng.f32() * 0.27;
            }
            let piece = Rock {
                x: parent.x + ux * off,
                y: parent.y + uy * off,
                vx: parent.vx + ux * burst,
                vy: parent.vy + uy * burst,
                radius,
                rotation: parent.rotation + k as f32 * 2.0,
                spin: (rng.f32() - 0.5) * 1.2,
                outline,
                stream: false,
            };
            if k == 0 {
                self.rocks[i] = piece;
            } else {
                self.rocks.push(piece);
            }
        }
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

    /// Where to head for when a bar lies between `from` and `to`: just past
    /// the free end of the nearest such bar that makes the shorter trip.
    fn way_round(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        let mut blocking: Option<(&Bar, f32)> = None;
        for b in &self.bars {
            if b.crosses(from, to) {
                let n = b.nearest(from);
                let d = (n[0] - from[0]).hypot(n[1] - from[1]);
                if blocking.is_none_or(|(_, best)| d < best) {
                    blocking = Some((b, d));
                }
            }
        }
        let (b, _) = blocking?;
        let a = b.long();
        let mut pick: Option<([f32; 2], f32)> = None;
        for end in 0..2 {
            if !b.open[end] {
                continue;
            }
            let mut p = [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0];
            p[a] = if end == 0 {
                b.min[a] - BAR_MARGIN * 1.5
            } else {
                b.max[a] + BAR_MARGIN * 1.5
            };
            let trip = (p[0] - from[0]).hypot(p[1] - from[1]) + (to[0] - p[0]).hypot(to[1] - p[1]);
            if pick.is_none_or(|(_, best)| trip < best) {
                pick = Some((p, trip));
            }
        }
        pick.map(|(p, _)| p)
    }

    /// Where a drone of `team` should head when it cannot fly straight from
    /// `from` to `to`; `None` when it can. Among rooms or in a maze that is
    /// the route to the nearest enemy, which need not be the one at `to`.
    fn detour(&self, team: usize, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        match &self.routes {
            None => self.way_round(from, to),
            Some(routes) if self.bars.iter().any(|b| b.crosses(from, to)) => {
                routes.toward(team, from, &self.bars)
            }
            Some(_) => None,
        }
    }

    /// What drone `i` does this step. Reads the world, changes nothing.
    fn act(&self, i: usize, frame: &Frame) -> Act {
        let (w, h) = (self.width, self.height);
        let Frame {
            cx,
            cy,
            last_stand,
            beacon,
        } = *frame;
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
                    let mut aim = [
                        self.px[j] + self.vx[j] * LEAD,
                        self.py[j] + self.vy[j] * LEAD,
                    ];
                    if let Some(p) = self.detour(t, [x, y], [self.px[j], self.py[j]]) {
                        aim = p;
                    }
                    let (tx, ty, _) = unit(aim[0] - x, aim[1] - y);
                    sx += tx * d.attack;
                    sy += ty * d.attack;
                }
                // Firing needs the cooldown, the range, the target inside the
                // nose arc, and no rock in the way.
                if cooldown <= 0.0 && target_d2 < RANGE2 {
                    let to = [self.px[j], self.py[j]];
                    let dist = target_d2.sqrt().max(1e-6);
                    let on_nose = (hx * (to[0] - x) + hy * (to[1] - y)) / dist > ARC;
                    if on_nose && !shot_blocked(&self.rocks, &self.bars, [x, y], to) {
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
                let mut goal = [cx[e] - ay * off, cy[e] + ax * off];
                if let (true, Some(p)) = (last_stand[e], beacon[e]) {
                    goal = p;
                }
                if let Some(p) = self.detour(t, [x, y], goal) {
                    goal = p;
                }
                let (ox, oy, _) = unit(goal[0] - x, goal[1] - y);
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
            // Bars: keep off the wall, and a drone flying into one turns
            // along it. It keeps the way it is already going if it has one;
            // head-on, it makes for the nearer end. An end in a corner is no
            // way round, so it takes the other.
            for b in &self.bars {
                let ahead = [x + vxi * ROCK_LOOKAHEAD, y + vyi * ROCK_LOOKAHEAD];
                let near = b.nearest(ahead);
                let (mut ux, mut uy, dist) = unit(ahead[0] - near[0], ahead[1] - near[1]);
                if dist >= BAR_MARGIN {
                    continue;
                }
                if dist == 0.0 {
                    // The point ahead is inside the wall. Push back towards
                    // where the drone is, not out of the wall's nearest
                    // face: for a fast drone and a thick wall that is the
                    // far one, and the push would pin it against the wall.
                    let here = b.nearest([x, y]);
                    (ux, uy, _) = unit(x - here[0], y - here[1]);
                    if ux == 0.0 && uy == 0.0 {
                        [ux, uy] = b.surface([x, y]).1;
                    }
                }
                let f = (BAR_MARGIN - dist) / BAR_MARGIN * 2.5;
                sx += ux * f;
                sy += uy * f;
                let into = -(hx * ux + hy * uy);
                let a = b.long();
                let along = ahead[a] - (b.min[a] + b.max[a]) / 2.0;
                if into > 0.0 && along.abs() < (b.max[a] - b.min[a]) / 2.0 {
                    let own = if a == 0 { hx } else { hy };
                    let mut high = if own.abs() > 0.5 {
                        own > 0.0
                    } else {
                        along >= 0.0
                    };
                    if !b.open[usize::from(high)] && b.open[usize::from(!high)] {
                        high = !high;
                    }
                    let slide = if high { 1.0 } else { -1.0 } * f * into * 1.5;
                    if a == 0 {
                        sx += slide;
                    } else {
                        sy += slide;
                    }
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
            // Bars are solid too. Where two meet in a corner, leaving one can
            // mean entering the other, hence again two passes. Bars come
            // after rocks on purpose: a rock drifting through a bar can press
            // a drone against it, and then the bar wins. The drone may be
            // inside the rock for a moment, never inside the bar.
            for _ in 0..2 {
                for b in &self.bars {
                    if b.holds([nx, ny], 0.0) {
                        [nx, ny] = b.surface([nx, ny]).0;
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
                // A rock keeps going until it is wholly off the field, and it
                // carries or steers drones out with it. The biggest rock has a
                // radius of 62 and wraps 12 beyond its own edge, so that
                // is how far a drone can be taken; nothing else takes one out.
                let stray = 2.0 * 62.0 + 12.0 + ROCK_MARGIN;
                let on_the_field = (-stray..=cfg.width + stray).contains(&d.x)
                    && (-stray..=cfg.height + stray).contains(&d.y);
                assert!(on_the_field, "drone at {}, {}", d.x, d.y);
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
            stream: false,
        };
        let rocks = [rock];
        assert!(shot_blocked(&rocks, &[], [0.0, 0.0], [100.0, 0.0]));
        assert!(!shot_blocked(&rocks, &[], [0.0, 30.0], [100.0, 30.0]));
        assert!(!shot_blocked(&rocks, &[], [0.0, 0.0], [30.0, 0.0]));
        assert!(!shot_blocked(&[], &[], [0.0, 0.0], [100.0, 0.0]));
    }

    fn rock(x: f32, vx: f32, radius: f32) -> Rock {
        Rock {
            x,
            y: 100.0,
            vx,
            vy: 0.0,
            radius,
            rotation: 0.0,
            spin: 0.0,
            outline: [1.0; 11],
            stream: false,
        }
    }

    /// A field of rocks and no drones, to watch the rocks alone.
    fn rock_field(rocks: usize, seed: u64) -> Flock {
        Flock::new(&Config {
            size: [0; 2],
            rocks,
            ..small(seed)
        })
    }

    fn rock_area(flock: &Flock) -> f32 {
        flock.rocks.iter().map(|o| o.radius * o.radius).sum()
    }

    #[test]
    fn rocks_start_clear_of_each_other() {
        for seed in 0..20 {
            let flock = rock_field(6, seed);
            for (a, p) in flock.rocks.iter().enumerate() {
                for q in &flock.rocks[a + 1..] {
                    let gap = (p.x - q.x).hypot(p.y - q.y) - p.radius - q.radius;
                    assert!(gap >= 0.0, "seed {seed}: rocks overlap by {}", -gap);
                }
            }
        }
    }

    #[test]
    fn rocks_bounce_off_each_other() {
        // Too small to break, so this is the bounce alone. The big rock is
        // four times the weight of the small one.
        let mut flock = rock_field(0, 1);
        flock.rocks = vec![rock(100.0, 20.0, 20.0), rock(160.0, -20.0, 10.0)];
        for _ in 0..240 {
            flock.step();
            let gap = flock.rocks[1].x - flock.rocks[0].x - 30.0;
            assert!(gap > -1.0, "rocks passed through each other: {gap}");
        }
        let (big, small) = (&flock.rocks[0], &flock.rocks[1]);
        assert!(small.vx > 0.0, "the small rock was not turned back");
        assert!(small.vx.abs() > big.vx.abs(), "the heavier rock moved more");
        assert!(small.x - big.x > 30.0, "they never came apart");
        assert_eq!(flock.rocks.len(), 2);
        assert!(flock.breaks.is_empty());
    }

    #[test]
    fn a_hard_hit_breaks_a_rock_into_pieces_of_the_same_area() {
        let mut broke = 0;
        for seed in 0..40 {
            let mut flock = rock_field(0, seed);
            flock.rocks = vec![rock(100.0, 30.0, 45.0), rock(200.0, -30.0, 45.0)];
            let before = rock_area(&flock);
            let mut breaks = 0;
            for _ in 0..60 {
                flock.step();
                breaks += flock.breaks.len();
            }
            assert_eq!(flock.rocks.len() > 2, breaks > 0, "seed {seed}");
            assert!(flock.rocks.len() <= 2 + 2 * breaks, "seed {seed}");
            let after = rock_area(&flock);
            assert!(
                (after - before).abs() < before * 1e-4,
                "seed {seed}: area {before} became {after}"
            );
            broke += breaks.min(1);
        }
        assert!((8..40).contains(&broke), "{broke} of 40 hits broke a rock");
    }

    #[test]
    fn small_rocks_only_bounce() {
        for seed in 0..40 {
            let mut flock = rock_field(0, seed);
            flock.rocks = vec![rock(100.0, 30.0, 25.0), rock(200.0, -30.0, 25.0)];
            for _ in 0..120 {
                flock.step();
            }
            assert_eq!(flock.rocks.len(), 2, "seed {seed}");
        }
    }

    #[test]
    fn a_field_of_rocks_breaks_down_within_its_limits() {
        let mut grew = 0;
        for seed in 0..6 {
            let mut flock = rock_field(12, seed);
            let before = rock_area(&flock);
            for _ in 0..7200 {
                flock.step();
                assert!(flock.rocks.len() <= MAX_ROCKS);
            }
            for o in &flock.rocks {
                assert!(o.x.is_finite() && o.y.is_finite() && o.radius > 0.0);
                assert!(o.vx.hypot(o.vy) <= ROCK_MAX_SPEED * 1.001);
            }
            let after = rock_area(&flock);
            assert!(
                (after - before).abs() < before * 1e-3,
                "seed {seed}: area {before} became {after}"
            );
            grew += usize::from(flock.rocks.len() > 12);
            println!("seed {seed}: 12 rocks became {}", flock.rocks.len());
        }
        assert!(grew >= 4, "rocks broke in only {grew} of 6 fields");
    }

    #[test]
    fn the_rock_limit_holds() {
        let mut flock = rock_field(0, 3);
        flock.rocks = (0..MAX_ROCKS)
            .map(|k| {
                let mut o = rock(60.0 + 90.0 * (k % 7) as f32, 0.0, 44.0);
                o.y = 60.0 + 90.0 * (k / 7) as f32;
                o.vx = if k % 2 == 0 { 40.0 } else { -40.0 };
                o
            })
            .collect();
        for _ in 0..600 {
            flock.step();
            assert_eq!(flock.rocks.len(), MAX_ROCKS);
            assert!(flock.breaks.is_empty());
        }
    }

    /// Rocks land where the seed puts them, not evenly, so one battle may
    /// suit a side. Over many battles neither side may come out ahead.
    #[test]
    fn mirror_matches_among_rocks_favour_neither_side() {
        let battles = 24;
        let mut wins = [0u32; 2];
        for seed in 0..battles {
            let cfg = Config {
                doctrine: [Doctrine::SWARM; 2],
                rocks: 8,
                ..small(seed)
            };
            if let Outcome::Win(team) = Flock::new(&cfg).run() {
                wins[team as usize] += 1;
            }
        }
        assert!(
            (5..=19).contains(&wins[0]),
            "left won {} of {battles}, right {}",
            wins[0],
            wins[1],
        );
    }

    /// A flow and no drones, to watch the rocks alone.
    fn flow_field(rocks: usize, seed: u64) -> Flock {
        Flock::new(&Config {
            size: [0; 2],
            rocks,
            flow: true,
            ..small(seed)
        })
    }

    /// One battle's lane may suit a side; a session's must not. A half turn
    /// swaps the sides, so a lane and its half-turn image must be equally
    /// likely: the edges a lane starts on balance in pairs.
    #[test]
    fn a_lane_and_its_half_turn_are_equally_likely() {
        let (w, h) = (1700.0, 1000.0);
        let lanes = 4000;
        // Top, right, bottom, left.
        let mut edge = [0i32; 4];
        let mut drift = [0.0f32; 2];
        for seed in 0..lanes {
            let lane = Lane::pick(seed, w, h);
            assert_eq!(lane, Lane::pick(seed, w, h));
            let back = lane.half_turn(w, h).half_turn(w, h);
            assert!((back.entry[0] - lane.entry[0]).abs() < 0.01 && back.dir == lane.dir);
            let [x, y] = lane.entry;
            let k = if y == 0.0 {
                0
            } else if x == w {
                1
            } else if y == h {
                2
            } else {
                assert_eq!(
                    x, 0.0,
                    "seed {seed}: the lane starts off the edge, at {x}, {y}"
                );
                3
            };
            edge[k] += 1;
            // It heads into the field and passes near the centre.
            assert!(lane.dir[0] * lane.inward[0] + lane.dir[1] * lane.inward[1] > 0.2);
            let off = (w / 2.0 - x) * lane.dir[1] - (h / 2.0 - y) * lane.dir[0];
            assert!(off.abs() < 0.15 * w, "seed {seed}: {off} from the centre");
            drift[0] += lane.dir[0];
            drift[1] += lane.dir[1];
        }
        // About 1000 each; a fair split of 2000 is off by 100 once in 100,000.
        assert!((edge[0] - edge[2]).abs() < 200, "top and bottom: {edge:?}");
        assert!((edge[1] - edge[3]).abs() < 200, "right and left: {edge:?}");
        assert!(edge.iter().all(|&n| n > 700), "{edge:?}");
        // Nor does the stream run one way more than the other.
        assert!(
            drift[0].abs() < 150.0 && drift[1].abs() < 150.0,
            "{drift:?}"
        );
    }

    #[test]
    fn a_flow_opens_with_rocks_in_the_middle_and_none_on_the_fleets() {
        let mut opened = 0;
        for seed in 0..40 {
            let flock = flow_field(0, seed);
            assert!(flock.lane().is_some());
            for o in &flock.rocks {
                assert!(o.stream);
                assert!(o.x > 640.0 * 0.27 && o.x < 640.0 * 0.73, "seed {seed}");
            }
            opened += usize::from(flock.rocks.len() >= 2);
        }
        assert!(opened >= 30, "only {opened} of 40 flows opened with rocks");
        assert!(rock_field(3, 1).lane().is_none());
    }

    #[test]
    fn stream_rocks_cross_the_field_and_leave() {
        for seed in 0..8 {
            let mut flock = flow_field(0, seed);
            let lane = flock.lane().unwrap();
            let (mut most, mut seen_new) = (0, false);
            for step in 0..7200 {
                let before = flock.rocks.len();
                flock.step();
                seen_new |= flock.rocks.len() > before;
                most = most.max(flock.rocks.len());
                if step < 3600 {
                    continue;
                }
                // Nothing wraps: a rock is never far behind where it came in.
                for o in flock.rocks.iter().filter(|o| o.stream) {
                    let along =
                        (o.x - lane.entry[0]) * lane.dir[0] + (o.y - lane.entry[1]) * lane.dir[1];
                    assert!(along > -400.0, "seed {seed}: a rock {along} along the lane");
                }
            }
            assert!(seen_new, "seed {seed}: nothing arrived");
            // Rocks arrive for two minutes; if none left there would be dozens.
            let stream = flock.rocks.iter().filter(|o| o.stream).count();
            assert!(
                (3..=30).contains(&stream),
                "seed {seed}: {stream} in the stream"
            );
            assert!(most <= MAX_ROCKS);
            println!(
                "seed {seed}: {} rocks, {stream} in the stream, most {most}",
                flock.rocks.len()
            );
        }
    }

    /// The pieces of a broken stream rock stay as ordinary rocks, and the
    /// flow keeps running however long the battle lasts.
    #[test]
    fn a_flow_keeps_running_among_its_own_pieces() {
        let mut broke = 0;
        for seed in 0..6 {
            let mut flock = flow_field(5, seed);
            let (mut breaks, mut late_arrivals) = (0, 0);
            for step in 0..14_400 {
                let before = flock.rocks.len();
                flock.step();
                breaks += flock.breaks.len();
                let loose = flock.rocks.iter().filter(|o| !o.stream).count();
                assert!(flock.rocks.len() <= MAX_ROCKS);
                assert!(
                    loose <= FLOW_LOOSE_ROCKS.max(5),
                    "seed {seed}: {loose} loose"
                );
                if step > 10_800 && flock.breaks.is_empty() && flock.rocks.len() > before {
                    late_arrivals += 1;
                }
            }
            for o in &flock.rocks {
                assert!(o.x.is_finite() && o.y.is_finite() && o.radius > 0.0);
                assert!(o.vx.hypot(o.vy) <= ROCK_MAX_SPEED * 1.001);
            }
            assert!(late_arrivals > 5, "seed {seed}: the flow dried up");
            broke += usize::from(breaks > 0);
            let loose = flock.rocks.iter().filter(|o| !o.stream).count();
            println!(
                "seed {seed}: {breaks} breaks, {loose} loose of {}",
                flock.rocks.len()
            );
        }
        assert!(broke >= 4, "rocks broke in only {broke} of 6 flows");
    }

    #[test]
    fn a_flow_replays_and_never_depends_on_the_thread_count() {
        let cfg = Config {
            size: [900, 700],
            rocks: 3,
            flow: true,
            formation: [Formation::Wedge, Formation::Ring],
            ..small(5)
        };
        let run = |threads: usize| {
            let mut flock = Flock::new(&cfg);
            flock.threads = threads;
            for _ in 0..600 {
                flock.step();
            }
            (flock.checksum(), flock.count, flock.rocks.len())
        };
        let single = run(1);
        for threads in [1, 2, 5, 16] {
            assert_eq!(run(threads), single, "{threads} threads");
        }
    }

    #[test]
    fn mirror_matches_in_a_flow_favour_neither_side() {
        let battles = 24;
        let mut wins = [0u32; 2];
        for seed in 0..battles {
            let cfg = Config {
                doctrine: [Doctrine::SWARM; 2],
                rocks: 3,
                flow: true,
                ..small(seed)
            };
            if let Outcome::Win(team) = Flock::new(&cfg).run() {
                wins[team as usize] += 1;
            }
        }
        assert!(
            (5..=19).contains(&wins[0]),
            "left won {} of {battles}, right {}",
            wins[0],
            wins[1],
        );
    }

    fn barred(layout: Layout, seed: u64) -> Config {
        Config {
            barriers: Some(layout),
            ..small(seed)
        }
    }

    #[test]
    fn barriers_rocks_and_a_flow_can_share_a_field() {
        let flock = Flock::new(&Config {
            rocks: 6,
            flow: true,
            ..barred(Layout::Pinwheel, 1)
        });
        assert_eq!(flock.bars.len(), 4);
        assert!(flock.rocks.len() >= 6 && flock.lane().is_some());
        assert!(Flock::new(&small(1)).bars.is_empty());
    }

    /// Rocks and bars ignore each other: with no drones about, the rocks go
    /// exactly where they would have gone on a field without the bars.
    #[test]
    fn rocks_pass_through_bars_untouched() {
        for layout in Layout::FIXED {
            let cfg = Config {
                size: [0; 2],
                rocks: 8,
                flow: true,
                ..small(3)
            };
            let mut plain = Flock::new(&cfg);
            let mut barred = Flock::new(&Config {
                barriers: Some(layout),
                ..cfg
            });
            let mut crossed = false;
            for _ in 0..1800 {
                plain.step();
                barred.step();
                crossed |= barred
                    .rocks
                    .iter()
                    .any(|o| barred.bars.iter().any(|b| b.holds([o.x, o.y], 0.0)));
            }
            assert_eq!(plain.rocks, barred.rocks, "{layout:?}");
            assert!(crossed, "{layout:?}: no rock ever crossed a bar");
        }
    }

    /// A rock drifting through a bar presses drones against it. The bar wins:
    /// a drone may be inside the rock for a moment, never inside the bar.
    #[test]
    fn a_rock_never_pushes_a_drone_into_a_bar() {
        for vx in [30.0, -30.0] {
            let mut flock = Flock::new(&Config {
                formation: [Formation::Core, Formation::Core],
                ..barred(Layout::Bar, 2)
            });
            let mut o = rock(if vx > 0.0 { 200.0 } else { 440.0 }, vx, 60.0);
            o.y = 240.0;
            flock.rocks = vec![o];
            for step in 0..480 {
                flock.step();
                for d in flock.drones() {
                    let inside = flock.bars.iter().any(|b| b.holds([d.x, d.y], -0.01));
                    assert!(!inside, "step {step}: drone in a bar at {}, {}", d.x, d.y);
                }
            }
            // The rock really did go through the bar, which stands at 320.
            assert!((flock.rocks[0].x - 320.0) * vx > 0.0);
        }
    }

    #[test]
    fn mixed_fields_keep_drones_out_of_bars_and_are_fought_out() {
        for (layout, rocks, flow) in [
            (Layout::Bar, 6, false),
            (Layout::TwoBars, 3, true),
            (Layout::Pinwheel, 8, false),
            (Layout::Pinwheel, 2, true),
        ] {
            for seed in 1..4 {
                let cfg = Config {
                    rocks,
                    flow,
                    formation: [Formation::Wedge, Formation::Scatter],
                    ..barred(layout, seed)
                };
                let run = |threads: usize| {
                    let mut flock = Flock::new(&cfg);
                    flock.threads = threads;
                    while !flock.finished() {
                        flock.step();
                        for d in flock.drones() {
                            assert!(d.x.is_finite() && d.y.is_finite());
                            let inside = flock.bars.iter().any(|b| b.holds([d.x, d.y], -0.01));
                            assert!(!inside, "{layout:?} seed {seed}: drone in a bar");
                        }
                    }
                    assert!(flock.time < TIME_LIMIT, "{layout:?} seed {seed}: undecided");
                    (flock.checksum(), flock.count)
                };
                assert_eq!(run(1), run(5), "{layout:?} seed {seed}");
            }
        }
    }

    #[test]
    fn mirror_matches_on_mixed_fields_favour_neither_side() {
        for (layout, rocks, flow) in [(Layout::Pinwheel, 8, false), (Layout::TwoBars, 3, true)] {
            let battles = 24;
            let mut wins = [0u32; 2];
            for seed in 0..battles {
                let cfg = Config {
                    doctrine: [Doctrine::SWARM; 2],
                    rocks,
                    flow,
                    ..barred(layout, seed)
                };
                if let Outcome::Win(team) = Flock::new(&cfg).run() {
                    wins[team as usize] += 1;
                }
            }
            assert!(
                (5..=19).contains(&wins[0]),
                "{layout:?}: left won {} of {battles}, right {}",
                wins[0],
                wins[1],
            );
        }
    }

    #[test]
    fn bars_block_line_of_fire() {
        let bars = Layout::Bar.bars(640.0, 480.0);
        assert!(shot_blocked(&[], &bars, [300.0, 240.0], [340.0, 240.0]));
        assert!(!shot_blocked(&[], &bars, [300.0, 100.0], [340.0, 100.0]));
        assert!(!shot_blocked(&[], &bars, [280.0, 200.0], [300.0, 280.0]));
    }

    /// Whatever the formation, and some start on top of a bar, no drone is
    /// ever inside one once the battle is under way, and the two fleets still
    /// find each other and fight it out.
    #[test]
    fn drones_stay_out_of_bars_and_still_fight_it_out() {
        for layout in Layout::FIXED {
            for (seed, formation) in [
                (1, [Formation::Block, Formation::Block]),
                (2, [Formation::Core, Formation::Ring]),
                (3, [Formation::Column, Formation::Scatter]),
                (4, [Formation::Wedge, Formation::Wall]),
            ] {
                let mut flock = Flock::new(&Config {
                    formation,
                    ..barred(layout, seed)
                });
                while !flock.finished() {
                    flock.step();
                    for d in flock.drones() {
                        assert!(d.x.is_finite() && d.y.is_finite());
                        let inside = flock.bars.iter().any(|b| b.holds([d.x, d.y], -0.01));
                        assert!(!inside, "{layout:?} seed {seed}: drone in a bar");
                    }
                }
                println!(
                    "{:<9} {:?}: {:?} left after {:.0} s",
                    layout.name(),
                    formation,
                    flock.count,
                    flock.time
                );
                assert!(
                    flock.time < TIME_LIMIT,
                    "{layout:?} seed {seed}: undecided, {:?} left",
                    flock.count
                );
            }
        }
    }

    #[test]
    fn barriers_never_make_the_result_depend_on_the_thread_count() {
        let cfg = Config {
            size: [900, 700],
            formation: [Formation::Wedge, Formation::Core],
            ..barred(Layout::Pinwheel, 5)
        };
        let run = |threads: usize| {
            let mut flock = Flock::new(&cfg);
            flock.threads = threads;
            for _ in 0..500 {
                flock.step();
            }
            (flock.checksum(), flock.count)
        };
        let single = run(1);
        for threads in [2, 5, 16] {
            assert_eq!(run(threads), single, "{threads} threads");
        }
    }

    /// The fleets are mirror images and the layouts are half-turn images, so
    /// one battle's ground may suit a side. Over many, neither comes out ahead.
    #[test]
    fn mirror_matches_among_barriers_favour_neither_side() {
        for layout in Layout::FIXED {
            let battles = 24;
            let mut wins = [0u32; 2];
            for seed in 0..battles {
                let cfg = Config {
                    doctrine: [Doctrine::SWARM; 2],
                    ..barred(layout, seed)
                };
                if let Outcome::Win(team) = Flock::new(&cfg).run() {
                    wins[team as usize] += 1;
                }
            }
            assert!(
                (5..=19).contains(&wins[0]),
                "{layout:?}: left won {} of {battles}, right {}",
                wins[0],
                wins[1],
            );
        }
    }

    /// Drones turn along a wall instead of piling up against it. Some are
    /// always touching one as they slide past; it must stay a small share.
    #[test]
    fn drones_do_not_pile_up_against_bars() {
        for layout in Layout::FIXED {
            let mut flock = Flock::new(&Config {
                width: 1700.0,
                height: 1000.0,
                size: [1500; 2],
                ..barred(layout, 7)
            });
            let (mut worst, mut total, mut steps) = (0.0f32, 0.0f32, 0);
            while !flock.finished() && steps < 2400 {
                flock.step();
                steps += 1;
                let living = (flock.count[0] + flock.count[1]) as f32;
                let touching = flock
                    .drones()
                    .filter(|d| flock.bars.iter().any(|b| b.holds([d.x, d.y], 1.0)))
                    .count() as f32;
                worst = worst.max(touching / living);
                total += touching / living;
            }
            let mean = total / steps as f32;
            println!(
                "{:<9} touching a bar: {:.1}% on average, {:.1}% at worst",
                layout.name(),
                mean * 100.0,
                worst * 100.0
            );
            assert!(
                mean < 0.05 && worst < 0.2,
                "{layout:?}: {mean} mean, {worst} worst"
            );
        }
    }

    /// A drone whose way is blocked heads for just past the free end of the
    /// bar in the way, the nearer one; a clear line needs no detour.
    #[test]
    fn a_blocked_drone_heads_for_the_nearer_free_end() {
        let flock = Flock::new(&Config {
            width: 1700.0,
            height: 1000.0,
            ..barred(Layout::Bar, 1)
        });
        // The bar stands in the middle, from 300 to 700 down the field.
        let (left, right) = ([600.0, 0.0], [1100.0, 0.0]);
        let at = |from: [f32; 2], to: [f32; 2], y: f32| flock.way_round([from[0], y], [to[0], y]);
        assert_eq!(at(left, right, 150.0), None, "above the bar");
        assert_eq!(at(left, right, 850.0), None, "below the bar");
        let up = at(left, right, 400.0).expect("blocked near the top");
        let down = at(left, right, 600.0).expect("blocked near the bottom");
        assert_eq!(up[0], 850.0);
        assert!(up[1] < 300.0 && up[1] > 200.0, "{up:?}");
        assert!(down[1] > 700.0 && down[1] < 800.0, "{down:?}");
        // From the other side it is the same way round.
        assert_eq!(at(right, left, 400.0), Some(up));

        // A closed end is a corner: there is no way round it.
        let wheel = Flock::new(&Config {
            width: 1700.0,
            height: 1000.0,
            ..barred(Layout::Pinwheel, 1)
        });
        for b in &wheel.bars {
            let a = b.long();
            let mid = [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0];
            let (mut from, mut to) = (mid, mid);
            from[1 - a] = b.min[1 - a] - 20.0;
            to[1 - a] = b.max[1 - a] + 20.0;
            let p = wheel.way_round(from, to).expect("blocked");
            let closed = if b.open[0] { 1 } else { 0 };
            let end = if closed == 0 { b.min[a] } else { b.max[a] };
            assert!(
                (p[a] - end).abs() > (b.max[a] - b.min[a]) * 0.9,
                "{b:?}: sent to {p:?}"
            );
        }
    }

    /// The stalemate this guards against: drones pinned against a wall with
    /// the enemy on the other side, and a fleet mopping up that circles an
    /// empty centre. No battle may go long without a kill, and few drones
    /// may be touching a wall at any time.
    #[test]
    fn battles_among_barriers_never_stall() {
        for layout in Layout::FIXED {
            for (sizes, rocks) in [([1200, 1200], 0), ([1200, 240], 0), ([1000, 1000], 8)] {
                let (mut longest, mut stuck, mut steps) = (0.0f32, 0.0f32, 0u32);
                for seed in 0..6u64 {
                    let s = seed as usize;
                    let mut flock = Flock::new(&Config {
                        width: 1700.0,
                        height: 1000.0,
                        size: sizes,
                        rocks,
                        doctrine: [Doctrine::ALL[s % 4], Doctrine::ALL[(s / 4 + 1) % 4]],
                        formation: [Formation::ALL[s % 9], Formation::ALL[(s * 5 + 2) % 9]],
                        ..barred(layout, seed)
                    });
                    let mut quiet = 0.0f32;
                    while !flock.finished() {
                        flock.step();
                        quiet = if flock.deaths.is_empty() {
                            quiet + DT
                        } else {
                            0.0
                        };
                        longest = longest.max(quiet);
                        let living = (flock.count[0] + flock.count[1]).max(1) as f32;
                        let touching = flock
                            .drones()
                            .filter(|d| flock.bars.iter().any(|b| b.holds([d.x, d.y], 2.0)))
                            .count() as f32;
                        stuck += touching / living;
                        steps += 1;
                    }
                    assert!(flock.time < TIME_LIMIT, "{layout:?} {sizes:?} seed {seed}");
                }
                let share = stuck / steps as f32;
                println!(
                    "{:<9} {sizes:?} rocks {rocks}: longest lull {longest:.1} s, touching {:.2}%",
                    layout.name(),
                    share * 100.0
                );
                assert!(
                    longest < 12.0,
                    "{layout:?} {sizes:?}: {longest} s without a kill"
                );
                assert!(share < 0.01, "{layout:?} {sizes:?}: {share} touching");
            }
        }
    }

    fn drawn(layout: Layout, seed: u64, lopsided: bool) -> Config {
        Config {
            width: 1700.0,
            height: 1000.0,
            size: [1200; 2],
            lopsided,
            ..barred(layout, seed)
        }
    }

    /// Rooms and mazes have dead ends, which is what the routes are for.
    /// Every battle is fought to a finish, no drone is ever inside a wall,
    /// and once the fleets have met there is no long wait for the next kill.
    #[test]
    fn battles_among_rooms_and_in_mazes_are_fought_out() {
        for layout in [Layout::Rooms, Layout::Maze] {
            for (sizes, rocks) in [([1200, 1200], 0), ([1200, 240], 0), ([1000, 1000], 6)] {
                let (mut longest, mut stuck, mut steps, mut slowest) =
                    (0.0f32, 0.0f32, 0u32, 0.0f32);
                for seed in 0..8u64 {
                    let s = seed as usize;
                    let mut flock = Flock::new(&Config {
                        size: sizes,
                        rocks,
                        doctrine: [Doctrine::ALL[s % 4], Doctrine::ALL[(s / 4 + 1) % 4]],
                        formation: [Formation::ALL[s % 9], Formation::ALL[(s * 5 + 2) % 9]],
                        ..drawn(layout, seed, seed % 3 == 2)
                    });
                    let (mut quiet, mut met) = (0.0f32, false);
                    while !flock.finished() {
                        flock.step();
                        met |= !flock.deaths.is_empty();
                        quiet = if flock.deaths.is_empty() && met {
                            quiet + DT
                        } else {
                            0.0
                        };
                        longest = longest.max(quiet);
                        let living = (flock.count[0] + flock.count[1]).max(1) as f32;
                        let mut touching = 0.0f32;
                        for d in flock.drones() {
                            let p = [d.x, d.y];
                            assert!(
                                !flock.bars.iter().any(|b| b.holds(p, -0.01)),
                                "{layout:?} seed {seed}: drone in a wall"
                            );
                            if flock.bars.iter().any(|b| b.holds(p, 2.0)) {
                                touching += 1.0;
                            }
                        }
                        stuck += touching / living;
                        steps += 1;
                    }
                    slowest = slowest.max(flock.time);
                    assert!(
                        flock.time < TIME_LIMIT,
                        "{layout:?} {sizes:?} seed {seed}: undecided, {:?} left",
                        flock.count
                    );
                }
                let share = stuck / steps as f32;
                println!(
                    "{:<6} {sizes:?} rocks {rocks}: longest lull {longest:.1} s, touching {:.2}%, longest battle {slowest:.0} s",
                    layout.name(),
                    share * 100.0
                );
                assert!(
                    longest < 20.0,
                    "{layout:?} {sizes:?}: {longest} s without a kill"
                );
                // Fleets that meet in a corridor are pressed against its walls, so
                // more drones touch one here than among the fixed layouts.
                assert!(share < 0.04, "{layout:?} {sizes:?}: {share} touching");
            }
        }
    }

    #[test]
    fn routes_never_make_the_result_depend_on_the_thread_count() {
        for layout in [Layout::Rooms, Layout::Maze] {
            let cfg = Config {
                size: [900, 700],
                formation: [Formation::Wedge, Formation::Scatter],
                rocks: 3,
                ..drawn(layout, 5, true)
            };
            let run = |threads: usize| {
                let mut flock = Flock::new(&cfg);
                flock.threads = threads;
                for _ in 0..900 {
                    flock.step();
                }
                (flock.checksum(), flock.count)
            };
            let single = run(1);
            assert_eq!(run(1), single, "{layout:?} does not replay");
            for threads in [2, 5, 16] {
                assert_eq!(run(threads), single, "{layout:?}, {threads} threads");
            }
        }
    }

    /// An even draw is its own half turn, so like the fixed layouts it gives
    /// neither side the better ground. A lopsided draw can, in one battle;
    /// over many the draw itself favours neither side.
    #[test]
    fn mirror_matches_among_rooms_and_in_mazes_favour_neither_side() {
        for layout in [Layout::Rooms, Layout::Maze] {
            for lopsided in [false, true] {
                let battles = 24;
                let mut wins = [0u32; 2];
                for seed in 0..battles {
                    let cfg = Config {
                        size: [300; 2],
                        doctrine: [Doctrine::SWARM; 2],
                        ..drawn(layout, seed, lopsided)
                    };
                    if let Outcome::Win(team) = Flock::new(&cfg).run() {
                        wins[team as usize] += 1;
                    }
                }
                println!(
                    "{:<6} lopsided {lopsided}: left {}, right {}",
                    layout.name(),
                    wins[0],
                    wins[1]
                );
                assert!(
                    (5..=19).contains(&wins[0]),
                    "{layout:?} lopsided {lopsided}: left won {} of {battles}, right {}",
                    wins[0],
                    wins[1],
                );
            }
        }
    }

    /// A fleet starts inside its room, whatever its formation, apart from
    /// the two formations that are centred on the field.
    #[test]
    fn fleets_start_inside_their_rooms() {
        for formation in Formation::ALL {
            if matches!(formation, Formation::Ring | Formation::Core) {
                continue;
            }
            let flock = Flock::new(&Config {
                formation: [formation; 2],
                ..drawn(Layout::Rooms, 3, true)
            });
            // On this field the front walls stand at 544 and 1156, the top
            // and bottom ones at 140 and 860, and a wall is 40 thick.
            for d in flock.drones() {
                let depth = if d.team == 0 { d.x } else { 1700.0 - d.x };
                assert!(depth > 0.0 && depth < 524.0, "{formation:?}: {d:?}");
                assert!(d.y > 160.0 && d.y < 840.0, "{formation:?}: {d:?}");
            }
        }
    }

    /// A drone flying fast at a thick wall is turned back from it. The point
    /// it looks ahead to is then past the middle of the wall, and it must
    /// not be pushed out of the far face.
    #[test]
    fn a_thick_wall_turns_a_fast_drone_back() {
        let mut flock = Flock::new(&Config {
            width: 1700.0,
            height: 1000.0,
            size: [1, 0],
            ..barred(Layout::Bar, 1)
        });
        // The bar is 40 thick, from 830 to 870. Fly straight at its middle.
        (flock.px[0], flock.py[0]) = (800.0, 500.0);
        (flock.vx[0], flock.vy[0]) = (MAX_SPEED, 0.0);
        for _ in 0..90 {
            flock.step();
            assert!(flock.px[0] <= 830.0, "through the wall at {}", flock.px[0]);
        }
        assert!(
            flock.px[0] < 826.0 || flock.vx[0] <= 0.0,
            "pinned at {} still pushing at {}",
            flock.px[0],
            flock.vx[0]
        );
    }

    /// The window keeps stepping while the result is shown. The winners then
    /// gather in the middle of the field, not in a corner.
    #[test]
    fn the_winners_gather_in_the_middle_once_the_battle_is_over() {
        let mut flock = Flock::new(&Config {
            size: [60, 400],
            ..small(4)
        });
        while !flock.finished() {
            flock.step();
        }
        assert_eq!(flock.count[0], 0, "the small side should lose");
        let (w, h) = (flock.width, flock.height);
        let spread = |flock: &Flock| {
            let n = flock.count[1] as f32;
            let far = flock
                .drones()
                .map(|d| (d.x - w / 2.0).hypot(d.y - h / 2.0))
                .sum::<f32>();
            far / n
        };
        for _ in 0..600 {
            flock.step();
        }
        let after = spread(&flock);
        let corner = (w / 2.0).hypot(h / 2.0);
        assert!(
            after < corner * 0.35,
            "mean {after} from the middle, corner at {corner}"
        );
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

    fn doored(layout: Layout, seed: u64, lopsided: bool) -> Config {
        Config {
            doors: true,
            ..drawn(layout, seed, lopsided)
        }
    }

    /// Doors open and shut through a battle. It is still fought to a finish,
    /// it replays, and at no step is a drone inside a wall or a door.
    #[test]
    fn battles_with_doors_are_fought_out_and_nobody_is_shut_in_a_door() {
        for layout in [Layout::Rooms, Layout::Maze] {
            let (mut slowest, mut moved) = (0.0f32, 0u32);
            for seed in 0..8u64 {
                let s = seed as usize;
                let cfg = Config {
                    doctrine: [Doctrine::ALL[s % 4], Doctrine::ALL[(s / 4 + 1) % 4]],
                    formation: [Formation::ALL[s % 9], Formation::ALL[(s * 5 + 2) % 9]],
                    rocks: if seed % 4 == 3 { 5 } else { 0 },
                    ..doored(layout, seed, seed % 3 == 2)
                };
                let mut flock = Flock::new(&cfg);
                assert!(flock.doors.is_some(), "{layout:?} seed {seed}: no doors");
                assert!(
                    flock.door_bars().is_empty(),
                    "a battle starts with doors open"
                );
                while !flock.finished() {
                    flock.step();
                    moved += u32::from(matches!(
                        flock.door_phase(),
                        Some((Phase::Closing | Phase::Opening, _))
                    ));
                    for d in flock.drones() {
                        assert!(
                            !flock.bars.iter().any(|b| b.holds([d.x, d.y], -0.01)),
                            "{layout:?} seed {seed} at {:.1} s: drone in a wall or a door",
                            flock.time
                        );
                    }
                }
                slowest = slowest.max(flock.time);
                assert!(
                    flock.time < TIME_LIMIT,
                    "{layout:?} seed {seed}: undecided, {:?} left",
                    flock.count
                );
                if seed < 2 {
                    let mut again = Flock::new(&cfg);
                    again.run();
                    assert_eq!(again.checksum(), flock.checksum(), "{layout:?} seed {seed}");
                }
            }
            println!(
                "{:<6} with doors: longest battle {slowest:.0} s",
                layout.name()
            );
            assert!(moved > 0, "{layout:?}: no door ever moved");
        }
    }

    #[test]
    fn doors_never_make_the_result_depend_on_the_thread_count() {
        for layout in [Layout::Rooms, Layout::Maze] {
            let cfg = Config {
                size: [900, 700],
                formation: [Formation::Wedge, Formation::Scatter],
                rocks: 3,
                ..doored(layout, 5, true)
            };
            let run = |threads: usize| {
                let mut flock = Flock::new(&cfg);
                flock.threads = threads;
                for _ in 0..1500 {
                    flock.step();
                }
                (flock.checksum(), flock.count)
            };
            let single = run(1);
            assert_eq!(run(4), single, "{layout:?}: 4 threads differ from 1");
            assert_eq!(run(7), single, "{layout:?}: 7 threads differ from 1");
            // The doors are part of the battle: without them it goes otherwise.
            let mut plain = Flock::new(&Config {
                doors: false,
                ..cfg.clone()
            });
            for _ in 0..1500 {
                plain.step();
            }
            assert_ne!(
                plain.checksum(),
                single.0,
                "{layout:?}: doors changed nothing"
            );
        }
    }

    /// An even draw gives a door and its twin together and one timer moves
    /// them all, so doors give neither side the better ground.
    #[test]
    fn mirror_matches_with_doors_favour_neither_side() {
        for layout in [Layout::Rooms, Layout::Maze] {
            let battles = 24;
            let mut wins = [0u32; 2];
            for seed in 0..battles {
                let cfg = Config {
                    size: [300; 2],
                    doctrine: [Doctrine::SWARM; 2],
                    ..doored(layout, seed, false)
                };
                if let Outcome::Win(team) = Flock::new(&cfg).run() {
                    wins[team as usize] += 1;
                }
            }
            println!(
                "{:<6} with doors: left {}, right {}",
                layout.name(),
                wins[0],
                wins[1]
            );
            assert!(
                (5..=19).contains(&wins[0]),
                "{layout:?} with doors: left won {} of {battles}, right {}",
                wins[0],
                wins[1],
            );
        }
    }

    /// A drone standing in a doorway as the door slides shut is put out of
    /// it, a step at a time, and is never inside the door.
    #[test]
    fn a_door_closing_on_drones_puts_them_out() {
        let mut flock = Flock::new(&Config {
            size: [60; 2],
            ..doored(Layout::Rooms, 3, false)
        });
        let doors = flock.doors.clone().expect("rooms have doors");
        while doors.phase(flock.step_no + 1) != Phase::Closing {
            flock.step();
        }
        // Line everyone up along the doorways, in the path of the doors.
        for i in 0..flock.px.len() {
            let door = doors.doors[i % doors.doors.len()];
            let along = (i / doors.doors.len()) as f32 / 30.0;
            flock.px[i] = door.min[0] + (door.max[0] - door.min[0]) * (0.05 + 0.9 * along);
            flock.py[i] = door.min[1] + (door.max[1] - door.min[1]) * (0.05 + 0.9 * along);
            (flock.vx[i], flock.vy[i]) = (0.0, 0.0);
        }
        let mut shut = false;
        for _ in 0..SLIDE + 30 {
            flock.step();
            shut |= flock.door_phase().map(|p| p.0) == Some(Phase::Shut);
            for d in flock.drones() {
                assert!(
                    !flock.bars.iter().any(|b| b.holds([d.x, d.y], -0.01)),
                    "drone inside a bar at step {}",
                    flock.step_no
                );
                assert!(d.x.is_finite() && d.y.is_finite());
            }
        }
        assert!(shut, "the doors never shut");
        assert_eq!(flock.door_bars().len(), doors.doors.len());
    }

    /// Among rooms every doorway has a door, so when they shut each fleet
    /// that is still at home is cut off. It does not give up: it is sent to
    /// the door on its way, and when the doors open the battle goes on.
    #[test]
    fn a_fleet_shut_in_its_room_waits_at_the_door() {
        let mut flock = Flock::new(&Config {
            size: [200; 2],
            formation: [Formation::Block; 2],
            ..doored(Layout::Rooms, 4, false)
        });
        let doors = flock.doors.clone().expect("rooms have doors");
        // Shut the doors on both fleets at home: start the battle at the
        // moment the doors begin to close.
        while doors.phase(flock.step_no) != Phase::Closing {
            flock.step_no += 1;
        }
        for _ in 0..SLIDE + 240 {
            flock.step();
        }
        assert_eq!(flock.door_phase().map(|p| p.0), Some(Phase::Shut));
        assert_eq!(flock.count, [200, 200], "nobody can have been reached");
        // Most of each fleet has gone to a door and stands near it.
        let near = |x: f32, y: f32| {
            doors.shut().any(|b| {
                let n = b.nearest([x, y]);
                (n[0] - x).hypot(n[1] - y) < 110.0
            })
        };
        let waiting = flock.drones().filter(|d| near(d.x, d.y)).count();
        assert!(waiting > 300, "{waiting} of 400 are at a door");
        flock.run();
        assert!(flock.time < TIME_LIMIT, "undecided: {:?} left", flock.count);
    }
}
