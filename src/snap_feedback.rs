//! A silent one-shot reflection around a snapped shape. The reflection never
//! participates in hit testing, positioning, taskbar sizing or saved state.
use super::{anim, model::Dock, round_rect_points, shape, smoothstep, App};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Edge(Dock),
    Taskbar,
    Card,
}

#[derive(Clone, Copy)]
pub(super) struct Pulse {
    kind: Target,
    start: f64,
}

impl App {
    pub(super) fn acknowledge(&mut self, kind: Target) {
        self.snap_pulse = Some(Pulse {
            kind,
            start: self.t,
        });
    }

    // Suppress the old pulse immediately on cancellation or when moving off
    // the target. A new action cannot animate a different surface by accident.
    pub(super) fn clear_size_pulse(&mut self) {
        if matches!(
            self.snap_pulse,
            Some(Pulse {
                kind: Target::Card,
                ..
            })
        ) {
            self.snap_pulse = None;
        }
    }

    pub(super) fn draw_snap_pulse(
        &mut self,
        painter: &egui::Painter,
        body: Rect,
        radius: f32,
        flare: f32,
        flare_h: f32,
        card: bool,
    ) -> Option<Rect> {
        let pulse = self.snap_pulse?;
        let age = (self.t - pulse.start) as f32;
        let motion =
            crate::bar_layout::animations_enabled() && painter.ctx().style().animation_time > 0.;
        let lifetime = if motion { 0.58 } else { 0.18 };
        let track = match pulse.kind {
            Target::Edge(dock) => {
                !self.settings.in_taskbar()
                    && self.dock() == dock
                    && self.settings.island_offset == 0
                    && !self.open
            }
            Target::Taskbar => self.settings.in_taskbar() && !card && !self.open,
            Target::Card => card && self.open && (self.card_zoom() - 1.).abs() < 0.0001,
        };
        if !track
            || !(0.0..lifetime).contains(&age)
            || self.fullscreen_hidden
            || self.full_player_open()
            || !body.is_positive()
        {
            self.snap_pulse = None;
            return None;
        }
        // Wait for the spring to arrive visually. If the user flies through
        // the magnetic band there is no false confirmation in mid-air.
        let arrival = match pulse.kind {
            Target::Card => 1.,
            Target::Taskbar => self.screen.map_or(0., |r| {
                1. - smoothstep(1., 3., (r.center().x - body.center().x).abs())
            }),
            Target::Edge(_) => 1. - smoothstep(0.003, 0.025, self.placement_offset().abs()),
        };
        let (spread, opacity) = if motion {
            let enter = anim::ease_out_cubic((age / 0.17).clamp(0., 1.));
            let release = smoothstep(0.16, lifetime, age);
            (
                enter * (1. - 0.86 * release),
                smoothstep(0., 0.085, age) * (1. - release),
            )
        } else {
            (0.60, 0.70)
        };
        let strength = arrival * opacity;
        if strength < 0.005 {
            return Some(body);
        }
        let dock = self.dock();
        let inward = match dock {
            Dock::Top => Vec2::Y,
            Dock::Bottom => -Vec2::Y,
            Dock::Left => Vec2::X,
            Dock::Right => -Vec2::X,
        };
        let pill = self.pill() || card;
        let mut path = if pill {
            round_rect_points(body, radius)
        } else {
            shape::outline_docked(body, dock, flare, flare_h, radius)
        };
        // An edge-attached outline is open at the screen seam.
        if pill {
            path.pop();
        }
        let extent = if card {
            12.
        } else {
            (body.width().min(body.height()) * 0.34).clamp(6., 10.5)
        };
        let mesh = lens(&path, pill, inward, extent * spread, strength, card);
        let bounds = mesh.calc_bounds().expand(1.);
        painter.add(egui::Shape::mesh(mesh));
        Some(bounds)
    }
}

// Sample one rounded contour. Each successive strip is a smoothly shaded
// part of the same lens, not a stack of translucent full-size rectangles.
fn lens(
    path: &[Pos2],
    closed: bool,
    inward: Vec2,
    width: f32,
    strength: f32,
    card: bool,
) -> egui::Mesh {
    // Dark immediately beside the island, translucent silver towards the lip.
    const STOPS: [(f32, [u8; 4]); 7] = [
        (0., [3, 4, 6, 214]),
        (0.22, [12, 13, 17, 175]),
        (0.51, [46, 48, 53, 110]),
        (0.72, [156, 159, 166, 59]),
        (0.84, [237, 240, 245, 69]),
        (0.92, [216, 220, 228, 34]),
        (1., [221, 224, 232, 0]),
    ];
    let n = path.len();
    let k = STOPS.len();
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(n * k);
    mesh.reserve_triangles(n * (k - 1) * 2);
    let clockwise = closed || inward == Vec2::Y || inward == -Vec2::X;
    for (i, &point) in path.iter().enumerate() {
        let before = if i == 0 && !closed {
            point
        } else {
            path[(i + n - 1) % n]
        };
        let after = if i + 1 == n && !closed {
            point
        } else {
            path[(i + 1) % n]
        };
        let tangent = ((point - before).normalized() + (after - point).normalized()).normalized();
        let mut normal = Vec2::new(tangent.y, -tangent.x);
        if !clockwise {
            normal = -normal;
        }
        let facing = normal.dot(inward);
        let mut reach = width * (0.82 + 0.18 * facing);
        // Leave a clear, stationary gap between the card and its capsule.
        if card && facing < 0. {
            reach *= 1. + 0.28 * facing;
        }
        // Do not push the open corners across the seam.
        if !closed {
            reach *= smoothstep(0., 7., (point - path[0]).dot(inward));
        }
        for (t, [r, g, b, a]) in STOPS {
            let c = Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * strength) as u8);
            mesh.colored_vertex(point + normal * (reach * t), c);
        }
        if closed || i + 1 < n {
            for j in 0..k - 1 {
                let a = (i * k + j) as u32;
                let b = (((i + 1) % n) * k + j) as u32;
                mesh.add_triangle(a, b, a + 1);
                mesh.add_triangle(a + 1, b, b + 1);
            }
        }
    }
    mesh
}
