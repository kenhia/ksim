//! The ksim window.
//!
//! The shell owns the window, the frame loop and the GPU drawing. A
//! [`scene::Scene`] supplies everything specific to one simulation.
//!
//! ```text
//! ksim [--fleet N] [--rocks N] [--flow] [--barriers NAME] [--lopsided] [--doors] [--speed 1|2|4|8] [--settings] [--wait] [--no-stats] [--no-graph]
//!      [--exit-after SECONDS] [--screenshot FILE.png [--at SECONDS]]
//! ```
//!
//! With no options the settings are shown for ten seconds and then a session
//! of random battles starts. The field fills the window; everything else is
//! drawn over it.
//!
//! Keys: Tab or Esc settings, Space pause, R new battle, S statistics,
//! G graph, and 1 2 4 8 for speed.
//!
//! `--fleet N` plays one fixed battle at that size, for timing. That, and
//! `--exit-after` and `--screenshot`, skip the ten second wait, so the window
//! can be checked without anyone watching: run for a few seconds, save a
//! frame, print what happened, and exit.
//! `--settings` and `--wait` put the settings and the wait back for such a run.

mod darts;
mod flock_scene;
mod png;
mod scene;

use eframe::egui;
use eframe::egui_wgpu;
use scene::{Hud, Scene, View};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(7, 10, 16);
/// At most this many steps of catching up per frame, before speed is applied.
/// A slow frame then slows the battle down instead of snowballing.
const MAX_CATCH_UP: usize = 4;
/// Stepping stops for the frame once it has taken this long, however many
/// steps are owed. A step slower than a frame would otherwise be run several
/// times a frame to catch up, and the picture would all but stop.
const STEP_BUDGET: Duration = Duration::from_millis(12);
/// The frame rate on show is frames counted over at least this long.
const FPS_WINDOW: Duration = Duration::from_millis(500);
/// Seconds the settings stay up at launch before the battles start by themselves.
const LAUNCH_WAIT: f32 = 10.0;
const SPEEDS: [usize; 4] = [1, 2, 4, 8];
const KEYS: &str = "Tab settings · Space pause · R new battle · S stats · G graph · 1 2 4 8 speed";

#[derive(Default)]
struct Options {
    /// Starting fleet size for both sides, in place of one chosen to suit the window.
    fleet: Option<usize>,
    /// Everything random even with `--fleet`. Kept from when it was not the default.
    random: bool,
    /// With `--fleet`, the drifting rocks of the fixed battle, in place of five.
    rocks: Option<usize>,
    /// With `--fleet`, play the fixed battle in an asteroid flow.
    flow: bool,
    /// With `--fleet`, play the fixed battle among these barriers.
    barriers: Option<ksim_flock::Layout>,
    /// With `--fleet`, draw rooms or a maze lopsided.
    lopsided: bool,
    /// With `--fleet`, give rooms or a maze doors that open and shut.
    doors: bool,
    /// Open the settings in a run that would otherwise skip them.
    settings: bool,
    /// Keep the ten second wait in a run that would otherwise skip it.
    wait: bool,
    no_stats: bool,
    no_graph: bool,
    /// Starting speed multiplier.
    speed: usize,
    exit_after: Option<f32>,
    screenshot: Option<PathBuf>,
    screenshot_at: f32,
}

impl Options {
    /// A run nobody is watching, or a timing run: no waiting at launch.
    fn unattended(&self) -> bool {
        self.exit_after.is_some() || self.screenshot.is_some() || self.fleet.is_some()
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        screenshot_at: 4.0,
        speed: 1,
        ..Options::default()
    };
    let mut it = args.iter();
    while let Some(key) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("`{key}` needs a value"));
        let seconds = |v: &String| {
            v.parse::<f32>()
                .map_err(|_| format!("`{v}` is not a number of seconds"))
        };
        match key.as_str() {
            "--exit-after" => options.exit_after = Some(seconds(value()?)?),
            "--screenshot" => options.screenshot = Some(PathBuf::from(value()?)),
            "--at" => options.screenshot_at = seconds(value()?)?,
            "--random" => options.random = true,
            "--flow" => options.flow = true,
            "--lopsided" => options.lopsided = true,
            "--doors" => options.doors = true,
            "--rocks" => {
                let v = value()?;
                let rocks = v
                    .parse()
                    .map_err(|_| format!("`--rocks {v}` is not a number"))?;
                options.rocks = Some(rocks);
            }
            "--barriers" => {
                let v = value()?;
                let layout = ksim_flock::Layout::from_name(v).ok_or_else(|| {
                    format!("`--barriers {v}` is not bar, two-bars, pinwheel, rooms or maze")
                })?;
                options.barriers = Some(layout);
            }
            "--settings" => options.settings = true,
            "--wait" => options.wait = true,
            "--no-stats" => options.no_stats = true,
            "--no-graph" => options.no_graph = true,
            "--fleet" => {
                let v = value()?;
                let size = v
                    .parse()
                    .map_err(|_| format!("`--fleet {v}` is not a number"))?;
                options.fleet = Some(size);
            }
            "--speed" => {
                let v = value()?;
                options.speed = match v.parse() {
                    Ok(speed @ (1 | 2 | 4 | 8)) => speed,
                    _ => return Err(format!("`--speed {v}` should be 1, 2, 4 or 8")),
                };
            }
            other => return Err(format!("unknown option `{other}`")),
        }
    }
    Ok(options)
}

/// Run the launch countdown for one frame. Any input stops it for good;
/// otherwise it returns true on the frame it runs out.
fn run_down(countdown: &mut Option<f32>, touched: bool, dt: f32) -> bool {
    if touched {
        *countdown = None;
    }
    let Some(left) = countdown else {
        return false;
    };
    *left -= dt;
    let over = *left <= 0.0;
    if over {
        *countdown = None;
    }
    over
}

fn save_screenshot(path: &PathBuf, image: &egui::ColorImage) -> std::io::Result<()> {
    let rgb: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    png::write_rgb(&mut file, image.width() as u32, image.height() as u32, &rgb)
}

struct Shell {
    scene: Box<dyn Scene>,
    options: Options,
    paused: bool,
    /// The settings are open, which also holds the sim still.
    flyout: bool,
    /// Seconds until the settings close by themselves; only at launch.
    countdown: Option<f32>,
    show_stats: bool,
    show_graph: bool,
    speed: usize,
    /// Simulated time owed to the scene, in seconds.
    backlog: f32,
    fps: f32,
    step_ms: f32,
    /// The frame rate and step cost on show: held while a result is up.
    shown: (f32, f32),
    frames: u64,
    /// When the frames now being counted for `fps` began, and how many.
    counting: (Instant, u32),
    steps: u64,
    /// Seconds spent stepping the scene and building what to draw, in all.
    /// The rest of a frame is egui, the GPU and waiting for the display.
    spent: [f32; 2],
    started: Instant,
    screenshot_requested: bool,
    screenshot_saved: Arc<AtomicBool>,
    closing: bool,
}

impl Shell {
    fn new(scene: Box<dyn Scene>, options: Options) -> Self {
        let waiting = options.wait || !options.unattended();
        Shell {
            speed: options.speed,
            flyout: waiting || options.settings,
            countdown: waiting.then_some(LAUNCH_WAIT),
            show_stats: !options.no_stats,
            show_graph: !options.no_graph,
            shown: (60.0, 0.0),
            scene,
            options,
            paused: false,
            backlog: 0.0,
            fps: 60.0,
            step_ms: 0.0,
            frames: 0,
            counting: (Instant::now(), 0),
            steps: 0,
            spent: [0.0; 2],
            started: Instant::now(),
            screenshot_requested: false,
            screenshot_saved: Arc::new(AtomicBool::new(false)),
            closing: false,
        }
    }

    fn advance(&mut self, dt: f32) {
        let step = self.scene.step_seconds();
        self.backlog += dt;
        let owed = (self.backlog / step) as usize;
        self.backlog -= owed as f32 * step;
        let steps = owed.min(MAX_CATCH_UP) * self.speed;
        if steps > 0 {
            let began = Instant::now();
            let mut done = 0;
            while done < steps {
                self.scene.step();
                done += 1;
                if began.elapsed() > STEP_BUDGET {
                    break;
                }
            }
            let spent = began.elapsed().as_secs_f32();
            let each = spent * 1000.0 / done as f32;
            // Smoothed over about a third of a second, at any frame rate.
            self.step_ms += (each - self.step_ms) * (spent * 3.0).clamp(0.05, 1.0);
            self.steps += done as u64;
        }
        self.scene.tick(dt);
    }

    fn set_flyout(&mut self, open: bool) {
        if self.flyout && !open {
            self.scene.settings_closed();
        }
        self.flyout = open;
        self.countdown = None;
    }

    /// Keys and the launch countdown.
    fn input(&mut self, ctx: &egui::Context, dt: f32) {
        use egui::Key;
        let typing = ctx.egui_wants_keyboard_input();
        let (pressed, touched) = ctx.input(|i| {
            let keys = [
                Key::Tab,
                Key::Escape,
                Key::Space,
                Key::R,
                Key::S,
                Key::G,
                Key::Num1,
                Key::Num2,
                Key::Num4,
                Key::Num8,
            ];
            let touched = i.pointer.any_pressed()
                || i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. }
                    )
                });
            (keys.map(|key| i.key_pressed(key)), touched)
        });
        if run_down(&mut self.countdown, touched, dt) {
            self.set_flyout(false);
        }
        if typing {
            return;
        }
        let [tab, escape, space, restart, stats, graph, speeds @ ..] = pressed;
        if tab || escape {
            self.set_flyout(!self.flyout);
        }
        if space {
            self.paused = !self.paused;
        }
        if restart {
            self.scene.restart();
        }
        self.show_stats ^= stats;
        self.show_graph ^= graph;
        for (speed, pressed) in SPEEDS.into_iter().zip(speeds) {
            if pressed {
                self.speed = speed;
            }
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.add_space(4.0);
        self.scene.settings(ui);
        ui.horizontal(|ui| {
            ui.label("speed");
            for speed in SPEEDS {
                ui.selectable_value(&mut self.speed, speed, format!("{speed}×"));
            }
        });
        ui.separator();
        let (mut close, mut restart) = (false, false);
        ui.horizontal(|ui| {
            let label = if self.countdown.is_some() {
                "Start"
            } else {
                "Close"
            };
            close = ui.button(label).on_hover_text("Tab or Esc").clicked();
            restart = ui
                .button("New battle")
                .on_hover_text("Start a new battle now with these settings (R)")
                .clicked();
        });
        if let Some(left) = self.countdown {
            ui.label(format!(
                "Starting in {:.0} s. Click or press a key to stay here.",
                left.ceil()
            ));
        }
        ui.label(egui::RichText::new(KEYS).weak().small());
        if restart {
            self.scene.restart();
        }
        if close || restart {
            self.set_flyout(false);
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, dt: f32) {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        self.scene.set_canvas([rect.width(), rect.height()]);
        let began = Instant::now();
        if !self.paused && !self.flyout {
            self.advance(dt);
        }
        self.spent[0] += began.elapsed().as_secs_f32();
        if !self.scene.frozen() {
            self.shown = (self.fps, self.step_ms);
        }
        let began = Instant::now();
        let view = View::fit(rect, self.scene.world());
        let painter = ui.painter_at(rect);
        self.scene.underlay(&painter, &view);
        let mut darts = Vec::new();
        self.scene.darts(&mut darts);
        let callback = darts::DartCallback {
            darts,
            xform: view.clip_transform(),
            size: 1.0,
        };
        painter.add(egui_wgpu::Callback::new_paint_callback(rect, callback));
        let hud = Hud {
            stats: self.show_stats,
            graph: self.show_graph,
            fps: self.shown.0,
            step_ms: self.shown.1,
        };
        self.scene.overlay(&painter, &view, &hud);
        self.spent[1] += began.elapsed().as_secs_f32();
        if self.paused && !self.flyout {
            painter.text(
                rect.center_top() + egui::vec2(0.0, 12.0),
                egui::Align2::CENTER_TOP,
                "paused (Space)",
                egui::FontId::proportional(14.0),
                egui::Color32::from_gray(170),
            );
        }
    }

    /// The unattended run: save a frame, report, close.
    fn unattended(&mut self, ctx: &egui::Context) {
        let elapsed = self.started.elapsed().as_secs_f32();
        if let Some(path) = &self.options.screenshot {
            if !self.screenshot_requested && elapsed >= self.options.screenshot_at {
                self.screenshot_requested = true;
                let (path, saved) = (path.clone(), self.screenshot_saved.clone());
                ctx.request_screenshot(move |image| {
                    match save_screenshot(&path, &image) {
                        Ok(()) => println!(
                            "ksim: saved {}x{} frame to {}",
                            image.width(),
                            image.height(),
                            path.display()
                        ),
                        Err(error) => eprintln!("ksim: could not save {}: {error}", path.display()),
                    }
                    saved.store(true, Ordering::Relaxed);
                });
            }
        }
        let Some(limit) = self.options.exit_after else {
            return;
        };
        let shot_pending =
            self.options.screenshot.is_some() && !self.screenshot_saved.load(Ordering::Relaxed);
        // Give a pending screenshot a little grace, but never hang on it.
        if !self.closing && elapsed >= limit && (!shot_pending || elapsed >= limit + 3.0) {
            self.closing = true;
            let frames = self.frames.max(1) as f32;
            let [stepping, building] = self.spent.map(|s| s * 1000.0 / frames);
            let frame = elapsed * 1000.0 / frames;
            println!(
                "ksim: {} frames in {:.1} s ({:.0} fps), {} steps, {:.2} ms/step, {}",
                self.frames,
                elapsed,
                frames / elapsed,
                self.steps,
                self.step_ms,
                self.scene.status(),
            );
            println!(
                "ksim: a frame took {frame:.1} ms: {stepping:.1} stepping, {building:.1} building the picture, {:.1} drawing and waiting",
                frame - stepping - building,
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dt = ui.input(|i| i.stable_dt.min(0.1));
        self.frames += 1;
        // Frames counted against the clock: what was really drawn. `dt` will
        // not do, as it is capped to keep the simulation steady.
        self.counting.1 += 1;
        let counted = self.counting.0.elapsed();
        if counted >= FPS_WINDOW {
            self.fps = self.counting.1 as f32 / counted.as_secs_f32();
            self.counting = (Instant::now(), 0);
        }
        self.input(&ctx, dt);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BACKGROUND))
            .show(ui, |ui| self.canvas(ui, dt));

        let corner = egui::Align2::LEFT_TOP;
        if self.flyout {
            egui::Window::new("settings")
                .title_bar(false)
                .resizable(false)
                .anchor(corner, [10.0, 10.0])
                .default_width(540.0)
                .show(&ctx, |ui| self.settings(ui));
        } else {
            let open = egui::Area::new(egui::Id::unique("open settings"))
                .anchor(corner, [10.0, 10.0])
                .show(&ctx, |ui| {
                    ui.button(egui::RichText::new("Settings").weak())
                        .on_hover_text(KEYS)
                        .clicked()
                })
                .inner;
            if open {
                self.set_flyout(true);
            }
        }

        self.unattended(&ctx);
        ctx.request_repaint();
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_options(&args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\nusage: ksim [--fleet N] [--rocks N] [--flow] [--barriers NAME] [--lopsided] [--doors] [--speed N] [--settings] [--no-stats] [--no-graph] [--exit-after SECONDS] [--screenshot FILE.png [--at SECONDS]]");
            return ExitCode::FAILURE;
        }
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ksim")
            .with_inner_size([1280.0, 800.0]),
        ..Default::default()
    };
    let (random, fleet) = (options.random, options.fleet);
    let field = flock_scene::Reference {
        rocks: options.rocks.unwrap_or(5),
        flow: options.flow,
        barriers: options.barriers,
        lopsided: options.lopsided,
        doors: options.doors,
    };
    let result = eframe::run_native(
        "ksim",
        native,
        Box::new(|cc| {
            let render_state = cc
                .wgpu_render_state
                .as_ref()
                .ok_or("ksim needs the wgpu renderer")?;
            let info = render_state.adapter.get_info();
            println!(
                "ksim: drawing on {} ({:?}, {:?})",
                info.name, info.backend, info.device_type
            );
            darts::install(render_state);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(Shell::new(
                Box::new(flock_scene::FlockScene::new(random, fleet, field)),
                options,
            )))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ksim: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn options_parse() {
        let options = parse_options(&strings(&[
            "--exit-after",
            "5",
            "--screenshot",
            "a.png",
            "--at",
            "2.5",
        ]))
        .unwrap();
        assert_eq!(options.exit_after, Some(5.0));
        assert_eq!(options.screenshot, Some(PathBuf::from("a.png")));
        assert_eq!(options.screenshot_at, 2.5);
        let plain = parse_options(&[]).unwrap();
        assert!(plain.exit_after.is_none() && !plain.random && plain.speed == 1);
        let fast = parse_options(&strings(&["--random", "--speed", "4"])).unwrap();
        assert!(fast.random && fast.speed == 4);
        assert!(parse_options(&strings(&["--speed", "3"])).is_err());
        assert!(!plain.unattended());
        assert!(options.unattended() && !fast.unattended());
        let timing = parse_options(&strings(&["--fleet", "900", "--no-graph"])).unwrap();
        assert!(timing.unattended() && timing.no_graph && !timing.no_stats);
    }

    #[test]
    fn the_launch_countdown_runs_out_once_unless_touched() {
        let mut countdown = Some(1.0);
        assert!(!run_down(&mut countdown, false, 0.4));
        assert!(!run_down(&mut countdown, false, 0.4));
        assert!(run_down(&mut countdown, false, 0.4));
        assert_eq!(countdown, None);
        assert!(!run_down(&mut countdown, false, 0.4));

        let mut countdown = Some(1.0);
        assert!(!run_down(&mut countdown, true, 0.4));
        assert_eq!(countdown, None);
        assert!(!run_down(&mut countdown, false, 5.0));
    }

    #[test]
    fn bad_options_are_reported() {
        assert!(parse_options(&strings(&["--exit-after"])).is_err());
        assert!(parse_options(&strings(&["--exit-after", "soon"])).is_err());
        assert!(parse_options(&strings(&["--frobnicate"])).is_err());
    }
}
