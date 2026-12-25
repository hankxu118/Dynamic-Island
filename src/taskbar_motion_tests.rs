//! Record every frame, including the old frame still on screen while the
//! native host is being positioned. A fixed hit box after release is insufficient.
use super::*;
use crate::model::TaskbarSpot;
use egui::vec2;

#[derive(Debug, Clone, Copy)]
struct Frame {
    origin: Pos2,
    viewport: egui::Vec2,
    home: Rect,
    mini: Rect,
    panel: Rect,
}

struct Bar {
    h: H,
    slot: crate::taskbar_lane::Slot,
    screen: Bounds,
    dpi: f32,
}
impl Bar {
    fn new(dpi: f32, spot: TaskbarSpot) -> Self {
        let mut h = player(710);
        h.app.settings.player.taskbar_card_scale = 113;
        h.app.settings.player.bar_width = 300;
        h.app.settings.player.position_locked = false;
        h.app.settings.taskbar_spot = spot;
        h.app.settings.taskbar_pill = true;
        let right = spot == TaskbarSpot::Tray;
        let screen = Bounds {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1600,
        };
        let slot = crate::taskbar_lane::Slot {
            window: 1,
            bar: Bounds {
                top: 1528,
                ..screen
            },
            left: if right { 1650 } else { 18 },
            right: if right {
                2542
            } else if spot.fraction().is_some() {
                2500
            } else {
                720
            },
            anchor_right: right,
            light: false,
            split: 1280,
        };
        let mut bar = Self {
            h,
            slot,
            screen,
            dpi,
        };
        bar.h.app.hold_open = true;
        for _ in 0..58 {
            bar.frame(None, None);
        }
        bar
    }
    fn frame(&mut self, point: Option<Pos2>, down: Option<bool>) -> Frame {
        let h = &mut self.h;
        h.app.set_taskbar_slot(Some(self.slot));
        h.app.update_taskbar_lane(Some(self.screen), self.dpi);
        let screen = island_drag_frame(h, self.screen, self.dpi, point, down);
        let local_to_screen = -screen.min.to_vec2();
        let origin = Pos2::ZERO + local_to_screen;
        let viewport = h.ctx.screen_rect().size();
        let home = h.secondary_hit.unwrap_or(h.hit);
        let key = (
            "island-home-hold",
            &h.media.source,
            &h.media.title,
            &h.media.album,
        );
        let mini = h
            .ctx
            .read_response(egui::Id::new(("card", true, key)))
            .map_or(Rect::NOTHING, |r| r.interact_rect);
        Frame {
            origin,
            viewport,
            home,
            mini,
            panel: h.hit.translate(local_to_screen),
        }
    }
}
#[test]
fn stable_taskbar_host_every_frame_of_resize_open_and_close() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (scale, spot) in [
        (1.425, TaskbarSpot::Left),
        (1.25, TaskbarSpot::Tray),
        (1., TaskbarSpot::Free(5000)),
        (1.5, TaskbarSpot::Free(9700)),
        (2.5, TaskbarSpot::Left),
    ] {
        let mut b = Bar::new(scale, spot);
        let first = b.frame(None, None);
        let edge = if first.panel.center().x < 1280. / scale {
            first.panel.right_top() + vec2(-12., 12.)
        } else {
            first.panel.left_top() + vec2(12., 12.)
        };
        let mut log = vec![
            first,
            b.frame(Some(edge), None),
            b.frame(Some(edge), Some(true)),
        ];
        assert!(b.h.app.needs_drag_input() && !b.h.app.dragging_position());
        for n in (0..=32).chain((0..=43).rev()) {
            let p = edge + vec2(0., 54. - n as f32 * 5.);
            log.push(b.frame(Some(p), None));
        }
        log.push(b.frame(Some(edge + vec2(0., 54.)), Some(false)));
        for _ in 0..6 {
            log.push(b.frame(None, None));
        }
        let moved = log
            .iter()
            .filter(|r| r.origin != first.origin || r.viewport != first.viewport)
            .count();
        let shifts: Vec<_> = log
            .windows(2)
            .map(|f| (f[0].origin.distance(f[1].origin) * scale).round() as i32)
            .collect();
        let changes = shifts.iter().filter(|&&d| d > 0).count();
        let peak = *shifts.iter().max().unwrap();
        eprintln!("dpi={scale} spot={spot:?} frames={} displaced={moved} owner_moves={changes} peak_shift_px={peak}",log.len());
        assert_eq!(
            moved, 0,
            "native origin or size changed under the last presented capsule"
        );
        for f in log {
            assert_eq!(f.home, first.home);
            assert!(f.mini.is_positive());
            assert_eq!(f.mini, first.mini);
            assert!(
                f.panel.left() >= -0.5 && f.panel.right() <= 2560. / scale + 0.5,
                "{f:?}"
            );
            assert!((f.panel.bottom() - first.panel.bottom()).abs() < 0.01);
        }
        assert!(b.h.cmds.is_empty());
        b.h.app.hold_open = false;
        for _ in 0..70 {
            let f = b.frame(None, None);
            assert_eq!(f.origin, first.origin);
            assert_eq!(f.viewport, first.viewport);
            if b.h.app.open || b.h.app.taskbar_lift.pos <= 0.002 {
                assert_eq!(f.home, first.home);
            }
        }
        assert!(!b.h.app.open);
        let poster = first.home.center() + first.origin.to_vec2();
        b.h.app.settings.expand_on_click = false;
        for _ in 0..66 {
            let f = b.frame(Some(poster), None);
            assert_eq!(f.origin, first.origin);
            assert_eq!(f.viewport, first.viewport);
            assert_eq!(f.home, first.home);
        }
        assert!(b.h.app.open);
    }
}
#[test]
fn continuous_taskbar_resize_follows_single_physical_pixels() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut b = Bar::new(1.425, TaskbarSpot::Left);
    let start = b.frame(None, None);
    let edge = start.panel.right_center() - vec2(3., 0.);
    b.frame(Some(edge), None);
    let press = b.frame(Some(edge), Some(true));
    let mut widths = vec![];
    for x in 0..=38 {
        let f = b.frame(Some(edge + vec2(x as f32 / b.dpi, 0.)), None);
        widths.push((f.panel.width() - press.panel.width()) * b.dpi);
    }
    let diffs: Vec<_> = widths.windows(2).map(|w| w[1] - w[0]).collect();
    eprintln!(
        "motion samples={} stalled={} max_step_px={:.3}",
        diffs.len(),
        diffs.iter().filter(|d| d.abs() < 0.1).count(),
        diffs.iter().copied().fold(0., f32::max)
    );
    assert!(diffs.iter().all(|d| (d - 1.).abs() < 0.02), "{widths:?}");
    assert_eq!(b.h.app.settings.player.taskbar_card_scale, 113);
    let end = edge + vec2(38. / b.dpi, 0.);
    let last = b.frame(Some(end), None);
    assert!(((last.panel.width() - press.panel.width()) * b.dpi - 38.).abs() < 0.02);
    for button in [Some(false), None, None, Some(true), None, Some(false), None] {
        let settled = b.frame(Some(end), button);
        assert!((settled.panel.width() - last.panel.width()).abs() < 0.01);
        assert_eq!(settled.mini, press.mini);
        assert_eq!(b.h.app.settings.player.taskbar_card_scale, 118);
    }
}

#[cfg(windows)]
#[test]
fn taskbar_readback_matches_painted_bounds_instead_of_the_full_host() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for spot in [
        TaskbarSpot::Left,
        TaskbarSpot::Free(5000),
        TaskbarSpot::Tray,
    ] {
        let mut bar = Bar::new(1.425, spot);
        for open in [true, false] {
            bar.h.app.hold_open = open;
            for _ in 0..66 {
                bar.frame(None, None);
            }
            let frame = bar.frame(None, None);
            assert_eq!(bar.h.app.open, open);
            let d = bar.dpi;
            let size = [
                (frame.viewport.x * d).round() as u32,
                (frame.viewport.y * d).round() as u32,
            ];
            let region = crate::layered::readback_region(size, bar.h.rendered_bounds, d)
                .expect("a 113% flyout or a closed pill fits in a subregion");
            let read = region.size[0] * region.size[1];
            let full = size[0] * size[1];
            eprintln!(
                "{spot:?} open={open} pixels={read}/{full} fraction={:.3}",
                read as f32 / full as f32
            );
            assert!(if open {
                read * 4 < full * 3
            } else {
                read * 4 < full
            });
            let within = Rect::from_min_size(
                egui::pos2(region.origin[0] as f32 / d, region.origin[1] as f32 / d),
                vec2(region.size[0] as f32 / d, region.size[1] as f32 / d),
            )
            .expand(1.);
            assert!(within.contains_rect(frame.home));
            assert!(within.contains_rect(bar.h.hit));
        }
    }
}

fn has_lens(h: &H) -> bool {
    h.shapes.iter().any(|s| {
        matches!(&s.shape,egui::Shape::Mesh(m)
      if (m.vertices.len()==36*7 || (70*7..=72*7).contains(&m.vertices.len()))
         && m.indices.len() > 1200 && m.vertices.chunks_exact(7).all(|v|v[6].color.a()==0))
    })
}

#[test]
fn four_screen_midpoints_confirm_once_silently_and_fade() {
    use crate::model::{Dock, IslandShape};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (dock, shape) in [
        (Dock::Top, IslandShape::Pill),
        (Dock::Bottom, IslandShape::Pill),
        (Dock::Left, IslandShape::Pill),
        (Dock::Right, IslandShape::Pill),
        (Dock::Right, IslandShape::Notch),
    ] {
        let mut h = player(410);
        h.app.set_taskbar_slot(None);
        h.app.update_taskbar_lane(None, 1.);
        h.app.settings.taskbar = false;
        h.app.settings.dock = dock;
        h.app.settings.island_shape = shape;
        h.app.settings.island_offset = 32;
        h.app.settings.player.position_locked = false;
        let bounds = Bounds {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let step = |h: &mut H, p, b| island_drag_frame(h, bounds, 1., p, b);
        for _ in 0..68 {
            step(&mut h, None, None);
        }
        let screen = step(&mut h, None, None);
        let grip = h.app.last_island.center() - screen.min.to_vec2();
        let dest = if dock.is_side() {
            egui::pos2(grip.x, 540.)
        } else {
            egui::pos2(960., grip.y)
        };
        step(&mut h, Some(grip), Some(true));
        step(&mut h, Some(grip + (dest - grip) * 0.2), None);
        assert!(h.app.dragging_position(), "{dock:?} {grip:?} {dest:?}");
        assert!(!has_lens(&h));
        let mut lit = vec![];
        let mut final_body = Rect::NOTHING;
        for n in 0..60 {
            let view = step(&mut h, Some(dest), None);
            assert_eq!(h.app.settings.dock, dock);
            assert_eq!(h.app.settings.island_offset, 0);
            assert!(shape_text(&h, "居中").is_none() && shape_text(&h, "默认大小").is_none());
            if has_lens(&h) {
                lit.push(n);
            }
            if n == 15 {
                assert!(
                    has_lens(&h),
                    "{dock:?}, movement={} {:?}",
                    h.app.placement_offset(),
                    lit
                );
                let out = h.rendered_bounds;
                preview_rect(&mut h, &format!("center-{dock:?}-{shape:?}.png"), out, None);
            }
            if n > 42 {
                final_body = h.app.last_island;
                let d = if dock.is_side() {
                    final_body.center().y - view.center().y
                } else {
                    final_body.center().x - view.center().x
                };
                assert!(d.abs() < 1.51, "{dock:?} {d}");
            }
        }
        eprintln!("{dock:?} {shape:?} cue frames={lit:?}");
        assert!(lit.len() > 5 && lit.windows(2).all(|f| f[1] == f[0] + 1));
        assert!(lit.last().copied().unwrap() < 38);
        assert!(!has_lens(&h));
        assert!(final_body.is_positive());
        step(&mut h, Some(dest), Some(false));
        assert!(!h.app.dragging_position());
        assert!(!has_lens(&h));
        assert!(h.cmds.is_empty());
    }
}

#[test]
fn taskbar_default_size_snaps_from_both_sides_without_moving_capsule() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (pct, spot) in [
        (113, TaskbarSpot::Left),
        (87, TaskbarSpot::Tray),
        (136, TaskbarSpot::Free(5000)),
    ] {
        let mut bar = Bar::new(1., spot);
        bar.h.app.settings.player.taskbar_card_scale = pct;
        let f = bar.frame(None, None);
        let edge = f.panel.center_top() + vec2(0., 2.);
        bar.frame(Some(edge), Some(true));
        assert!(!has_lens(&bar.h));
        let dest = edge + vec2(0., f.panel.height() - 186.);
        for n in 0..20 {
            bar.frame(Some(edge + (dest - edge) * (n as f32 / 20.)), None);
        }
        let mut count = 0;
        for n in 0..49 {
            let next = bar.frame(Some(dest), if n == 8 { Some(false) } else { None });
            assert_eq!(f.home, next.home);
            assert_eq!(f.origin, next.origin);
            assert_eq!(f.mini, next.mini);
            assert!(
                (next.panel.width() - 512.).abs() < 0.02,
                "{pct} {:?}",
                next.panel
            );
            assert!(
                shape_text(&bar.h, "100%").is_none() && shape_text(&bar.h, "默认大小").is_none()
            );
            if has_lens(&bar.h) {
                count += 1;
            }
            let clip = bar.h.hit.union(bar.h.secondary_hit.unwrap());
            let y = bar.h.ctx.screen_rect().bottom() - 72.;
            if n == 11 {
                assert!(has_lens(&bar.h));
                preview_rect(&mut bar.h, &format!("size-{pct}.png"), clip, Some(y));
            }
        }
        assert!((15..=36).contains(&count), "pulse frames {count}");
        assert!(!has_lens(&bar.h));
        assert_eq!(bar.h.app.settings.player.taskbar_card_scale, 100);
        assert!(bar.h.cmds.is_empty());
        let middle = bar.frame(None, None).panel.center_top() + vec2(0., 2.);
        bar.frame(Some(middle), Some(true));
        for _ in 0..8 {
            bar.frame(Some(middle), None);
            assert!(!has_lens(&bar.h));
        }
        let past = bar.frame(Some(middle - vec2(0., 20.)), Some(false));
        assert!(past.panel.width() > 555.);
        assert!(!has_lens(&bar.h));
    }
}

fn shelf_off(h: &mut H) {
    h.app.set_taskbar_slot(None);
    h.app.set_taskbar_drop(None);
    h.app.update_taskbar_lane(None, 1.);
    h.app.settings.taskbar = false;
    h.app.settings.dock = crate::model::Dock::Top;
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    h.app.settings.island_offset = 0;
    h.app.settings.player.position_locked = false;
}
#[test]
fn free_drag_tracks_off_center_grip_and_survives_restart_and_a_smaller_display() {
    use crate::model::{Dock, Settings};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for dpi in [1., 1.425, 2.] {
        let mut h = player(410);
        shelf_off(&mut h);
        let bounds = Bounds {
            left: -2560,
            top: 0,
            right: 0,
            bottom: 1600,
        };
        let tick = |h: &mut H, p, b| island_drag_frame(h, bounds, dpi, p, b);
        for _ in 0..58 {
            tick(&mut h, None, None);
        }
        let start = tick(&mut h, None, None);
        let grip = vec2(-102., 0.);
        let pick = h.app.last_island.center() - start.min.to_vec2() + grip;
        tick(&mut h, Some(pick), Some(true));
        let dest = Pos2::new(1540. / dpi, 880. / dpi) + grip;
        let mut err = 0.0_f32;
        for n in 1..=38 {
            let p = pick + (dest - pick) * (n as f32 / 38.);
            let view = tick(&mut h, Some(p), None);
            if n > 6 {
                assert!(h.app.floating(), "{n} {p:?}");
                let anchor = h.app.last_island.center() - view.min.to_vec2();
                err = err.max((anchor + grip - p).length() * dpi);
                assert!(!has_lens(&h));
            }
        }
        eprintln!("floating @ {dpi}: peak follow error {err:.3} px");
        assert!(err < 1.7);
        tick(&mut h, Some(dest), Some(false));
        for _ in 0..42 {
            tick(&mut h, None, None);
        }
        assert!(!h.app.dragging_position() && h.app.floating());
        let view = tick(&mut h, None, None);
        let parked = h.app.last_island.center() - view.min.to_vec2();
        assert!(parked.distance(dest - grip) * dpi < 1.7);
        assert!(h.cmds.is_empty());
        let saved = Settings::load();
        assert_eq!(
            saved.player.floating_position,
            h.app.settings.player.floating_position
        );
        assert!(saved.player.floating_position.is_some());
        let mut after = H::new();
        after.app.settings = saved;
        let smaller = Bounds {
            left: 120,
            top: -900,
            right: 1400,
            bottom: 0,
        };
        let (x, y) = after.app.floating_center(smaller, 1.5, None).unwrap();
        assert!((x - 890).abs() < 2 && (y + 405).abs() < 2);
        let mid = Pos2::new(1280. / dpi, 8.);
        tick(&mut h, Some(parked), Some(true));
        tick(&mut h, Some(mid), None);
        assert!(
            h.app.floating() && !has_lens(&h),
            "a quick pass must not stick"
        );
        for _ in 0..12 {
            tick(&mut h, Some(mid), None);
        }
        assert!(!h.app.floating() && h.app.settings.dock == Dock::Top);
        assert_eq!(h.app.settings.island_offset, 0);
        assert!(has_lens(&h));
        tick(&mut h, Some(mid), Some(false));
    }
}

#[test]
fn fast_drag_passes_all_edges_and_card_default_without_a_pulse() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = player(410);
    shelf_off(&mut h);
    h.app.settings.player.floating_position = Some([5000, 5000]);
    let bounds = Bounds {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let tick = |h: &mut H, p, b| island_drag_frame(h, bounds, 1., p, b);
    for _ in 0..60 {
        tick(&mut h, None, None);
    }
    tick(&mut h, Some(egui::pos2(960., 540.)), Some(true));
    for (x, y) in [
        (590., 230.),
        (960., 4.),
        (3., 540.),
        (960., 1079.),
        (1918., 540.),
        (800., 570.),
    ] {
        tick(&mut h, Some(egui::pos2(x, y)), None);
        assert!(h.app.dragging_position() && h.app.floating());
        assert!(!has_lens(&h));
    }
    tick(&mut h, Some(egui::pos2(800., 570.)), Some(false));
    assert!(h.app.floating());
    let mut b = Bar::new(1., TaskbarSpot::Left);
    let start = b.frame(None, None);
    let edge = start.panel.right_center() - vec2(2., 0.);
    b.frame(Some(edge), Some(true));
    let end = edge - vec2(65., 0.);
    let pass = b.frame(Some(end), None);
    assert!((pass.panel.width() - start.panel.width() + 65.).abs() < 0.05);
    assert!(!has_lens(&b.h));
    let next = b.frame(Some(end - vec2(40., 0.)), Some(false));
    assert!(next.panel.width() < 490.);
    assert!(!has_lens(&b.h));
    assert_eq!(next.home, start.home);
}

#[test]
fn floating_card_keeps_contents_in_view_near_every_corner() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = player(410);
    shelf_off(&mut h);
    h.app.settings.expand_on_click = false;
    for (x, y, dpi) in [
        (0, 0, 1.),
        (10000, 0, 1.5),
        (10000, 10000, 1.),
        (0, 10000, 1.5),
        (5000, 5000, 1.),
    ] {
        let bounds = Bounds {
            left: -1700,
            top: 0,
            right: 0,
            bottom: 1120,
        };
        h.app.settings.player.floating_position = Some([x, y]);
        let tick = |h: &mut H, p| island_drag_frame(h, bounds, dpi, p, None);
        for _ in 0..70 {
            tick(&mut h, None);
        }
        let view = tick(&mut h, None);
        let initial = h.hit;
        let grip = initial.center() - view.min.to_vec2();
        assert!(view.contains_rect(initial));
        for _ in 0..60 {
            let view = tick(&mut h, Some(grip));
            assert!(
                view.expand(0.5).contains_rect(h.hit),
                "at {x} {y}: {:?} in {view:?}",
                h.hit
            );
        }
        assert!(h.app.open && h.hit.width() > 500., "{:?}", h.hit);
        assert!(h
            .hit
            .expand(1.)
            .contains_rect(shape_text(&h, "晚风经过的海岸").unwrap()));
        if x == 5000 {
            let clip = h.hit;
            preview_rect(&mut h, "floating-open.png", clip, None);
        }
        for _ in 0..100 {
            tick(&mut h, None);
        }
        assert!(!h.app.open);
        assert!(h.hit.center().distance(initial.center()) < 0.5);
    }
}
#[test]
fn floating_across_portrait_display_cancel_and_unplug_restore_a_reachable_location() {
    use crate::display_layout::Display;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = player(410);
    shelf_off(&mut h);
    let main = Bounds {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let other = Bounds {
        left: -1440,
        top: 0,
        right: 0,
        bottom: 2560,
    };
    let make = |id: &str, bounds: Bounds, primary, dpi| Display {
        id: id.into(),
        label: id.into(),
        bounds,
        work: bounds,
        auto_bottom: 0,
        primary,
        dpi,
        refresh_millihertz: 120000,
    };
    h.app.displays = vec![
        make("main", main, true, 96),
        make("portrait", other, false, 144),
    ];
    h.app.settings.display_id = "main".into();
    h.app.settings.player.floating_position = Some([5000, 5000]);
    let tick = |h: &mut H, p, down| island_drag_frame(h, main, 1., p, down);
    for _ in 0..60 {
        tick(&mut h, None, None);
    }
    let grip = Some(egui::pos2(960., 540.));
    tick(&mut h, grip, Some(true));
    tick(&mut h, Some(egui::pos2(-580., 1510.)), None);
    assert_eq!(h.app.island_display_id(), "portrait");
    assert!(h.app.dragging_position() && h.app.floating());
    h.frame(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert_eq!(h.app.island_display_id(), "main");
    assert!(!h.app.dragging_position());
    assert_eq!(h.app.settings.player.floating_position, Some([5000, 5000]));
    h.frame(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Default::default(),
    }]);
    tick(&mut h, grip, Some(false));
    for _ in 0..30 {
        tick(&mut h, None, None);
    }
    tick(&mut h, grip, Some(true));
    tick(&mut h, Some(egui::pos2(-580., 1510.)), None);
    let portrait_point = Some(egui::pos2(860. / 1.5, 1510. / 1.5));
    for _ in 0..5 {
        island_drag_frame(&mut h, other, 1.5, portrait_point, None);
    }
    island_drag_frame(&mut h, other, 1.5, portrait_point, Some(false));
    assert_eq!(h.app.island_display_id(), "portrait");
    let (x, y) = h.app.floating_center(other, 1.5, None).unwrap();
    assert!((x + 580).abs() < 2 && (y - 1510).abs() < 2);
    h.app.displays.truncate(1);
    let active =
        crate::display_layout::selected(&h.app.displays, h.app.island_display_id()).unwrap();
    assert_eq!(active.bounds, main);
    let (x, y) = h.app.floating_center(main, 1., None).unwrap();
    assert!(x > 170 && x < 1750 && y > 25 && y < 1055);
}
#[test]
fn taskbar_center_pulse_requires_a_real_free_gap() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for clear in [false, true] {
        let mut b = Bar::new(1., TaskbarSpot::Free(2800));
        b.h.app.hold_open = false;
        b.h.app.settings.expand_on_click = true;
        if !clear {
            b.slot.right = 1150;
        }
        b.h.app.set_taskbar_drop(Some(b.slot));
        for _ in 0..65 {
            b.frame(None, None);
        }
        let start = b.frame(None, None);
        let press = start.home.center() + start.origin.to_vec2();
        b.frame(Some(press), Some(true));
        let dest = egui::pos2(1284., press.y);
        b.frame(Some(dest), None);
        assert!(!has_lens(&b.h));
        for _ in 0..14 {
            b.frame(Some(dest), None);
        }
        let f = b.frame(Some(dest), None);
        assert_eq!(has_lens(&b.h), clear);
        assert_eq!((f.home.center().x + f.origin.x - 1280.).abs() < 1., clear);
        b.frame(Some(dest), Some(false));
        assert!(!b.h.app.dragging_position());
    }
}

#[test]
fn taskbar_resize_keeps_text_layout_stable_during_continuous_scaling() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut bar = Bar::new(1., TaskbarSpot::Free(5000));
    let f = bar.frame(None, None);
    let grip = f.panel.right_center() - vec2(2., 0.);
    bar.frame(Some(grip), Some(true));
    let mut dirty = 0;
    let mut pixels = 0;
    let mut sizes = std::collections::HashSet::new();
    for n in 0..85 {
        let cursor = grip + vec2(n as f32 * 2., 0.);
        let step = bar.frame(Some(cursor), None);
        let row = bar
            .h
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(s) if s.galley.text() == "晚风经过的海岸" => Some(s),
                _ => None,
            })
            .expect("visible track");
        assert!(bar
            .h
            .hit
            .expand(1.)
            .contains_rect(row.visual_bounding_rect()));
        assert_eq!(step.home, f.home);
        if n > 1 {
            if bar.h.font_pixels > 0 {
                dirty += 1;
            }
            pixels += bar.h.font_pixels;
            sizes.insert(row.galley.job.sections[0].format.font_id.size.to_bits());
        }
        if n == 42 {
            let clip = bar.h.hit.union(bar.h.secondary_hit.unwrap());
            let y = bar.h.ctx.screen_rect().bottom() - 72.;
            preview_rect(&mut bar.h, "resize-live.png", clip, Some(y));
        }
    }
    eprintln!(
        "drag atlas: sizes={}, transfers={dirty}/83, px={pixels}",
        sizes.len()
    );
    assert!(sizes.len() <= 2);
    assert!(dirty <= 5);
    let end = grip + vec2(168., 0.);
    bar.frame(Some(end), Some(false));
    let f = bar.frame(None, None);
    let clip = bar.h.hit.union(f.home);
    let y = bar.h.ctx.screen_rect().bottom() - 72.;
    preview_rect(&mut bar.h, "resize-settled.png", clip, Some(y));
}

#[path = "motion_recording_test.rs"]
mod motion_recording;
