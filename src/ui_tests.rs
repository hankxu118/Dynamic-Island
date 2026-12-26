use crate::app::{App, Env, Options, PW, WIN_H, WIN_W};
#[path = "music_island_tests.rs"]
mod music_island;
#[path = "settings_redesign_ui_tests.rs"]
mod settings_redesign;
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::sync::Mutex;

pub(crate) static ENV_LOCK: Mutex<()> = Mutex::new(());
struct H {
    music_preview: Option<crate::preview_raster::Raster>,
    ctx: egui::Context,
    app: App,
    t: f64,
    cursor_icon: egui::CursorIcon,
    cursor: Option<Pos2>,
    cmds: Vec<crate::app::Cmd>,
    region: Rect,
    rendered_bounds: Rect,
    font_pixels: usize,
    hit: Rect,
    secondary_hit: Option<Rect>,
    shapes: Vec<egui::epaint::ClippedShape>,
    media: crate::smtc::NowPlaying,
    screen_locked: bool,
    fullscreen: bool,
    fullscreen_game: bool,
    opaque_surface: bool,
}

impl H {
    fn new() -> Self {
        Self::with_data(None)
    }
    /// `seed` 里的文件先复制进测试数据目录，用来按某份真实设置复现画面。
    fn with_data(seed: Option<&std::path::Path>) -> Self {
        let dir = std::env::temp_dir().join(format!("dynamic-island-test-{}-{}", std::process::id(), rand_id()));
        if let Some(seed) = seed {
            std::fs::create_dir_all(&dir).unwrap();
            for entry in std::fs::read_dir(seed).unwrap().flatten() {
                if entry.path().is_file() {
                    std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
                }
            }
        }
        std::env::set_var("DYNAMIC_ISLAND_DATA_DIR", &dir);
        let ctx = egui::Context::default();
        let app = App::new(&ctx, Options { fetch_lyrics: false });
        Self {
            music_preview: None,
            ctx,
            app,
            t: 0.0,
            cursor_icon: Default::default(),
            cursor: None,
            cmds: vec![],
            region: Rect::NOTHING,
            rendered_bounds: Rect::NOTHING,
            font_pixels: 0,
            hit: Rect::NOTHING,
            secondary_hit: None,
            shapes: vec![],
            media: Default::default(),
            screen_locked: false,
            fullscreen: false,
            fullscreen_game: false,
            opaque_surface: false,
        }
    }
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.frame_at_refresh(events, 60.0);
    }
    fn frame_at_refresh(&mut self, events: Vec<egui::Event>, hz: f64) -> std::time::Duration {
        self.frame_at_clock(events, hz, "09:41:00")
    }
    fn frame_at_clock(&mut self, events: Vec<egui::Event>, hz: f64, clock: &str) -> std::time::Duration {
        self.t += 1.0 / hz;
        let canvas = self.window();
        let raw = egui::RawInput {
            screen_rect: Some(canvas),
            time: Some(self.t),
            predicted_dt: (1.0 / hz) as f32,
            events,
            focused: true,
            ..Default::default()
        };
        let monitor = crate::display_layout::Bounds {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let activity = crate::display_layout::Fullscreen {
            monitor,
            game: self.fullscreen_game,
        };
        let (hidden, _) = self
            .app
            .update_fullscreen(self.fullscreen.then_some(activity), Some(monitor));
        let env = Env {
            t: self.t,
            interaction_interval: std::time::Duration::from_secs_f64(1.0 / hz),
            clock: clock.into(),
            cursor: self.cursor,
            media: self.media.clone(),
            screen_locked: self.screen_locked,
            fullscreen_hidden: hidden && !self.app.touch_revealed(),
            opaque_surface: self.opaque_surface,
            ..Default::default()
        };
        let cmds = &mut self.cmds;
        let region = &mut self.region;
        let hit = &mut self.hit;
        let secondary_hit = &mut self.secondary_hit;
        let app = &mut self.app;
        let mut repaint_after = std::time::Duration::ZERO;
        let output = self.ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    let win = canvas;
                    let frame = app.frame(ui, win, &env);
                    *region = frame.region;
                    *hit = frame.hit;
                    *secondary_hit = frame.resident_hit;
                    cmds.extend(frame.cmds);
                    repaint_after = frame.repaint_after;
                });
        });
        self.cursor_icon = output.platform_output.cursor_icon;
        if let Some(raster) = &mut self.music_preview {
            raster.w = canvas.width().ceil() as usize;
            raster.h = canvas.height().ceil() as usize;
            raster.buf.resize(raster.w * raster.h, [0.; 4]);
            raster.update_textures(&output.textures_delta);
        }
        self.shapes = output.shapes;
        repaint_after
    }
    fn hover(&mut self, p: Pos2, secs: f64) {
        self.cursor = Some(p);
        let n = (secs * 60.0) as usize;
        for _ in 0..n {
            self.frame(vec![egui::Event::PointerMoved(p)]);
        }
    }
    fn click(&mut self, p: Pos2) {
        self.cursor = Some(p);
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.frame(vec![egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        self.frame(vec![egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);
    }
    fn window(&self) -> Rect {
        let width = self.app.requested_horizontal_width();
        Rect::from_min_size(Pos2::ZERO, Vec2::new(width, WIN_H))
    }
}

fn rand_id() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}
fn island_drag_frame(
    h: &mut H,
    bounds: crate::display_layout::Bounds,
    ppp: f32,
    pointer: Option<Pos2>,
    pressed: Option<bool>,
) -> Rect {
    island_drag_input(h, bounds, ppp, pointer, pressed.zip(pointer))
}

fn island_drag_input(
    h: &mut H,
    bounds: crate::display_layout::Bounds,
    ppp: f32,
    pointer: Option<Pos2>,
    button: Option<(bool, Pos2)>,
) -> Rect {
    use crate::{display_layout, side_dock};
    let dock = h.app.settings.dock;
    let wanted = (h.app.requested_horizontal_width()/64.).ceil()*64.;
    let canvas = h.app.canvas(wanted.min(((bounds.right-bounds.left) as f32/ppp).max(WIN_W)));
    let (width, height) = if dock.is_side() {
        canvas.side
    } else {
        (canvas.width, canvas.height)
    };
    let offset = h.app.placement_offset();
    let physical = pointer.map(|p| (bounds.left + (p.x * ppp).round() as i32,
        bounds.top + (p.y * ppp).round() as i32));
    let (x, y) = if let Some((x,y)) = h.app.floating_center(bounds,ppp,physical) {
        Some((x - (width*ppp*0.5).round() as i32, y - (height*ppp*0.5).round() as i32))
    } else if let Some((center, height)) = h.app.taskbar_placement() {
        Some((
            center - (width * ppp / 2.0).round() as i32,
            bounds.bottom - (height * ppp).round() as i32,
        ))
    } else if dock.is_side() {
        display_layout::side_origin(
            bounds,
            dock,
            (width, height),
            side_dock::SIDE_HALF_EXTENT,
            ppp,
            offset,
        )
    } else {
        display_layout::canvas_origin(bounds, dock, ppp, offset, &canvas)
    }
    .unwrap();
    let screen = Rect::from_min_max(
        Pos2::new((bounds.left - x) as f32 / ppp, (bounds.top - y) as f32 / ppp),
        Pos2::new((bounds.right - x) as f32 / ppp, (bounds.bottom - y) as f32 / ppp),
    );
    let cursor = pointer.map(|p| p + screen.min.to_vec2());
    let mut events = Vec::new();
    if let Some((pressed, p)) = button {
        let pos = p + screen.min.to_vec2();
        events.push(egui::Event::PointerMoved(pos));
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    if let Some(pos) = cursor.filter(|_| button.map(|(_, p)| p) != pointer) {
        events.push(egui::Event::PointerMoved(pos));
    }
    h.t += 1.0 / 60.0;
    let env = Env {
        t: h.t,
        clock: "09:41:00".into(),
        cursor,
        desktop_cursor: pointer.map(|p| {
            (
                bounds.left + (p.x * ppp).round() as i32,
                bounds.top + (p.y * ppp).round() as i32,
            )
        }),
        media: h.media.clone(),
        screen: Some(screen),
        ..Default::default()
    };
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
        time: Some(h.t),
        events,
        focused: true,
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(ppp),
                ..Default::default()
            },
        ))
        .collect(),
        ..Default::default()
    };
    let output = h.ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                let out = h.app.frame(
                    ui,
                    Rect::from_min_size(ui.max_rect().min, Vec2::new(width, height)),
                    &env,
                );
                h.region = out.region;
                h.hit = out.hit;
                h.secondary_hit = out.resident_hit;
                h.rendered_bounds = ctx.paint_bounds().union(out.hit)
                    .union(out.resident_hit.unwrap_or(Rect::NOTHING));
                h.cmds.extend(out.cmds);
            });
    });
    h.cursor_icon = output.platform_output.cursor_icon;
    h.font_pixels = output.textures_delta.set.iter().filter(|(id,_)| *id == egui::TextureId::default())
        .map(|(_,part)|part.image.size().iter().product::<usize>()).sum();
    if let Some(raster) = &mut h.music_preview {
        raster.w = width.ceil() as usize;
        raster.h = height.ceil() as usize;
        raster.buf.resize(raster.w * raster.h, [0.; 4]);
        raster.update_textures(&output.textures_delta);
    }
    h.shapes = output.shapes;
    screen
}
fn taskbar_test_slot(left: i32, right: i32, anchor_right: bool) -> crate::taskbar_lane::Slot {
    crate::taskbar_lane::Slot {
        window: 1,
        bar: crate::display_layout::Bounds {
            left: 0,
            top: 1140,
            right: 1920,
            bottom: 1200,
        },
        left,
        right,
        anchor_right,
        light: false,
        split: 960,
    }
}
fn touch_event(id: u64, phase: egui::TouchPhase, pos: Pos2) -> egui::Event {
    egui::Event::Touch {
        device_id: egui::TouchDeviceId(9),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    }
}

/// 模拟 main.rs 的 `raw_input_hook`：触摸事件先过触控层，再把光标位置和手势交给 App。
fn touch_tick(h: &mut H, events: Vec<egui::Event>) {
    if let Some(gestures) = crate::touch::observe_events(&events) {
        h.app.touch_hold();
        for gesture in gestures {
            h.app.touch_gesture(gesture);
        }
    }
    h.cursor = crate::touch::cursor_point().map(|(x, y)| Pos2::new(x, y));
    h.frame(events);
}

fn touch_tap(h: &mut H, id: u64, pos: Pos2) {
    touch_tick(h, vec![touch_event(id, egui::TouchPhase::Start, pos)]);
    touch_tick(h, vec![touch_event(id, egui::TouchPhase::End, pos)]);
}
