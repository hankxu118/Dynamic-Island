//! Speed is measured in logical points, independent of render rate and DPI.
//! Release the magnet immediately. Re-arm only after steady slow samples.
use eframe::egui::Pos2;

#[derive(Clone, Copy)]
pub(super) struct PointerSpeed {
    point: Pos2,
    time: f64,
    last_fast: Option<f64>,
}
impl PointerSpeed {
    pub(super) fn new(point: Pos2, time: f64) -> Self {
        Self {
            point,
            time,
            last_fast: None,
        }
    }
    pub(super) fn fast(&self) -> bool {
        self.last_fast.is_some()
    }
    pub(super) fn sample(&mut self, point: Pos2, time: f64, pixels_per_point: f32) -> bool {
        let dt = time - self.time;
        if dt <= 0. {
            return self.fast();
        }
        let distance = point.distance(self.point) / pixels_per_point.max(0.5);
        // Coalesced samples and repeated passes can arrive almost together.
        // Let very small, fast samples accumulate instead of dividing by zero.
        if dt < 0.003 && distance < 4. {
            return self.fast();
        }
        self.point = point;
        self.time = time;
        let speed = distance as f64 / dt.max(0.003);
        if speed >= 960. || self.fast() && speed > 420. {
            self.last_fast = Some(time);
        } else if self.last_fast.is_some_and(|last| time - last >= 0.044) {
            self.last_fast = None;
        }
        self.fast()
    }
}

#[test]
fn velocity_threshold_is_independent_of_dpi_and_refresh() {
    for hz in [60., 90., 120., 144., 165., 240.] {
        for dpi in [1., 1.425, 1.5, 2.5] {
            let mut p = Pos2::new(-1200., 0.);
            let mut now = 0.;
            let mut speed = PointerSpeed::new(p, now);
            for (rate, fast) in [(350., false), (1170., true), (600., true), (230., false)] {
                for _ in 0..(hz * 0.12) as usize {
                    now += 1. / hz;
                    p.x += rate * dpi / hz as f32;
                    speed.sample(p, now, dpi);
                }
                assert_eq!(speed.fast(), fast, "{rate} {dpi} {hz}");
            }
        }
    }
}

use super::{App, PositionDrag};
use crate::{display_layout::Bounds, model::Dock};
use eframe::egui::{Rect, Vec2};

// Store ratios of the current work area, never absolute virtual-desktop pixels.
fn ratio(point: Vec2, size: Vec2) -> [u16; 2] {
    let f = |x: f32, w: f32| ((x / w.max(1.)).clamp(0., 1.) * 10000.).round() as u16;
    [f(point.x, size.x), f(point.y, size.y)]
}

impl App {
    pub fn floating(&self) -> bool {
        self.settings.player.floating_position.is_some()
            && !self.settings.in_taskbar()
            && self.settings.dock == Dock::Top
            && self.settings.island_offset == 0
    }

    // Physical centre. Use the latest pointer sample at window placement time
    // so the host need not wait for the next egui layout pass to catch up.
    pub fn floating_center(
        &self,
        bounds: Bounds,
        ppp: f32,
        cursor: Option<(i32, i32)>,
    ) -> Option<(i32, i32)> {
        if !self.floating() {
            return None;
        }
        let [rx, ry] = self.settings.player.floating_position?;
        let width = (bounds.right - bounds.left).max(1) as f32;
        let height = (bounds.bottom - bounds.top).max(1) as f32;
        let mut point = Vec2::new(rx as f32 * 0.0001 * width, ry as f32 * 0.0001 * height);
        if let (Some(drag), Some((x, y))) = (&self.position_drag, cursor) {
            point = Vec2::new((x - bounds.left) as f32, (y - bounds.top) as f32) - drag.grip * ppp;
        }
        let (w, h) = self.base_size();
        let clamp = |v: f32, span: f32, body: f32| {
            let half = ((body * 0.5 + 5.) * ppp).min(span * 0.5);
            v.max(half).min(span - half).round() as i32
        };
        Some((
            bounds.left + clamp(point.x, width, w),
            bounds.top + clamp(point.y, height, h),
        ))
    }

    // Clamp only the paint near edges. The collapsed centre stays fixed as
    // the player expands, and the native window never chases the spring.
    pub(crate) fn floating_rect(&self, win: Rect, w: f32, h: f32) -> Rect {
        let room = self.screen.map_or(win, |r| r.intersect(win));
        let fit = |v: f32, min: f32, max: f32, length: f32| {
            let margin = ((max - min - length) * 0.5).clamp(0., 6.);
            let half = length * 0.5 + margin;
            if min + half < max - half {
                v.clamp(min + half, max - half)
            } else {
                (min + max) * 0.5
            }
        };
        let center = Pos2::new(
            fit(win.center().x, room.left(), room.right(), w),
            fit(win.center().y, room.top(), room.bottom(), h),
        );
        Rect::from_center_size(center, Vec2::new(w, h))
    }

    pub(super) fn move_freely(&mut self, drag: &PositionDrag, cursor: Vec2, size: Vec2) {
        let changed = !self.floating();
        self.settings.dock = Dock::Top;
        self.settings.island_offset = 0;
        self.settings.taskbar = false;
        self.settings.player.floating_position = Some(ratio(cursor - drag.grip, size));
        self.drag_glide = None;
        self.snap_pulse = None;
        self.center_locked = false;
        self.seam_guide = 0.;
        if changed {
            let (w, h) = self.base_size();
            self.w.snap(w);
            self.h.snap(h);
            self.drag_stretch.snap(0.);
        }
    }
}
