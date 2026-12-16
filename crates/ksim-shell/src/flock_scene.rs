//! The flocking drone combat sim, as the shell sees it.

use crate::darts::Dart;
use crate::scene::{Scene, View};
use eframe::egui::{self, Color32};
use ksim_flock::{Config, Death, Doctrine, Flock, Formation, Outcome, Shot, DT, TIME_LIMIT};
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

/// Seconds a tracer and an explosion stay on screen.
const TRACER_LIFE: f32 = 0.08;
const BOOM_LIFE: f32 = 0.35;
/// Seconds the result is shown before the next battle starts.
const RESTART_DELAY: f32 = 6.0;
/// Steps between samples of the strength graph.
const HISTORY_EVERY: u64 = 8;
const MAX_TRACERS: usize = 8000;

pub struct FlockScene {
    cfg: Config,
    flock: Flock,
    canvas: [f32; 2],
    /// False until the first battle has been sized to the real canvas.
    sized: bool,
    tracers: Vec<(Shot, f32)>,
    booms: Vec<(Death, f32)>,
    history: Vec<[usize; 2]>,
    steps: u64,
    /// Seconds since the battle was decided.
    decided_for: Option<f32>,
}

impl FlockScene {
    pub fn new() -> Self {
        let cfg = Config {
            formation: [Formation::Wedge, Formation::Squadrons],
            rocks: 5,
            ..Config::default()
        };
        FlockScene {
            flock: Flock::new(&cfg),
            cfg,
            canvas: [0.0; 2],
            sized: false,
            tracers: Vec::new(),
            booms: Vec::new(),
            history: Vec::new(),
            steps: 0,
            decided_for: None,
        }
    }

    fn begin(&mut self) {
        if self.canvas[0] > 1.0 && self.canvas[1] > 1.0 {
            (self.cfg.width, self.cfg.height) = (self.canvas[0], self.canvas[1]);
        }
        self.flock = Flock::new(&self.cfg);
        self.tracers.clear();
        self.booms.clear();
        self.history.clear();
        self.steps = 0;
        self.decided_for = None;
    }
}

fn rgba(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.0) as u8)
}

fn doctrine_picker(ui: &mut egui::Ui, id: &str, value: &mut Doctrine) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.name)
        .width(84.0)
        .show_ui(ui, |ui| {
            for option in Doctrine::ALL {
                ui.selectable_value(value, option, option.name);
            }
        });
    *value != before
}

fn formation_picker(ui: &mut egui::Ui, id: &str, value: &mut Formation) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.name())
        .width(92.0)
        .show_ui(ui, |ui| {
            for option in Formation::ALL {
                ui.selectable_value(value, option, option.name());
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
        let mut restart = false;
        for team in 0..2 {
            let count = egui::RichText::new(format!("{:>6}", self.flock.count[team]))
                .color(TEAM[team])
                .monospace();
            ui.label(count);
            if doctrine_picker(
                ui,
                ["doctrine-a", "doctrine-b"][team],
                &mut self.cfg.doctrine[team],
            ) {
                // Doctrine can change mid-battle; it is only a set of weights.
                self.flock.doctrine[team] = self.cfg.doctrine[team];
            }
            restart |= formation_picker(
                ui,
                ["formation-a", "formation-b"][team],
                &mut self.cfg.formation[team],
            );
            ui.separator();
        }
        let per_side = egui::Slider::new(&mut self.cfg.per_side, 100..=50_000)
            .logarithmic(true)
            .text("per side");
        restart |= settled_slider(ui, per_side);
        restart |= settled_slider(
            ui,
            egui::Slider::new(&mut self.cfg.rocks, 0..=12).text("rocks"),
        );
        if ui.button("Restart").on_hover_text("R").clicked() {
            self.cfg.seed += 1;
            restart = true;
        }
        if restart {
            self.begin();
        }
    }

    fn restart(&mut self) {
        self.cfg.seed += 1;
        self.begin();
    }

    fn set_canvas(&mut self, size: [f32; 2]) {
        self.canvas = size;
        if !self.sized && size[0] > 1.0 && size[1] > 1.0 {
            // First battle: pick a fleet that suits the window.
            let by_area = (size[0] * size[1] / 1200.0 / 100.0).round() as usize * 100;
            self.cfg.per_side = by_area.clamp(300, 2500);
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
        if self.decided_for.is_none() {
            if self.steps.is_multiple_of(HISTORY_EVERY) {
                self.history.push(self.flock.count);
            }
            if self.flock.finished() {
                self.history.push(self.flock.count);
                self.decided_for = Some(0.0);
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
        if let Some(shown) = &mut self.decided_for {
            *shown += seconds;
            if *shown > RESTART_DELAY {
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

        // Strength over time, bottom left.
        let rect = view.rect;
        let size = egui::vec2(220.0, 56.0);
        let graph = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.bottom() - size.y - 16.0),
            size,
        );
        painter.rect_filled(graph, 2.0, PANEL);
        let span = (self.history.len().saturating_sub(1)).max(120) as f32;
        for team in 0..2 {
            let line: Vec<egui::Pos2> = self
                .history
                .iter()
                .enumerate()
                .map(|(k, counts)| {
                    let strength = counts[team] as f32 / self.flock.per_side.max(1) as f32;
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

        if self.decided_for.is_some() {
            let centre = rect.center();
            let (headline, color) = match self.flock.outcome() {
                Some(Outcome::Win(team)) => (
                    format!("{} wins", TEAM_NAME[team as usize]),
                    TEAM[team as usize],
                ),
                _ => ("Draw".to_string(), Color32::WHITE),
            };
            let detail = match self.flock.outcome() {
                Some(Outcome::Win(team)) => {
                    let (w, l) = (team as usize, 1 - team as usize);
                    let limit = if self.flock.time > TIME_LIMIT {
                        " at the time limit"
                    } else {
                        ""
                    };
                    format!(
                        "{} beat {} with {} of {} left{limit}, {:.0} s",
                        self.cfg.doctrine[w].name,
                        self.cfg.doctrine[l].name,
                        self.flock.count[w],
                        self.flock.per_side,
                        self.flock.time,
                    )
                }
                _ => format!("{} each after {:.0} s", a, self.flock.time),
            };
            let plate = egui::Rect::from_center_size(centre, egui::vec2(460.0, 84.0));
            painter.rect_filled(plate, 6.0, PANEL);
            let big = egui::FontId::proportional(34.0);
            painter.text(
                centre - egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_CENTER,
                headline,
                big,
                color,
            );
            let small = egui::FontId::proportional(14.0);
            let grey = Color32::from_rgb(154, 166, 184);
            painter.text(
                centre + egui::vec2(0.0, 22.0),
                egui::Align2::CENTER_CENTER,
                detail,
                small,
                grey,
            );
        }
    }

    fn status(&self) -> String {
        let [a, b] = self.flock.count;
        format!(
            "{} drones · seed {} · {:.0} s",
            a + b,
            self.cfg.seed,
            self.flock.time
        )
    }
}
