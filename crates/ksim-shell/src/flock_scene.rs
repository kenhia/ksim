//! The flocking drone combat sim, as the shell sees it.

use crate::darts::Dart;
use crate::scene::{Scene, View};
use eframe::egui::{self, Color32};
use ksim_flock::{
    hash01, Config, Death, Doctrine, Flock, Formation, Outcome, Shot, Tally, DT, TIME_LIMIT,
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
const PANEL: Color32 = Color32::from_rgba_premultiplied(7, 10, 16, 215);
const GREY: Color32 = Color32::from_rgb(154, 166, 184);

/// Seconds a tracer and an explosion stay on screen.
const TRACER_LIFE: f32 = 0.08;
const BOOM_LIFE: f32 = 0.35;
/// Seconds the result is shown before the next battle starts.
const RESTART_DELAY: f32 = 6.0;
/// Steps between samples of the strength graph.
const HISTORY_EVERY: u64 = 8;
const MAX_TRACERS: usize = 8000;
/// A randomised fleet is at least this fraction of its slider value.
const SMALLEST_RANDOM_FLEET: f32 = 0.2;

/// What the controls say. `None` in a picker means "Random": a fresh choice
/// every battle.
#[derive(Clone, Debug, PartialEq)]
struct Setup {
    doctrine: [Option<Doctrine>; 2],
    formation: [Option<Formation>; 2],
    /// Fleet size per side; the upper limit when `random_sizes` is on.
    size: [usize; 2],
    random_sizes: bool,
    /// Number of rocks; the upper limit when `random_rocks` is on.
    rocks: usize,
    random_rocks: bool,
}

impl Setup {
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
        Config {
            width: field[0],
            height: field[1],
            size: [a.2, b.2],
            doctrine: [a.0, b.0],
            formation: [a.1, b.1],
            rocks: if self.random_rocks {
                pick(6, self.rocks + 1)
            } else {
                self.rocks
            },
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

pub struct FlockScene {
    setup: Setup,
    seed: u64,
    /// The battle being fought, as resolved from `setup` and `seed`.
    cfg: Config,
    flock: Flock,
    canvas: [f32; 2],
    /// False until the first battle has been sized to the real canvas.
    sized: bool,
    /// Whether that first battle also picks a fleet to suit the canvas.
    auto_size: bool,
    tracers: Vec<(Shot, f32)>,
    booms: Vec<(Death, f32)>,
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
    /// `random` starts with every random option switched on. `fleet` sets both
    /// sides' size; without it the first battle is sized to suit the window.
    pub fn new(random: bool, fleet: Option<usize>) -> Self {
        let setup = Setup {
            doctrine: if random {
                [None; 2]
            } else {
                [Some(Doctrine::SWARM), Some(Doctrine::PINCER)]
            },
            formation: if random {
                [None; 2]
            } else {
                [Some(Formation::Wedge), Some(Formation::Squadrons)]
            },
            size: [fleet.unwrap_or(700); 2],
            random_sizes: random,
            rocks: if random { 8 } else { 5 },
            random_rocks: random,
        };
        let cfg = setup.resolve(1, [1024.0, 768.0]);
        FlockScene {
            flock: Flock::new(&cfg),
            cfg,
            setup,
            seed: 1,
            canvas: [0.0; 2],
            sized: false,
            auto_size: fleet.is_none(),
            tracers: Vec::new(),
            booms: Vec::new(),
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
        self.history.clear();
        self.steps = 0;
        self.decided = None;
        self.shown = 0.0;
    }

    fn stats_panel(&self, painter: &egui::Painter, rect: egui::Rect) {
        let session = &self.session;
        let mono = egui::FontId::monospace(12.0);
        let size = egui::vec2(252.0, 112.0);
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
        y += 18.0;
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
) -> bool {
    let before = *value;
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
    *value != before
}

/// A slider whose change is only reported once the drag ends, so dragging
/// does not restart the battle on every pixel.
fn settled_slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> bool {
    let response = ui.add(slider);
    response.drag_stopped() || (response.changed() && !response.dragged())
}

impl Scene for FlockScene {
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().slider_width = 70.0;
        let mut restart = false;
        for team in 0..2 {
            let count = egui::RichText::new(format!("{:>6}", self.flock.count[team]))
                .color(TEAM[team])
                .monospace();
            ui.label(count);
            let doctrine = &mut self.setup.doctrine[team];
            let id = ["doctrine-a", "doctrine-b"][team];
            if picker(
                ui,
                id,
                doctrine,
                &Doctrine::ALL,
                |d| d.name,
                self.cfg.doctrine[team],
            ) {
                match *doctrine {
                    // A named doctrine can change mid-battle; it is only a set of weights.
                    Some(chosen) => {
                        self.cfg.doctrine[team] = chosen;
                        self.flock.doctrine[team] = chosen;
                    }
                    None => restart = true,
                }
            }
            let id = ["formation-a", "formation-b"][team];
            let formation = &mut self.setup.formation[team];
            let used = self.cfg.formation[team];
            restart |= picker(ui, id, formation, &Formation::ALL, Formation::name, used);
            let size = egui::Slider::new(&mut self.setup.size[team], 50..=50_000).logarithmic(true);
            restart |= settled_slider(ui, size);
            ui.separator();
        }
        restart |= ui
            .checkbox(&mut self.setup.random_sizes, "random sizes")
            .on_hover_text("Each battle, each side gets between 20% and 100% of its slider value")
            .changed();
        ui.separator();
        ui.label("rocks");
        let rocks = egui::Slider::new(&mut self.setup.rocks, 0..=12);
        restart |= settled_slider(ui, rocks);
        restart |= ui
            .checkbox(&mut self.setup.random_rocks, "random rocks")
            .on_hover_text("Each battle has between none and the slider's number of rocks")
            .changed();
        ui.separator();
        if ui.button("Restart").on_hover_text("R").clicked() {
            self.seed += 1;
            restart = true;
        }
        if ui.button("Reset stats").clicked() {
            self.session = Session::default();
        }
        if restart {
            self.begin();
        }
    }

    fn restart(&mut self) {
        self.seed += 1;
        self.begin();
    }

    fn set_canvas(&mut self, size: [f32; 2]) {
        self.canvas = size;
        if !self.sized && size[0] > 1.0 && size[1] > 1.0 {
            if self.auto_size {
                // First battle: pick a fleet that suits the window.
                let by_area = (size[0] * size[1] / 1200.0 / 100.0).round() as usize * 100;
                self.setup.size = [by_area.clamp(300, 2500); 2];
            }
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
        self.tracers.retain(|(_, age)| *age < TRACER_LIFE);
        self.booms.retain(|(_, age)| *age < BOOM_LIFE);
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
    }

    fn overlay(&self, painter: &egui::Painter, view: &View) {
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

        let rect = view.rect;
        self.stats_panel(painter, rect);

        // Strength over time, bottom left. Each side is drawn against the
        // larger starting fleet, so an outnumbered side starts lower.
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
            rocks: 6,
            random_rocks: false,
        }
    }

    fn all_random() -> Setup {
        Setup {
            doctrine: [None; 2],
            formation: [None; 2],
            random_sizes: true,
            random_rocks: true,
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
        // The two sides draw separately: they must not always match.
        assert!(battles.iter().any(|c| c.doctrine[0] != c.doctrine[1]));
        assert!(battles.iter().any(|c| c.formation[0] != c.formation[1]));
    }

    #[test]
    fn the_result_is_fixed_once_the_battle_is_decided() {
        let mut scene = FlockScene::new(false, None);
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
