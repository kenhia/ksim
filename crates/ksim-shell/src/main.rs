//! The ksim window.
//!
//! The shell owns the window, the frame loop and the GPU drawing. A
//! [`scene::Scene`] supplies everything specific to one simulation.
//!
//! ```text
//! ksim [--random] [--fleet N] [--speed 1|2|4|8]|2|4|8]
//!      [--exit-after SECONDS] [--screenshot FILE.png [--at SECONDS]]
//! ```
//!
//! `--random` starts with every random option on. The rest exist so the
//! window can be checked without anyone watching:
//! run for a few seconds, save a frame, print what happened, and exit.

mod darts;
mod flock_scene;
mod png;
mod scene;

use eframe::egui;
use eframe::egui_wgpu;
use scene::{Scene, View};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(7, 10, 16);
/// At most this many steps of catching up per frame, before speed is applied.
/// A slow frame then slows the battle down instead of snowballing.
const MAX_CATCH_UP: usize = 4;

#[derive(Default)]
struct Options {
    /// Starting fleet size for both sides, in place of one chosen to suit the window.
    fleet: Option<usize>,
    /// Start with every random option on.
    random: bool,
    /// Starting speed multiplier.
    speed: usize,
    exit_after: Option<f32>,
    screenshot: Option<PathBuf>,
    screenshot_at: f32,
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
    speed: usize,
    /// Simulated time owed to the scene, in seconds.
    backlog: f32,
    fps: f32,
    step_ms: f32,
    frames: u64,
    steps: u64,
    started: Instant,
    screenshot_requested: bool,
    screenshot_saved: Arc<AtomicBool>,
    closing: bool,
}

impl Shell {
    fn new(scene: Box<dyn Scene>, options: Options) -> Self {
        Shell {
            speed: options.speed,
            scene,
            options,
            paused: false,
            backlog: 0.0,
            fps: 60.0,
            step_ms: 0.0,
            frames: 0,
            steps: 0,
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
            for _ in 0..steps {
                self.scene.step();
            }
            let each = began.elapsed().as_secs_f32() * 1000.0 / steps as f32;
            self.step_ms += (each - self.step_ms) * 0.05;
            self.steps += steps as u64;
        }
        self.scene.tick(dt);
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        self.scene.controls(ui);
        ui.separator();
        if ui
            .button(if self.paused { "Resume" } else { "Pause" })
            .on_hover_text("Space")
            .clicked()
        {
            self.paused = !self.paused;
        }
        egui::ComboBox::from_id_salt("speed")
            .selected_text(format!("{}×", self.speed))
            .width(44.0)
            .show_ui(ui, |ui| {
                for speed in [1, 2, 4, 8] {
                    ui.selectable_value(&mut self.speed, speed, format!("{speed}×"));
                }
            });
        ui.separator();
        let status = format!(
            "{:.0} fps · {:.2} ms/step · {}",
            self.fps,
            self.step_ms,
            self.scene.status()
        );
        ui.label(egui::RichText::new(status).weak());
    }

    fn canvas(&mut self, ui: &mut egui::Ui, dt: f32) {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        self.scene.set_canvas([rect.width(), rect.height()]);
        if !self.paused {
            self.advance(dt);
        }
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
        self.scene.overlay(&painter, &view);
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
            println!(
                "ksim: {} frames in {:.1} s ({:.0} fps), {} steps, {:.2} ms/step, {}",
                self.frames,
                elapsed,
                self.frames as f32 / elapsed,
                self.steps,
                self.step_ms,
                self.scene.status(),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (dt, space, restart) = ui.input(|i| {
            (
                i.stable_dt.min(0.1),
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::R),
            )
        });
        self.frames += 1;
        self.fps += (1.0 / dt.max(1e-4) - self.fps) * 0.05;
        if space {
            self.paused = !self.paused;
        }
        if restart {
            self.scene.restart();
        }

        egui::Panel::top("controls").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| self.controls(ui));
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BACKGROUND))
            .show(ui, |ui| self.canvas(ui, dt));

        self.unattended(&ctx);
        ctx.request_repaint();
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_options(&args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\nusage: ksim [--random] [--fleet N] [--speed N] [--exit-after SECONDS] [--screenshot FILE.png [--at SECONDS]]");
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
                Box::new(flock_scene::FlockScene::new(random, fleet)),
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
    }

    #[test]
    fn bad_options_are_reported() {
        assert!(parse_options(&strings(&["--exit-after"])).is_err());
        assert!(parse_options(&strings(&["--exit-after", "soon"])).is_err());
        assert!(parse_options(&strings(&["--frobnicate"])).is_err());
    }
}
