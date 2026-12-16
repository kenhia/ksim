//! What the shell needs from a simulation.
//!
//! A sim crate knows nothing about windows. A scene is the adapter that sits
//! between one sim and the shell: it owns the sim, steps it, offers its
//! controls, and says what to draw. Adding a second sim means writing a second
//! scene; the shell itself does not change.

use crate::darts::Dart;
use eframe::egui;

/// Maps world coordinates onto the canvas.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The canvas, in egui points.
    pub rect: egui::Rect,
    /// Points per world unit.
    pub scale: f32,
    /// Where the world's origin lands on screen.
    pub origin: egui::Pos2,
}

impl View {
    /// Fit a world of the given size inside `rect`, centred, keeping its shape.
    pub fn fit(rect: egui::Rect, world: [f32; 2]) -> View {
        let scale = (rect.width() / world[0]).min(rect.height() / world[1]);
        let used = egui::vec2(world[0], world[1]) * scale;
        View {
            rect,
            scale,
            origin: rect.min + (rect.size() - used) / 2.0,
        }
    }

    pub fn to_screen(self, world: [f32; 2]) -> egui::Pos2 {
        self.origin + egui::vec2(world[0], world[1]) * self.scale
    }

    /// World to clip space within `rect`, for [`crate::darts::DartCallback`].
    pub fn clip_transform(&self) -> [f32; 4] {
        let offset = self.origin - self.rect.min;
        [
            2.0 * self.scale / self.rect.width(),
            -2.0 * self.scale / self.rect.height(),
            2.0 * offset.x / self.rect.width() - 1.0,
            1.0 - 2.0 * offset.y / self.rect.height(),
        ]
    }
}

pub trait Scene {
    /// Widgets for the top bar. The shell adds pause and speed itself.
    fn controls(&mut self, ui: &mut egui::Ui);

    /// Start again from the beginning.
    fn restart(&mut self);

    /// The canvas size in points, told every frame. A scene may use it to
    /// size its world the next time it restarts.
    fn set_canvas(&mut self, size: [f32; 2]);

    /// Simulated seconds covered by one call to [`Self::step`].
    fn step_seconds(&self) -> f32;

    /// Advance the simulation by one fixed step.
    fn step(&mut self);

    /// Called once a frame with the real time elapsed, while not paused.
    /// For effects that fade and anything else tied to wall-clock time.
    fn tick(&mut self, seconds: f32);

    /// World size in world units.
    fn world(&self) -> [f32; 2];

    /// Append one dart per thing to draw on the GPU.
    fn darts(&self, out: &mut Vec<Dart>);

    /// Drawn beneath the darts, with egui's painter.
    fn underlay(&self, painter: &egui::Painter, view: &View);

    /// Drawn over the darts, with egui's painter.
    fn overlay(&self, painter: &egui::Painter, view: &View);

    /// A short line for the status bar.
    fn status(&self) -> String;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_is_centred_and_keeps_its_shape() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 50.0), egui::vec2(800.0, 400.0));
        let view = View::fit(rect, [100.0, 100.0]);
        assert_eq!(view.scale, 4.0);
        assert_eq!(view.to_screen([0.0, 0.0]), egui::pos2(210.0, 50.0));
        assert_eq!(view.to_screen([100.0, 100.0]), egui::pos2(610.0, 450.0));
    }

    #[test]
    fn clip_transform_maps_the_canvas_corners() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 50.0), egui::vec2(800.0, 400.0));
        let view = View::fit(rect, [200.0, 100.0]);
        let [sx, sy, ox, oy] = view.clip_transform();
        let clip = |x: f32, y: f32| [x * sx + ox, y * sy + oy];
        // The world fills the canvas exactly: top-left is (-1, 1) in clip space.
        assert_eq!(clip(0.0, 0.0), [-1.0, 1.0]);
        assert_eq!(clip(200.0, 100.0), [1.0, -1.0]);
        assert_eq!(clip(100.0, 50.0), [0.0, 0.0]);
    }
}
