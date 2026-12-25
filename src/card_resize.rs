//! Resizes the detachable music card only. Taskbar coordinates and the
//! resident bar stay independent of its zoom and of the root viewport size.
use super::{App, Env};
use eframe::egui::{self, CursorIcon, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
pub(super) struct Resize {
    edges: Vec2,
    press: Pos2,
    start: f32,
    width_factor: f32,
    zoom: f32,
    default_latched: bool,
    speed: super::drag_motion::PointerSpeed,
    detent_band: f32,
    base: Vec2,
}

fn handle(area: Rect, at: Pos2) -> Option<Vec2> {
    if !area.contains(at) {
        return None;
    }
    let edges = |inset: f32| {
        let x = if at.x < area.left() + inset {
            -1.
        } else if at.x > area.right() - inset {
            1.
        } else {
            0.
        };
        let y = if at.y < area.top() + inset {
            -1.
        } else if at.y > area.bottom() - inset {
            1.
        } else {
            0.
        };
        Vec2::new(x, y)
    };
    let corner = edges(17.);
    if corner.x != 0. && corner.y != 0. {
        return Some(corner);
    }
    let side = edges(6.);
    (side != Vec2::ZERO).then_some(side)
}
// On a diagonal whose axes disagree, smoothly cancel their contributions.
// Switching the dominant signed axis there would flip the size in one frame.
fn zoom_delta(dx: f32, dy: f32) -> f32 {
    dx.max(dy).max(0.) + dx.min(dy).min(0.)
}
// Soft shoulder around 100%: both its value and slope are continuous.
// Do not trigger a cue when grabbing an already-default card.
fn size_detent(zoom: f32, limit: f32, band: f32) -> f32 {
    if limit < 1. || band <= 0.001 {
        return zoom;
    }
    let offset = zoom - 1.;
    let inner = 0.010_f32.min(band * 0.48);
    1. + offset * super::smoothstep(inner, band, offset.abs())
}
fn cursor(edge: Vec2) -> CursorIcon {
    if edge.x == 0. {
        CursorIcon::ResizeVertical
    } else if edge.y == 0. {
        CursorIcon::ResizeHorizontal
    } else if edge.x * edge.y > 0. {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    }
}

impl App {
    fn flyout_base(&self) -> Vec2 {
        Vec2::new(self.panel_width(), self.expanded_height())
    }
    fn card_limit(&self) -> f32 {
        let size = self.flyout_base();
        let space = self.screen.map_or(Vec2::INFINITY, |r| r.size());
        let below = self.taskbar_lane.map_or(0., |lane| lane.height);
        ((space.x - 24.) / size.x)
            .min((space.y - below - 32.) / size.y)
            .clamp(0.5, 2.)
    }
    pub(super) fn card_zoom(&self) -> f32 {
        if self.taskbar_lane.is_none() || !self.media.is_music() {
            return 1.;
        }
        let saved = self.settings.player.taskbar_card_scale.clamp(80, 200);
        let zoom = self
            .card_resize
            .map(|r| r.zoom)
            .or_else(|| {
                self.card_released
                    .filter(|(pct, _)| *pct == saved)
                    .map(|(_, zoom)| zoom)
            })
            .unwrap_or(saved as f32 / 100.);
        zoom.min(self.card_limit())
    }
    // One stable coordinate system, including the press and release frames.
    // Leave room for the largest card and shadow, even while it is closed.
    // The native host already caps its physical width at the current monitor.
    pub(super) fn card_canvas_width(&self) -> f32 {
        let widest = super::music_player::SINGLE_W.max(super::PW);
        ((widest * 2. + 40.) / 64.).ceil() * 64.
    }

    pub(super) fn resize_card(
        &mut self,
        ctx: &egui::Context,
        env: &Env,
        area: Rect,
        home: Option<Rect>,
    ) -> (bool, Option<CursorIcon>) {
        let (press, down, release, esc, at) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.key_pressed(egui::Key::Escape),
                i.pointer.interact_pos(),
            )
        });
        if !self.music_flyout_visible() {
            self.card_released = None;
        }
        let cancel = !self.open
            || home.is_none()
            || !self.media.is_music()
            || self.position_drag.is_some()
            || env.fullscreen_hidden
            || env.screen_locked
            || env.cancel_position_drag
            || esc;
        if cancel {
            self.clear_size_pulse();
            return (self.card_resize.take().is_some(), None);
        }
        let spot = env.cursor.or(at);
        // Never measure an absolute drag from moving window-local coordinates.
        let position = env
            .desktop_cursor
            .map(|(x, y)| Pos2::new(x as f32, y as f32) / ctx.pixels_per_point())
            .or(spot);
        let hovered = spot.and_then(|p| handle(area, p));
        if press && self.card_resize.is_none() {
            if let (Some(edges), Some(press), Some(home)) = (hovered, position, home) {
                let base = self.flyout_base();
                let start = area.width() / base.x;
                self.card_resize = Some(Resize {
                    edges,
                    press,
                    start,
                    base,
                    zoom: start,
                    default_latched: (start - 1.).abs() < 0.0001,
                    speed: super::drag_motion::PointerSpeed::new(press, self.t),
                    detent_band: (start - 1.).abs().min(0.034),
                    width_factor: if (area.center().x - home.center().x).abs() < 1.5 {
                        2.
                    } else {
                        1.
                    },
                });
            }
        }
        let Some(mut drag) = self.card_resize else {
            return (false, hovered.map(cursor));
        };
        if drag.base != self.flyout_base() {
            self.card_resize = None;
            self.clear_size_pulse();
            return (true, None);
        }
        if let Some(p) = position {
            let delta = p - drag.press;
            // A corner follows the dominant direction, including a pure
            // upward pull when the outer edge is already against the screen.
            let dx = delta.x * drag.edges.x * drag.width_factor / drag.base.x;
            let dy = delta.y * drag.edges.y / drag.base.y;
            let limit = self.card_limit();
            let delta = zoom_delta(dx, dy);
            let raw = (drag.start + delta).clamp(0.80_f32.min(limit), limit);
            let fast = drag.speed.sample(p, self.t, 1.);
            if (raw - 1.).abs() >= 0.034 {
                drag.detent_band = 0.034;
            }
            drag.zoom = if fast || delta.abs() < 1e-6 {
                raw
            } else {
                size_detent(raw, limit, drag.detent_band)
            };
            if fast {
                self.clear_size_pulse();
            } else if limit >= 1. && (drag.zoom - 1.).abs() < 1e-6 && !drag.default_latched {
                drag.default_latched = true;
                self.acknowledge(super::snap_feedback::Target::Card);
            } else if (raw - 1.).abs() > 0.026 {
                drag.default_latched = false;
            }
        }
        self.leave_since = None;
        if release || !env.primary_down.unwrap_or(down) {
            self.card_resize = None;
            // Quantise only the persisted preference. Keep the precise visible
            // size until the card closes, including a second drag or Escape.
            if (drag.zoom - drag.start).abs() > 1e-5 {
                let percent = (drag.zoom * 100.).round().clamp(80., 200.) as u32;
                self.card_released = Some((percent, drag.zoom));
                if self.settings.player.taskbar_card_scale != percent {
                    self.settings.player.taskbar_card_scale = percent;
                    self.settings.save();
                }
            }
        } else {
            self.card_resize = Some(drag);
        }
        ctx.request_repaint();
        (true, Some(cursor(drag.edges)))
    }
}

#[test]
fn taskbar_corner_drag_has_no_jump_between_directions() {
    assert_eq!(zoom_delta(0.5, 0.5), 0.5);
    assert_eq!(zoom_delta(-0.2, -0.5), -0.5);
    assert_eq!(zoom_delta(0., 0.5), 0.5);
    for y in [-0.4, -0.1, 0., 0.1, 0.4] {
        for n in -200..200 {
            let x = n as f32 / 400.;
            assert!((zoom_delta(x, y) - zoom_delta(x + 0.0025, y)).abs() < 0.00251);
        }
    }
}

#[test]
fn size_detent_is_continuous_when_grabbed_at_99_or_101_percent() {
    for sign in [-1., 1.] {
        let start = 1. + sign * 0.01;
        assert!((size_detent(start, 2., 0.01) - start).abs() < 0.0001);
        assert_eq!(size_detent(1. + sign * 0.003, 2., 0.01), 1.);
        let near = 1. + sign * 0.03;
        assert_eq!(size_detent(near, 2., 0.), near);
    }
    assert_eq!(size_detent(0.995, 0.995, 0.034), 0.995);
}
