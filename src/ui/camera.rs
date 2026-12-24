//! The view onto the archive: how far in it is, and what it is centred on.
//!
//! A point is drawn at `centre + (point - centre) * zoom + pan`. Both values are live, so moving
//! the camera repaints without building the view again.

use rune::live::Binding;
use rune::{Live, LiveText, Spring};

const NEAREST: f32 = 4.0;
const FARTHEST: f32 = 0.6;
/// From here on there is room for the names of subagents and processes.
const NAMES: f32 = 1.7;

pub struct Camera {
    zoom: f32,
    pan: [f32; 2],
    held: [f32; 2],
    /// The size of the field, as last drawn.
    pub field: std::cell::Cell<[f32; 2]>,
    live_zoom: Live<f32>,
    live_pan: Live<[f32; 2]>,
    pub caption: LiveText,
}

impl Camera {
    pub fn new() -> Camera {
        Camera {
            zoom: 1.0,
            pan: [0.0; 2],
            held: [0.0; 2],
            field: std::cell::Cell::new([800.0, 600.0]),
            live_zoom: Live::new(1.0),
            live_pan: Live::new([0.0; 2]),
            caption: LiveText::new("100%"),
        }
    }

    /// Both settle on one curve, so the point under the pointer stays there on the way.
    pub fn bindings(&self) -> (Binding<[f32; 2]>, Binding<f32>) {
        let curve = Spring::new(0.28, 0.0);
        (self.live_pan.smooth(curve), self.live_zoom.smooth(curve))
    }

    pub fn close(&self) -> bool {
        self.zoom >= NAMES
    }

    pub fn moved(&self) -> bool {
        self.zoom != 1.0 || self.pan != [0.0; 2]
    }

    fn set(&mut self, pan: [f32; 2], zoom: f32) {
        self.zoom = zoom;
        // The middle of the window always shows some part of the field.
        let field = self.field.get();
        for k in 0..2 {
            let most = field[k] * 0.5 * zoom;
            self.pan[k] = pan[k].clamp(-most, most);
        }
        self.caption.set(format!("{:.0}%", zoom * 100.0));
    }

    fn glide(&self) {
        self.live_zoom.set(self.zoom);
        self.live_pan.set(self.pan);
    }

    /// Zooms by `factor` and keeps what is at `at` in its place. Says whether the view has to be
    /// built again.
    pub fn zoom(&mut self, factor: f32, at: Option<[f32; 2]>) -> bool {
        let was = (self.close(), self.moved());
        let mut zoom = (self.zoom * factor).clamp(FARTHEST, NEAREST);
        if (zoom - 1.0).abs() < 0.02 {
            zoom = 1.0;
        }
        let field = self.field.get();
        let from = at.map_or([0.0; 2], |p| [p[0] - field[0] * 0.5, p[1] - field[1] * 0.5]);
        let k = zoom / self.zoom;
        let pan = [0, 1].map(|i| from[i] - (from[i] - self.pan[i]) * k);
        self.set(pan, zoom);
        self.glide();
        was != (self.close(), self.moved())
    }

    pub fn hold(&mut self) {
        self.held = self.pan;
    }

    /// Moves with the hand, without delay. Says whether the view has to be built again.
    pub fn drag(&mut self, dx: f32, dy: f32) -> bool {
        let was = self.moved();
        self.set([self.held[0] + dx, self.held[1] + dy], self.zoom);
        self.live_zoom.snap(self.zoom);
        self.live_pan.snap(self.pan);
        was != self.moved()
    }

    /// Shows everything again.
    pub fn reset(&mut self) {
        self.set([0.0; 2], 1.0);
        self.glide();
    }

    /// Centres on a point of the field unless it already shows well inside the window.
    pub fn follow(&mut self, p: [f32; 2]) {
        let field = self.field.get();
        let from = [0, 1].map(|i| (p[i] - field[i] * 0.5) * self.zoom);
        if (0..2).any(|i| (from[i] + self.pan[i]).abs() > field[i] * 0.36) {
            self.set([-from[0], -from[1]], self.zoom);
            self.glide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(c: &Camera, p: [f32; 2]) -> [f32; 2] {
        let f = c.field.get();
        [0, 1].map(|i| f[i] * 0.5 + (p[i] - f[i] * 0.5) * c.zoom + c.pan[i])
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut c = Camera::new();
        let at = [620.0, 140.0];
        for factor in [1.2, 1.5, 1.3, 0.8] {
            c.zoom(factor, Some(at));
            let now = drawn(&c, at);
            assert!((now[0] - at[0]).abs() < 0.01 && (now[1] - at[1]).abs() < 0.01);
        }
        assert!(c.close());
        c.reset();
        assert!(!c.moved());
    }

    #[test]
    fn the_field_cannot_be_lost() {
        let mut c = Camera::new();
        c.zoom(100.0, None);
        assert_eq!(c.zoom, NEAREST);
        c.hold();
        c.drag(1e6, -1e6);
        assert_eq!(c.pan, [1600.0, -1200.0]);
        c.zoom(0.0001, None);
        assert_eq!(c.zoom, FARTHEST);
        assert!(c.pan[0] < 240.1 && c.pan[1] > -180.1);
    }

    #[test]
    fn following_only_moves_when_needed() {
        let mut c = Camera::new();
        c.zoom(2.0, None);
        c.follow([420.0, 310.0]);
        assert_eq!(c.pan, [0.0; 2]);
        c.follow([700.0, 300.0]);
        assert_eq!(drawn(&c, [700.0, 300.0]), [400.0, 300.0]);
    }
}
