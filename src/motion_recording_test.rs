//! Optional silent preview. The same UI test input and tessellated artwork
//! drive every frame. No native desktop access and no player connection.
use super::*;
use std::path::Path;

const W: usize = 960;
const HGT: usize = 540;
fn capture(h: &mut H, dir: &Path, n: usize, offset: egui::Vec2, shelf: bool) {
    let Some(canvas) = h.music_preview.as_mut() else {
        panic!("preview raster required")
    };
    let mut ops = h.ctx.tessellate(h.shapes.clone(), 1.);
    for op in &mut ops {
        op.clip_rect = op.clip_rect.translate(offset);
        if let egui::epaint::Primitive::Mesh(mesh) = &mut op.primitive {
            for v in &mut mesh.vertices {
                v.pos += offset;
            }
        }
    }
    canvas.w = W;
    canvas.h = HGT;
    canvas.buf.resize(W * HGT, [0.; 4]);
    for (y, row) in canvas.buf.chunks_exact_mut(W).enumerate() {
        let k = y as f32 / HGT as f32;
        row.fill(if shelf && y >= HGT - 72 {
            [0.103, 0.105, 0.130, 1.]
        } else {
            [0.53 - 0.26 * k, 0.55 - 0.28 * k, 0.62 - 0.29 * k, 1.]
        });
    }
    canvas.draw(&ops, 1.);
    let mut rgba = Vec::with_capacity(W * HGT * 4);
    canvas.to_rgba8(&mut rgba);
    image::save_buffer(
        dir.join(format!("motion-{n:04}.png")),
        &rgba,
        W as u32,
        HGT as u32,
        image::ColorType::Rgba8,
    )
    .unwrap();
}

fn ease(step: usize, begin: usize, end: usize) -> f32 {
    let t = (step.saturating_sub(begin) as f32 / (end - begin) as f32).min(1.);
    t * t * (3. - 2. * t)
}

#[test]
fn preview_snap_and_drag_recording() {
    let Some(dir) = std::env::var_os("ISLAND_MOTION_VIDEO") else {
        return;
    };
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Path::new(&dir);
    assert!(dir.is_dir());
    let mut h = player(410);
    shelf_off(&mut h);
    let screen = Bounds {
        left: 0,
        top: 0,
        right: W as i32,
        bottom: HGT as i32,
    };
    for _ in 0..60 {
        island_drag_frame(&mut h, screen, 1., None, None);
    }
    let view = island_drag_frame(&mut h, screen, 1., None, None);
    let grip = h.app.last_island.center() - view.min.to_vec2();
    let parked = egui::pos2(711., 263.);
    let mut centered = 0;
    for n in 0..169 {
        let point = match n {
            12..=54 => Some(grip + (parked - grip) * ease(n, 12, 49)),
            80..=138 => Some(parked + (grip - parked) * ease(n, 80, 128)),
            _ => None,
        };
        let down = match n {
            12 | 80 => Some(true),
            54 | 138 => Some(false),
            _ => None,
        };
        h.media.position = 52. + n as f64 / 60.;
        let view = island_drag_frame(&mut h, screen, 1., point, down);
        if n == 70 {
            assert!(h.app.floating());
        }
        if has_lens(&h) {
            centered += 1;
        }
        capture(&mut h, dir, n, -view.min.to_vec2(), false);
    }
    assert!(centered > 10 && !h.app.floating() && !h.app.dragging_position());
    let mut bar = Bar::new(1., TaskbarSpot::Free(5000));
    let first = bar.frame(None, None);
    let handle = first.panel.center_top() + vec2(0., 2.);
    let mut confirmed = 0;
    let placement = vec2(
        W as f32 * 0.5 - first.home.center().x,
        HGT as f32 - first.viewport.y,
    );
    for n in 0..191 {
        let zoom = 1.13 + 0.49 * ease(n, 16, 68) - 0.62 * ease(n, 82, 142);
        let pointer = handle + vec2(0., first.panel.height() - 186. * zoom);
        let down = match n {
            16 => Some(true),
            148 => Some(false),
            _ => None,
        };
        bar.h.media.position = 52. + (n + 169) as f64 / 60.;
        let f = bar.frame((12..=148).contains(&n).then_some(pointer), down);
        assert_eq!(first.home, f.home);
        assert_eq!(first.origin, f.origin);
        if has_lens(&bar.h) {
            confirmed += 1;
        }
        capture(&mut bar.h, dir, n + 169, placement, true);
    }
    assert!(confirmed > 10);
    assert_eq!(bar.h.app.settings.player.taskbar_card_scale, 100);
    eprintln!("Silent preview, 360 frames at 60 Hz. Lens visible {centered} + {confirmed} frames.");
}
