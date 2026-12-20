//! The flocking drone combat sim, as the shell sees it.

use crate::darts::Dart;
use crate::scene::{Hud, Scene, View};
use eframe::egui::{self, Color32};
use ksim_flock::{
    hash01, Bar, Break, Config, Death, Doctrine, Flock, Formation, Layout, Outcome, Phase, Shot,
    Tally, DT, MAX_ROCKS, TIME_LIMIT,
};
use std::f32::consts::TAU;

const TEAM: [Color32; 2] = [
    Color32::from_rgb(255, 180, 84),
    Color32::from_rgb(79, 214, 255),
];
const TRACER: [Color32; 2] = [
    Color32::from_rgb(255, 226, 170),
    Color32::from_rgb(190, 240, 255),
];
const TEAM_NAME: [&str; 2] = ["Amber", "Cyan"];
const ROCK_FILL: Color32 = Color32::from_rgb(22, 28, 40);
const ROCK_EDGE: Color32 = Color32::from_rgb(59, 72, 96);
const BAR_FILL: Color32 = Color32::from_rgb(30, 40, 58);
const BAR_EDGE: Color32 = Color32::from_rgb(84, 100, 130);
const PANEL: Color32 = Color32::from_rgba_premultiplied(7, 10, 16, 215);
const GREY: Color32 = Color32::from_rgb(154, 166, 184);

/// Seconds a tracer and an explosion stay on screen.
const TRACER_LIFE: f32 = 0.08;
const BOOM_LIFE: f32 = 0.35;
/// How long the dust from a breaking rock shows, in seconds.
const DUST_LIFE: f32 = 0.6;
/// Seconds the result is shown before the next battle starts.
const RESTART_DELAY: f32 = 12.0;
/// Steps between samples of the strength graph.
const HISTORY_EVERY: u64 = 8;
const MAX_TRACERS: usize = 8000;
/// A randomised fleet is at least this fraction of its slider value.
const SMALLEST_RANDOM_FLEET: f32 = 0.2;
/// The largest fleet and the most rocks an untouched window plays with.
const LAUNCH_FLEET: usize = 1500;
const LAUNCH_ROCKS: usize = 12;
/// How often a random battle among rooms or in a maze is drawn lopsided.
const LOPSIDED_SHARE: f32 = 1.0 / 3.0;
/// How often a random battle among rooms or in a maze has doors.
const DOORS_SHARE: f32 = 0.5;
const DOOR_FILL: Color32 = Color32::from_rgb(122, 96, 58);
const DOOR_EDGE: Color32 = Color32::from_rgb(214, 172, 96);
/// The most drifting rocks an asteroid flow starts with, besides its stream.
const FLOW_DRIFTERS: usize = 4;
/// The largest fleet that holds the display's frame rate on both machines.
/// Above it the settings warn that the battle will run slow.
const SOFT_CAP: usize = 6_000;
/// The largest fleet the slider offers. The field stays the size of the
/// canvas whatever the fleets, so past this the drones are a solid mass and
/// a step takes longer than a frame even on the faster machine.
const HARD_CAP: usize = 20_000;
const _: () = assert!(LAUNCH_FLEET <= SOFT_CAP && SOFT_CAP < HARD_CAP);

/// The rocks on a field.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rocks {
    None,
    /// Rocks that drift about.
    Drifting,
    /// A stream of rocks crossing the field, and a few drifting ones.
    Flow,
}

impl Rocks {
    const ALL: [Rocks; 3] = [Rocks::None, Rocks::Drifting, Rocks::Flow];

    fn name(self) -> &'static str {
        match self {
            Rocks::None => "None",
            Rocks::Drifting => "Rocks",
            Rocks::Flow => "Asteroid flow",
        }
    }

    /// What a battle was given.
    fn of(cfg: &Config) -> Rocks {
        match (cfg.flow, cfg.rocks) {
            (true, _) => Rocks::Flow,
            (false, 0) => Rocks::None,
            (false, _) => Rocks::Drifting,
        }
    }
}

/// The barriers on a field. They and the rocks are chosen separately, so a
/// field can have either, both or neither.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bars {
    None,
    Laid(Layout),
}

impl Bars {
    const ALL: [Bars; 6] = [
        Bars::None,
        Bars::Laid(Layout::Bar),
        Bars::Laid(Layout::TwoBars),
        Bars::Laid(Layout::Pinwheel),
        Bars::Laid(Layout::Rooms),
        Bars::Laid(Layout::Maze),
    ];

    fn name(self) -> &'static str {
        match self {
            Bars::None => "None",
            Bars::Laid(layout) => layout.name(),
        }
    }

    /// What a battle was given.
    fn of(cfg: &Config) -> Bars {
        cfg.barriers.map_or(Bars::None, Bars::Laid)
    }

    fn layout(self) -> Option<Layout> {
        match self {
            Bars::None => None,
            Bars::Laid(layout) => Some(layout),
        }
    }
}

/// What the controls say. `None` in a picker means "Random": a fresh choice
/// every battle.
#[derive(Clone, Debug, PartialEq)]
struct Setup {
    doctrine: [Option<Doctrine>; 2],
    formation: [Option<Formation>; 2],
    /// Fleet size per side; the upper limit when `random_sizes` is on.
    size: [usize; 2],
    random_sizes: bool,
    kind: Option<Rocks>,
    /// Drifting rocks at the start; the upper limit when `kind` is random.
    /// An asteroid flow takes at most [`FLOW_DRIFTERS`] of them.
    rocks: usize,
    /// A random choice is no barriers half the time, else any layout.
    bars: Option<Bars>,
    /// Whether rooms and the maze are drawn lopsided, so that the two sides
    /// get different ground. A random choice is lopsided one time in three.
    lopsided: Option<bool>,
    /// Whether rooms and the maze have doors that open and shut. A random
    /// choice has them half the time.
    doors: Option<bool>,
    /// Put a doctrine change into the battle in progress when the settings
    /// close, instead of waiting for the next battle.
    apply_now: bool,
}

impl Setup {
    /// What an untouched window plays: everything random.
    fn launch() -> Setup {
        Setup {
            doctrine: [None; 2],
            formation: [None; 2],
            size: [LAUNCH_FLEET; 2],
            random_sizes: true,
            kind: None,
            rocks: LAUNCH_ROCKS,
            bars: None,
            lopsided: None,
            doors: None,
            apply_now: false,
        }
    }

    /// One fixed battle at a given fleet size, for timing runs that have to
    /// be comparable from one day to the next.
    fn reference(fleet: usize, field: Reference) -> Setup {
        let Reference {
            rocks,
            flow,
            barriers,
            lopsided,
            doors,
        } = field;
        Setup {
            doctrine: [Some(Doctrine::SWARM), Some(Doctrine::PINCER)],
            formation: [Some(Formation::Wedge), Some(Formation::Squadrons)],
            size: [fleet; 2],
            random_sizes: false,
            kind: Some(if flow { Rocks::Flow } else { Rocks::Drifting }),
            rocks,
            bars: Some(barriers.map_or(Bars::None, Bars::Laid)),
            lopsided: Some(lopsided),
            doors: Some(doors),
            apply_now: false,
        }
    }

    /// Turn the controls into one concrete battle. Every random choice is a
    /// function of the seed, so a battle replays from its seed and setup.
    fn resolve(&self, seed: u64, field: [f32; 2]) -> Config {
        // One independent draw per choice: `slot` names the choice.
        let draw = |slot: u64| hash01(seed, slot, 0x5E7);
        let pick = |slot: u64, count: usize| ((draw(slot) * count as f32) as usize).min(count - 1);
        let side = |team: usize| {
            let doctrine =
                self.doctrine[team].unwrap_or_else(|| Doctrine::ALL[pick(team as u64, 4)]);
            let formation = self.formation[team]
                .unwrap_or_else(|| Formation::ALL[pick(2 + team as u64, Formation::ALL.len())]);
            let size = if self.random_sizes {
                let fraction =
                    SMALLEST_RANDOM_FLEET + (1.0 - SMALLEST_RANDOM_FLEET) * draw(4 + team as u64);
                ((self.size[team] as f32 * fraction).round() as usize).max(1)
            } else {
                self.size[team]
            };
            (doctrine, formation, size)
        };
        let (a, b) = (side(0), side(1));
        let kind = self
            .kind
            .unwrap_or_else(|| Rocks::ALL[pick(6, Rocks::ALL.len())]);
        let random = self.kind.is_none();
        let rocks = match kind {
            Rocks::None => 0,
            Rocks::Drifting if random && self.rocks > 0 => 1 + pick(7, self.rocks),
            Rocks::Drifting => self.rocks,
            Rocks::Flow if random => pick(7, self.rocks.min(FLOW_DRIFTERS) + 1),
            Rocks::Flow => self.rocks.min(FLOW_DRIFTERS),
        };
        let bars = self.bars.unwrap_or_else(|| {
            if draw(8) < 0.5 {
                Bars::None
            } else {
                Bars::Laid(Layout::ALL[pick(9, Layout::ALL.len())])
            }
        });
        // Only a drawn layout can be lopsided, so the battle never says it is
        // when the ground is in fact even.
        let lopsided = bars.layout().is_some_and(Layout::drawn)
            && self.lopsided.unwrap_or_else(|| draw(10) < LOPSIDED_SHARE);
        // And only a drawn layout has doorways to put doors in.
        let doors = bars.layout().is_some_and(Layout::drawn)
            && self.doors.unwrap_or_else(|| draw(11) < DOORS_SHARE);
        Config {
            width: field[0],
            height: field[1],
            size: [a.2, b.2],
            doctrine: [a.0, b.0],
            formation: [a.1, b.1],
            rocks,
            flow: kind == Rocks::Flow,
            barriers: bars.layout(),
            lopsided,
            doors,
            seed,
        }
    }
}

/// How a battle ended.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Decided {
    outcome: Outcome,
    tally: Tally,
    /// Simulated seconds from the start to the decision.
    time: f32,
}

/// Totals across the battles watched since the window opened or the last reset.
#[derive(Clone, Debug, Default, PartialEq)]
struct Session {
    battles: u32,
    wins: [u32; 2],
    draws: u32,
    kills: [u64; 2],
    /// Sum of each side's square-law share, for the mean.
    share: [f64; 2],
    last: Option<Tally>,
}

impl Session {
    fn record(&mut self, outcome: Outcome, tally: Tally) {
        self.battles += 1;
        match outcome {
            Outcome::Win(team) => self.wins[team as usize] += 1,
            Outcome::Draw => self.draws += 1,
        }
        for team in 0..2 {
            self.kills[team] += tally.kills(team) as u64;
            self.share[team] += tally.square_share(team);
        }
        self.last = Some(tally);
    }

    /// Mean score per side, as a percentage.
    fn score(&self) -> Option<[f64; 2]> {
        (self.battles > 0).then(|| self.share.map(|s| s / f64::from(self.battles) * 100.0))
    }
}

/// The field of the fixed battle `--fleet` plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reference {
    pub rocks: usize,
    pub flow: bool,
    pub barriers: Option<Layout>,
    pub lopsided: bool,
    pub doors: bool,
}

impl Default for Reference {
    fn default() -> Self {
        Reference {
            rocks: 5,
            flow: false,
            barriers: None,
            lopsided: false,
            doors: false,
        }
    }
}

pub struct FlockScene {
    setup: Setup,
    seed: u64,
    /// The battle being fought, as resolved from `setup` and `seed`.
    cfg: Config,
    flock: Flock,
    canvas: [f32; 2],
    /// False until the first battle has been sized to the real canvas.
    sized: bool,
    tracers: Vec<(Shot, f32)>,
    booms: Vec<(Death, f32)>,
    dust: Vec<(Break, f32)>,
    history: Vec<[usize; 2]>,
    steps: u64,
    /// How the battle ended, fixed at the moment it was decided. The sim
    /// keeps running behind the result so the survivors keep flying.
    decided: Option<Decided>,
    /// Seconds the result has been on screen.
    shown: f32,
    session: Session,
}

impl FlockScene {
    /// Everything is random unless `fleet` is given, which asks for the fixed
    /// reference battle at that size. `random` overrides that: the fleet is
    /// then the largest a side can be.
    pub fn new(random: bool, fleet: Option<usize>, field: Reference) -> Self {
        let setup = match fleet {
            Some(fleet) if !random => Setup::reference(fleet, field),
            Some(fleet) => Setup {
                size: [fleet; 2],
                ..Setup::launch()
            },
            None => Setup::launch(),
        };
        let cfg = setup.resolve(1, [1024.0, 768.0]);
        FlockScene {
            flock: Flock::new(&cfg),
            cfg,
            setup,
            seed: 1,
            canvas: [0.0; 2],
            sized: false,
            tracers: Vec::new(),
            booms: Vec::new(),
            dust: Vec::new(),
            history: Vec::new(),
            steps: 0,
            decided: None,
            shown: 0.0,
            session: Session::default(),
        }
    }

    fn begin(&mut self) {
        let field = if self.canvas[0] > 1.0 && self.canvas[1] > 1.0 {
            self.canvas
        } else {
            [self.cfg.width, self.cfg.height]
        };
        self.cfg = self.setup.resolve(self.seed, field);
        self.flock = Flock::new(&self.cfg);
        self.tracers.clear();
        self.booms.clear();
        self.dust.clear();
        self.history.clear();
        self.steps = 0;
        self.decided = None;
        self.shown = 0.0;
    }

    fn stats_panel(&self, painter: &egui::Painter, rect: egui::Rect, hud: &Hud) {
        let session = &self.session;
        let mono = egui::FontId::monospace(12.0);
        let size = egui::vec2(252.0, 198.0);
        let panel = egui::Rect::from_min_size(
            egui::pos2(rect.right() - size.x - 10.0, rect.top() + 10.0),
            size,
        );
        painter.rect_filled(panel, 2.0, PANEL);
        let column = [panel.left() + 96.0, panel.left() + 166.0];
        let mut y = panel.top() + 8.0;
        let label = |y: f32, text: &str| {
            let at = egui::pos2(panel.left() + 10.0, y);
            painter.text(at, egui::Align2::LEFT_TOP, text, mono.clone(), GREY);
        };
        let pair = |y: f32, values: [String; 2]| {
            for team in 0..2 {
                let at = egui::pos2(column[team], y);
                painter.text(
                    at,
                    egui::Align2::LEFT_TOP,
                    &values[team],
                    mono.clone(),
                    TEAM[team],
                );
            }
        };
        let games = if session.draws > 0 {
            format!("{} battles, {} drawn", session.battles, session.draws)
        } else {
            format!("{} battles", session.battles)
        };
        label(y, &games);
        pair(y, TEAM_NAME.map(str::to_string));
        y += 18.0;
        // Once a battle is decided, every figure for it stands still.
        let now = self.decided.map_or(self.flock.count, |d| d.tally.left);
        label(y, "flying");
        pair(y, now.map(|n| n.to_string()));
        y += 16.0;
        label(y, "wins");
        pair(y, session.wins.map(|w| w.to_string()));
        y += 16.0;
        label(y, "kills");
        pair(y, session.kills.map(|k| k.to_string()));
        y += 16.0;
        label(y, "score");
        let dash = || ["-".to_string(), "-".to_string()];
        pair(
            y,
            session
                .score()
                .map_or_else(dash, |s| s.map(|v| format!("{v:.0}%"))),
        );
        y += 16.0;
        label(y, "last score");
        let last = session
            .last
            .map(|t| [0, 1].map(|team| format!("{:.0}%", t.square_share(team) * 100.0)));
        pair(y, last.unwrap_or_else(dash));
        y += 18.0;
        label(y, "50% = fought evenly, for its size");
        y += 24.0;
        for line in self.battle_lines(hud) {
            label(y, &line);
            y += 16.0;
        }
    }

    /// Strength over time, bottom left. Each side is drawn against the larger
    /// starting fleet, so an outnumbered side starts lower.
    fn graph(&self, painter: &egui::Painter, rect: egui::Rect) {
        let size = egui::vec2(220.0, 56.0);
        let graph = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.bottom() - size.y - 16.0),
            size,
        );
        painter.rect_filled(graph, 2.0, PANEL);
        let span = (self.history.len().saturating_sub(1)).max(120) as f32;
        let full = self.flock.start[0].max(self.flock.start[1]).max(1) as f32;
        for team in 0..2 {
            let line: Vec<egui::Pos2> = self
                .history
                .iter()
                .enumerate()
                .map(|(k, counts)| {
                    let strength = counts[team] as f32 / full;
                    egui::pos2(
                        graph.left() + k as f32 / span * graph.width(),
                        graph.bottom() - 2.0 - strength * (graph.height() - 4.0),
                    )
                })
                .collect();
            if line.len() > 1 {
                painter.add(egui::Shape::line(line, egui::Stroke::new(1.0, TEAM[team])));
            }
        }
    }

    /// The battle in progress, in three short lines. Fixed once it is decided.
    fn battle_lines(&self, hud: &Hud) -> [String; 3] {
        let now = self.decided.map_or(self.flock.count, |d| d.tally.left);
        [
            format!("{:.0} fps · {:.2} ms/step", hud.fps, hud.step_ms),
            format!(
                "{} drones · {} rocks",
                now[0] + now[1],
                self.flock.rocks.len()
            ),
            // Short, so the line fits the panel: the ground was drawn
            // asymmetric, and this battle was not an even fight.
            format!(
                "seed {} · {:.1} s{}",
                self.seed,
                self.decided.map_or(self.flock.time, |d| d.time),
                if self.cfg.lopsided { " · uneven" } else { "" }
            ),
        ]
    }
}

fn rgba(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.0) as u8)
}

/// A dropdown whose first entry is "Random". `used` is what this battle is
/// actually using, shown beside the word when Random is selected.
fn picker<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut Option<T>,
    options: &[T],
    name: impl Fn(T) -> &'static str,
    used: T,
) {
    let shown = match *value {
        Some(v) => name(v).to_string(),
        None => format!("Random: {}", name(used)),
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(128.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Random");
            for &option in options {
                ui.selectable_value(value, Some(option), name(option));
            }
        });
}

impl Scene for FlockScene {
    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().slider_width = 150.0;
        let weak = |text: &str| egui::RichText::new(text).weak();
        egui::Grid::new("fleets")
            .num_columns(4)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("");
                ui.label(weak("doctrine"));
                ui.label(weak("formation"));
                ui.label(weak("fleet size"));
                ui.end_row();
                for team in 0..2 {
                    ui.label(
                        egui::RichText::new(TEAM_NAME[team])
                            .color(TEAM[team])
                            .strong(),
                    );
                    let id = ["doctrine-a", "doctrine-b"][team];
                    let used = self.cfg.doctrine[team];
                    let doctrine = &mut self.setup.doctrine[team];
                    picker(ui, id, doctrine, &Doctrine::ALL, |d| d.name, used);
                    let id = ["formation-a", "formation-b"][team];
                    let used = self.cfg.formation[team];
                    let formation = &mut self.setup.formation[team];
                    picker(ui, id, formation, &Formation::ALL, Formation::name, used);
                    let size = &mut self.setup.size[team];
                    ui.add(egui::Slider::new(size, 50..=HARD_CAP).logarithmic(true));
                    ui.end_row();
                }
            });
        if self.setup.size.iter().any(|&size| size > SOFT_CAP) {
            ui.label(weak(&format!(
                "Above {SOFT_CAP} a side the battle drops below 60 frames a second \
                 and may run slower than real time."
            )));
        }
        ui.checkbox(
            &mut self.setup.random_sizes,
            "random sizes: each battle, 20% to 100% of the size above",
        );
        ui.horizontal(|ui| {
            ui.label("rocks");
            let used = Rocks::of(&self.cfg);
            picker(
                ui,
                "rocks",
                &mut self.setup.kind,
                &Rocks::ALL,
                Rocks::name,
                used,
            );
            ui.label("at the start");
            ui.add(egui::Slider::new(&mut self.setup.rocks, 0..=12));
        });
        ui.horizontal(|ui| {
            ui.label("barriers");
            let used = Bars::of(&self.cfg);
            picker(
                ui,
                "bars",
                &mut self.setup.bars,
                &Bars::ALL,
                Bars::name,
                used,
            );
            let used = self.cfg.lopsided;
            picker(
                ui,
                "lopsided",
                &mut self.setup.lopsided,
                &[false, true],
                |lopsided| if lopsided { "Asymmetric" } else { "Symmetric" },
                used,
            );
            let used = self.cfg.doors;
            picker(
                ui,
                "doors",
                &mut self.setup.doors,
                &[false, true],
                |doors| if doors { "Doors" } else { "No doors" },
                used,
            );
        });
        ui.separator();
        ui.checkbox(&mut self.setup.apply_now, "apply now");
        ui.label(weak(
            "Changes take effect at the next battle. With \"apply now\", a change of \
             doctrine also goes into the battle in progress when this panel closes. \
             Formation, fleet size and rocks always wait for the next battle.",
        ));
        ui.label(weak(&format!(
            "Rocks bounce off each other, and a hard hit breaks a big one into \
             two or three pieces, up to {MAX_ROCKS} rocks on the field. Random rocks \
             start with up to the number above. An asteroid flow is a stream of rocks \
             crossing the field and leaving, with at most {FLOW_DRIFTERS} drifting ones; \
             what breaks off the stream stays. Barriers are bars that stand still and \
             block shots. Rocks and barriers are chosen separately and ignore each \
             other: a rock drifts straight through a bar. Rooms and the maze are drawn \
             afresh each battle. Drawn asymmetric, the two sides get different \
             ground; left to chance, that happens one battle in three. With doors, \
             every doorway of the rooms and some ways through the maze have a door. \
             All the doors of a battle open and shut together, on a timer set by the \
             seed; they flash for a second before they move, and a fleet shut off \
             from its enemy gathers at the door on its way."
        )));
        ui.separator();
        if ui.button("Reset stats").clicked() {
            self.session = Session::default();
        }
    }

    fn settings_closed(&mut self) {
        if self.setup.apply_now {
            // Random stays whatever this battle's seed chose.
            let field = [self.cfg.width, self.cfg.height];
            let doctrine = self.setup.resolve(self.seed, field).doctrine;
            self.cfg.doctrine = doctrine;
            self.flock.doctrine = doctrine;
        }
    }

    fn frozen(&self) -> bool {
        self.decided.is_some()
    }

    fn restart(&mut self) {
        self.seed += 1;
        self.begin();
    }

    fn set_canvas(&mut self, size: [f32; 2]) {
        self.canvas = size;
        if !self.sized && size[0] > 1.0 && size[1] > 1.0 {
            self.sized = true;
            self.begin();
        }
    }

    fn step_seconds(&self) -> f32 {
        DT
    }

    fn step(&mut self) {
        self.flock.step();
        self.steps += 1;
        let room = MAX_TRACERS.saturating_sub(self.tracers.len());
        self.tracers
            .extend(self.flock.shots.iter().take(room).map(|&shot| (shot, 0.0)));
        self.booms
            .extend(self.flock.deaths.iter().map(|&death| (death, 0.0)));
        self.dust
            .extend(self.flock.breaks.iter().map(|&broke| (broke, 0.0)));
        if self.decided.is_none() {
            if self.steps.is_multiple_of(HISTORY_EVERY) {
                self.history.push(self.flock.count);
            }
            if let Some(outcome) = self.flock.outcome() {
                self.history.push(self.flock.count);
                let tally = self.flock.tally();
                self.decided = Some(Decided {
                    outcome,
                    tally,
                    time: self.flock.time,
                });
                self.session.record(outcome, tally);
            }
        }
    }

    fn tick(&mut self, seconds: f32) {
        for (_, age) in &mut self.tracers {
            *age += seconds;
        }
        for (_, age) in &mut self.booms {
            *age += seconds;
        }
        for (_, age) in &mut self.dust {
            *age += seconds;
        }
        self.tracers.retain(|(_, age)| *age < TRACER_LIFE);
        self.booms.retain(|(_, age)| *age < BOOM_LIFE);
        self.dust.retain(|(_, age)| *age < DUST_LIFE);
        if self.decided.is_some() {
            self.shown += seconds;
            if self.shown > RESTART_DELAY {
                self.restart();
            }
        }
    }

    fn world(&self) -> [f32; 2] {
        [self.flock.width, self.flock.height]
    }

    fn darts(&self, out: &mut Vec<Dart>) {
        let color = TEAM.map(|c| c.to_normalized_gamma_f32());
        out.extend(self.flock.drones().map(|d| {
            let speed = d.vx.hypot(d.vy).max(1e-6);
            Dart {
                pos: [d.x, d.y],
                dir: [d.vx / speed, d.vy / speed],
                color: color[d.team as usize],
            }
        }));
    }

    fn underlay(&self, painter: &egui::Painter, view: &View) {
        for rock in &self.flock.rocks {
            // A fan from the centre: right for any outline that is star-shaped.
            let centre = view.to_screen([rock.x, rock.y]);
            let edge: Vec<egui::Pos2> = (0..rock.outline.len())
                .map(|k| {
                    let angle = rock.rotation + k as f32 / rock.outline.len() as f32 * TAU;
                    let r = rock.radius * rock.outline[k];
                    view.to_screen([rock.x + angle.cos() * r, rock.y + angle.sin() * r])
                })
                .collect();
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(centre, ROCK_FILL);
            for &p in &edge {
                mesh.colored_vertex(p, ROCK_FILL);
            }
            let n = edge.len() as u32;
            for k in 0..n {
                mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
            }
            painter.add(egui::Shape::mesh(mesh));
            painter.add(egui::Shape::closed_line(
                edge,
                egui::Stroke::new(1.5, ROCK_EDGE),
            ));
        }
        // Over the rocks, so a wall stays readable while a rock drifts through.
        // Bars look built: a flat fill and straight edges.
        // Every edge first, then every fill, so walls that join show no
        // seam where one runs into the other.
        let on_screen =
            |bar: &Bar| egui::Rect::from_two_pos(view.to_screen(bar.min), view.to_screen(bar.max));
        let rects: Vec<egui::Rect> = self.flock.walls().iter().map(on_screen).collect();
        for &rect in &rects {
            painter.rect_filled(rect, 0.0, BAR_EDGE);
        }
        for &rect in &rects {
            painter.rect_filled(rect.shrink(1.5), 0.0, BAR_FILL);
        }
        // Doors, over the walls they slide out of. An open doorway that has
        // a door is marked with a faint outline, and in the second before
        // the doors move they flash: the outline when they are about to
        // shut, the door itself when it is about to open.
        if let (Some(doors), Some((phase, warning))) = (&self.flock.doors, self.flock.door_phase())
        {
            let lit = warning && ((self.flock.time * 6.0) as u32).is_multiple_of(2);
            if phase == Phase::Open {
                let stroke = if lit {
                    egui::Stroke::new(2.0, DOOR_EDGE)
                } else {
                    egui::Stroke::new(1.0, rgba(DOOR_EDGE, 0.35))
                };
                for door in &doors.doors {
                    let rect = egui::Rect::from_two_pos(
                        view.to_screen(door.min),
                        view.to_screen(door.max),
                    );
                    painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
                }
            }
            for rect in self.flock.door_bars().iter().map(on_screen) {
                painter.rect_filled(rect, 0.0, DOOR_EDGE);
                let fill = if lit { DOOR_EDGE } else { DOOR_FILL };
                painter.rect_filled(rect.shrink(1.5), 0.0, fill);
            }
        }
    }

    fn overlay(&self, painter: &egui::Painter, view: &View, hud: &Hud) {
        for (shot, age) in &self.tracers {
            let color = rgba(TRACER[shot.team as usize], 0.9 * (1.0 - age / TRACER_LIFE));
            painter.line_segment(
                [view.to_screen(shot.from), view.to_screen(shot.to)],
                (1.0, color),
            );
        }
        for (death, age) in &self.booms {
            let t = age / BOOM_LIFE;
            let stroke = (1.0, rgba(Color32::WHITE, 0.9 * (1.0 - t)));
            painter.circle_stroke(
                view.to_screen(death.at),
                (2.0 + t * 14.0) * view.scale,
                stroke,
            );
        }

        // A ring of dust spreading from where a rock broke.
        for (broke, age) in &self.dust {
            let t = age / DUST_LIFE;
            let stroke = (2.0, rgba(ROCK_EDGE, 0.8 * (1.0 - t)));
            painter.circle_stroke(
                view.to_screen(broke.at),
                broke.radius * (0.9 + 0.7 * t) * view.scale,
                stroke,
            );
        }

        let rect = view.rect;
        if hud.stats {
            self.stats_panel(painter, rect, hud);
        }
        if hud.graph {
            self.graph(painter, rect);
        }

        // Balance of forces along the bottom edge.
        let [a, b] = self.flock.count;
        let share = a as f32 / (a + b).max(1) as f32;
        let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 5.0), rect.max);
        painter.rect_filled(bar, 0.0, TEAM[1]);
        let amber = egui::Rect::from_min_max(
            bar.min,
            egui::pos2(bar.left() + bar.width() * share, bar.bottom()),
        );
        painter.rect_filled(amber, 0.0, TEAM[0]);

        if let Some(decided) = self.decided {
            let centre = rect.center();
            let Tally { start, left } = decided.tally;
            let (headline, color) = match decided.outcome {
                Outcome::Win(team) => (
                    format!("{} wins", TEAM_NAME[team as usize]),
                    TEAM[team as usize],
                ),
                _ => ("Draw".to_string(), Color32::WHITE),
            };
            let detail = match decided.outcome {
                Outcome::Win(team) => {
                    let (w, l) = (team as usize, 1 - team as usize);
                    let limit = if decided.time > TIME_LIMIT {
                        " at the time limit"
                    } else {
                        ""
                    };
                    format!(
                        "{} ({}) beat {} ({}) with {} left{limit}, {:.1} s",
                        self.cfg.doctrine[w].name,
                        start[w],
                        self.cfg.doctrine[l].name,
                        start[l],
                        left[w],
                        decided.time,
                    )
                }
                Outcome::Draw => format!("{} each left after {:.1} s", left[0], decided.time),
            };
            let tally = decided.tally;
            let score = format!(
                "score for the numbers: {} {:.0}%, {} {:.0}%",
                TEAM_NAME[0],
                tally.square_share(0) * 100.0,
                TEAM_NAME[1],
                tally.square_share(1) * 100.0,
            );
            let plate = egui::Rect::from_center_size(centre, egui::vec2(480.0, 104.0));
            painter.rect_filled(plate, 6.0, PANEL);
            let big = egui::FontId::proportional(34.0);
            let small = egui::FontId::proportional(14.0);
            let at = |dy: f32| centre + egui::vec2(0.0, dy);
            painter.text(at(-24.0), egui::Align2::CENTER_CENTER, headline, big, color);
            painter.text(
                at(12.0),
                egui::Align2::CENTER_CENTER,
                detail,
                small.clone(),
                GREY,
            );
            painter.text(at(32.0), egui::Align2::CENTER_CENTER, score, small, GREY);
        }
    }

    fn status(&self) -> String {
        let [a, b] = self.flock.count;
        format!(
            "{} drones · {} rocks · seed {} · {:.1} s · {} battles",
            a + b,
            self.flock.rocks.len(),
            self.seed,
            self.decided.map_or(self.flock.time, |d| d.time),
            self.session.battles,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: [f32; 2] = [800.0, 600.0];

    fn fixed() -> Setup {
        Setup {
            doctrine: [Some(Doctrine::SWARM), Some(Doctrine::PHALANX)],
            formation: [Some(Formation::Wall), Some(Formation::Ring)],
            size: [400, 900],
            random_sizes: false,
            kind: Some(Rocks::Drifting),
            rocks: 6,
            bars: Some(Bars::None),
            lopsided: Some(false),
            doors: Some(false),
            apply_now: false,
        }
    }

    fn all_random() -> Setup {
        Setup {
            doctrine: [None; 2],
            formation: [None; 2],
            random_sizes: true,
            kind: None,
            bars: None,
            lopsided: None,
            doors: None,
            ..fixed()
        }
    }

    #[test]
    fn a_fixed_setup_resolves_to_itself() {
        for seed in 0..20 {
            let cfg = fixed().resolve(seed, FIELD);
            assert_eq!(cfg.doctrine, [Doctrine::SWARM, Doctrine::PHALANX]);
            assert_eq!(cfg.formation, [Formation::Wall, Formation::Ring]);
            assert_eq!((cfg.size, cfg.rocks, cfg.seed), ([400, 900], 6, seed));
            assert_eq!((cfg.width, cfg.height), (800.0, 600.0));
        }
    }

    #[test]
    fn random_choices_replay_from_the_seed_and_stay_in_range() {
        let setup = all_random();
        for seed in 0..200 {
            let cfg = setup.resolve(seed, FIELD);
            assert_eq!(cfg, setup.resolve(seed, FIELD));
            assert!((80..=400).contains(&cfg.size[0]), "{:?}", cfg.size);
            assert!((180..=900).contains(&cfg.size[1]), "{:?}", cfg.size);
            assert!(cfg.rocks <= 6);
            assert!(!cfg.flow || cfg.rocks <= FLOW_DRIFTERS);
        }
    }

    #[test]
    fn random_choices_vary_and_the_sides_differ() {
        let setup = all_random();
        let battles: Vec<Config> = (0..200).map(|seed| setup.resolve(seed, FIELD)).collect();
        for team in 0..2 {
            for doctrine in Doctrine::ALL {
                assert!(battles.iter().any(|c| c.doctrine[team] == doctrine));
            }
            for formation in Formation::ALL {
                assert!(battles.iter().any(|c| c.formation[team] == formation));
            }
        }
        for rocks in 0..=6 {
            assert!(
                battles.iter().any(|c| c.rocks == rocks),
                "never {rocks} rocks"
            );
        }
        for kind in Rocks::ALL {
            assert!(
                battles.iter().any(|c| Rocks::of(c) == kind),
                "never {}",
                kind.name()
            );
        }
        for bars in Bars::ALL {
            assert!(
                battles.iter().any(|c| Bars::of(c) == bars),
                "never {}",
                bars.name()
            );
        }
        // The two sides draw separately: they must not always match.
        assert!(battles.iter().any(|c| c.doctrine[0] != c.doctrine[1]));
        assert!(battles.iter().any(|c| c.formation[0] != c.formation[1]));
    }

    /// Left to chance, half the battles among rooms or in a maze have doors,
    /// and no other battle ever does.
    #[test]
    fn half_of_random_rooms_and_mazes_have_doors() {
        let setup = all_random();
        let (mut drawn, mut doors) = (0usize, 0usize);
        for seed in 0..3000 {
            let cfg = setup.resolve(seed, FIELD);
            if cfg.barriers.is_some_and(Layout::drawn) {
                drawn += 1;
                doors += usize::from(cfg.doors);
            } else {
                assert!(!cfg.doors, "seed {seed}: {:?}", cfg.barriers);
            }
        }
        let share = doors as f32 / drawn as f32;
        assert!(
            drawn > 400 && (share - 0.5).abs() < 0.06,
            "{doors} of {drawn}"
        );
        let asked = Setup {
            bars: Some(Bars::Laid(Layout::Pinwheel)),
            doors: Some(true),
            ..fixed()
        };
        assert!(!asked.resolve(1, FIELD).doors);
    }

    /// Left to chance, a battle among rooms or in a maze is lopsided one
    /// time in three. A fixed layout never is, whatever the setting says,
    /// and a setting that is not left to chance is kept.
    #[test]
    fn a_third_of_random_rooms_and_mazes_are_lopsided() {
        let setup = all_random();
        let (mut drawn, mut lopsided) = (0usize, 0usize);
        for seed in 0..6000 {
            let cfg = setup.resolve(seed, FIELD);
            if cfg.barriers.is_some_and(Layout::drawn) {
                drawn += 1;
                lopsided += usize::from(cfg.lopsided);
            } else {
                assert!(!cfg.lopsided, "seed {seed}: {:?}", cfg.barriers);
            }
        }
        let share = lopsided as f32 / drawn as f32;
        assert!(
            drawn > 1000 && (share - 1.0 / 3.0).abs() < 0.04,
            "{lopsided} of {drawn}"
        );

        for (bars, asked, expected) in [
            (Layout::Maze, true, true),
            (Layout::Rooms, false, false),
            (Layout::Pinwheel, true, false),
        ] {
            let setup = Setup {
                bars: Some(Bars::Laid(bars)),
                lopsided: Some(asked),
                ..all_random()
            };
            assert!((0..50).all(|seed| setup.resolve(seed, FIELD).lopsided == expected));
        }
    }

    /// Rocks and barriers are drawn separately, and a random barriers draw is
    /// none half the time. So of every six battles one is open, two have
    /// rocks only, one has barriers only and two have both.
    #[test]
    fn random_fields_come_in_the_shares_agreed() {
        let setup = all_random();
        let battles = 6000;
        // Open, rocks only, barriers only, both.
        let mut share = [0usize; 4];
        for seed in 0..battles {
            let cfg = setup.resolve(seed, FIELD);
            let rocks = Rocks::of(&cfg) != Rocks::None;
            share[usize::from(rocks) + 2 * usize::from(cfg.barriers.is_some())] += 1;
        }
        for (k, sixths) in [(0, 1), (1, 2), (2, 1), (3, 2)] {
            let expected = battles as usize * sixths / 6;
            let off = share[k].abs_diff(expected);
            assert!(off < 150, "{share:?}: share {k} should be near {expected}");
        }
    }

    #[test]
    fn barriers_come_in_the_layout_asked_for_with_or_without_rocks() {
        let asked = Setup {
            bars: Some(Bars::Laid(Layout::Pinwheel)),
            ..fixed()
        };
        for seed in 0..20 {
            let cfg = asked.resolve(seed, FIELD);
            assert_eq!((cfg.barriers, cfg.rocks), (Some(Layout::Pinwheel), 6));
        }
        let alone = Setup {
            kind: Some(Rocks::None),
            ..asked
        };
        let cfg = alone.resolve(1, FIELD);
        assert_eq!(
            (cfg.barriers, cfg.rocks, cfg.flow),
            (Some(Layout::Pinwheel), 0, false)
        );
        assert_eq!(fixed().resolve(1, FIELD).barriers, None);
        let field = Reference {
            rocks: 3,
            flow: true,
            barriers: Some(Layout::Bar),
            lopsided: false,
            doors: false,
        };
        let mixed = Setup::reference(300, field).resolve(1, FIELD);
        assert_eq!(
            (mixed.barriers, mixed.rocks, mixed.flow),
            (Some(Layout::Bar), 3, true)
        );
    }

    #[test]
    fn the_result_is_fixed_once_the_battle_is_decided() {
        let mut scene = FlockScene::new(false, Some(50), Reference::default());
        scene.setup.size = [40, 60];
        scene.setup.rocks = 0;
        scene.begin();
        assert!(scene.decided.is_none());
        while scene.decided.is_none() {
            scene.step();
        }
        let (decided, status) = (scene.decided, scene.status());
        let time = decided.unwrap().time;
        assert!(status.contains(&format!("{time:.1} s")), "{status}");
        // The sim keeps running behind the result; the result must not move.
        for _ in 0..300 {
            scene.step();
        }
        assert!(scene.flock.time > time + 4.0);
        assert_eq!(scene.decided, decided);
        assert_eq!(scene.status(), status);
        assert_eq!(scene.session.battles, 1);
    }

    #[test]
    fn the_stats_for_a_battle_stand_still_once_it_is_decided() {
        let hud = Hud {
            stats: true,
            graph: true,
            fps: 60.0,
            step_ms: 0.5,
        };
        let mut scene = FlockScene::new(false, Some(50), Reference::default());
        scene.setup.rocks = 0;
        scene.begin();
        let before = scene.battle_lines(&hud);
        for _ in 0..12 {
            scene.step();
        }
        assert!(!scene.frozen());
        assert_ne!(scene.battle_lines(&hud), before, "the clock should run");
        while !scene.frozen() {
            scene.step();
        }
        let lines = scene.battle_lines(&hud);
        for _ in 0..300 {
            scene.step();
        }
        assert_eq!(scene.battle_lines(&hud), lines);
    }

    #[test]
    fn an_untouched_window_plays_everything_random() {
        let setup = FlockScene::new(false, None, Reference::default()).setup;
        assert_eq!(setup, Setup::launch());
        assert_eq!((setup.doctrine, setup.formation), ([None; 2], [None; 2]));
        assert_eq!((setup.size, setup.rocks), ([1500; 2], 12));
        assert!(setup.random_sizes && setup.kind.is_none() && setup.bars.is_none());
        // A fleet size alone asks for the fixed battle used for timing.
        assert_eq!(
            FlockScene::new(false, Some(300), Reference::default()).setup,
            Setup::reference(300, Reference::default())
        );
        let both = FlockScene::new(true, Some(300), Reference::default()).setup;
        assert!(both.random_sizes && both.size == [300; 2]);
    }

    #[test]
    fn a_doctrine_change_waits_for_the_next_battle_unless_applied_now() {
        let mut scene = FlockScene::new(false, Some(60), Reference::default());
        scene.begin();
        for _ in 0..30 {
            scene.step();
        }
        let (time, count) = (scene.flock.time, scene.flock.count);

        scene.setup.doctrine[0] = Some(Doctrine::PHALANX);
        scene.setup.formation[1] = Some(Formation::Ring);
        scene.settings_closed();
        assert_eq!(scene.flock.doctrine[0], Doctrine::SWARM);

        scene.setup.apply_now = true;
        scene.settings_closed();
        assert_eq!(scene.flock.doctrine, [Doctrine::PHALANX, Doctrine::PINCER]);
        assert_eq!(scene.cfg.doctrine[0], Doctrine::PHALANX);
        // Live means live: the battle carried on, and nothing else changed.
        assert_eq!((scene.flock.time, scene.flock.count), (time, count));
        assert_eq!(scene.cfg.formation[1], Formation::Squadrons);

        scene.restart();
        assert_eq!(scene.cfg.formation[1], Formation::Ring);
        assert_eq!(scene.flock.doctrine[0], Doctrine::PHALANX);
    }

    #[test]
    fn applying_now_leaves_a_random_doctrine_as_the_seed_chose_it() {
        let mut scene = FlockScene::new(false, None, Reference::default());
        scene.begin();
        let chosen = scene.flock.doctrine;
        scene.setup.apply_now = true;
        scene.settings_closed();
        assert_eq!(scene.flock.doctrine, chosen);
    }

    #[test]
    fn a_session_adds_up() {
        let mut session = Session::default();
        assert_eq!(session.score(), None);
        // Ten against a hundred: the hundred win and lose twenty.
        session.record(
            Outcome::Win(1),
            Tally {
                start: [10, 100],
                left: [0, 80],
            },
        );
        session.record(
            Outcome::Win(0),
            Tally {
                start: [50, 50],
                left: [20, 0],
            },
        );
        session.record(
            Outcome::Draw,
            Tally {
                start: [50, 50],
                left: [5, 5],
            },
        );
        assert_eq!(
            (session.battles, session.wins, session.draws),
            (3, [1, 1], 1)
        );
        assert_eq!(session.kills, [20 + 50 + 45, 10 + 30 + 45]);
        let score = session.score().unwrap();
        assert!((score[0] + score[1] - 100.0).abs() < 1e-9);
        // The underdog's lost battle still lifts its score above the winner's.
        assert!(score[0] > score[1]);
    }
}
