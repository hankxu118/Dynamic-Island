//! Native viewport input, scoped to the test egui context. No real player,
//! display switching, global input or OS fullscreen windows.
use super::*;
use std::collections::HashMap;

struct Screen {
    h: H,
    size: [u32; 2],
    hits: HashMap<egui::Id, Rect>,
    scale: f32,
    close: bool,
    opening_count: usize,
}

fn open_view(h: &mut H) {
    let area = cover_area(h);
    let before = h.app.hold_open;
    h.cmds.clear();
    h.click(area.center());
    assert_eq!(h.app.hold_open, !before);
    assert!(!h.app.full_player_open());
    h.click(area.center());
    assert!(h.app.full_player_open());
    assert_eq!(h.app.hold_open, before);
    assert!(h.cmds.is_empty());
}

#[cfg(windows)]
#[test]
fn music_queue_full_screen_opens_in_place_and_escape_returns_to_controls() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut ui=Screen::new([1260,800],1.);
    ui.h.app.media.source="cloudmusic.exe".into();
    ui.h.app.media.song_id=Some(102);
    super::queue_ui::inject(&mut ui.h.app);
    ui.frame(vec![]);
    let epoch=ui.h.app.mode_menu.epoch;
    let p=ui.hits[&egui::Id::new(("card",true,("m-queue",epoch)))].center();
    ui.click(p);
    ui.frame(vec![]);
    assert!(ui.h.app.mode_menu.full());
    ui.snapshot("queue-fullscreen.png");
    ui.key(egui::Key::Escape);
    assert!(!ui.h.app.mode_menu.full() && ui.h.app.full_player_open() && ui.h.cmds.is_empty());
}
impl Screen {
    fn new(size: [u32; 2], scale: f32) -> Self {
        let mut h = player(410);
        h.app.settings.player.album_color = true;
        h.app.settings.player.progress_album_color = true;
        h.app.settings.player.highlight = true;
        h.app.settings.player.bold_lyrics = true;
        h.app.set_lyrics(
            &h.media.title,
            &h.media.artist,
            h.media.duration,
            accent_sample(),
        );
        h.media.position = 55.15;
        expand(&mut h);
        open_view(&mut h);
        h.ctx.set_embed_viewports(false);
        let mut this = Self {
            h,
            size,
            hits: HashMap::new(),
            scale,
            close: false,
            opening_count: 0,
        };
        for _ in 0..3 {
            this.frame(vec![]);
        }
        this
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.h.t += 1. / 60.;
        let t = self.h.t;
        self.h.app.t = t;
        let size = self.size;
        let scale = self.scale;
        let closing = std::mem::take(&mut self.close);
        let epoch = self.h.app.mode_menu.epoch;
        let output = Arc::new(Mutex::new(None));
        let capture = output.clone();
        let hits = Arc::new(Mutex::new(HashMap::new()));
        let targets = hits.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            assert_eq!(
                id,
                egui::ViewportId::from_hash_of("dynamic-island-listening")
            );
            let raw = egui::RawInput {
                time: Some(t),
                viewport_id: id,
                events: events.clone(),
                focused: true,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(size[0] as f32, size[1] as f32),
                )),
                viewports: std::iter::once((
                    id,
                    egui::ViewportInfo {
                        events: if closing {
                            vec![egui::ViewportEvent::Close]
                        } else {
                            vec![]
                        },
                        native_pixels_per_point: Some(scale),
                        ..Default::default()
                    },
                ))
                .collect(),
                ..Default::default()
            };
            let rendered = ctx.run(raw, |ctx| {
                (viewport.viewport_ui_cb)(ctx);
                let mut rects = targets.lock().unwrap();
                let action = |id| egui::Id::new(("card", true, ("full-control", id)));
                let drag = |id| egui::Id::new(("card-drag", true, id));
                for key in [
                    action(-1),
                    action(0),
                    action(1),
                    drag("m-seek"),
                    drag("full-volume"),
                    egui::Id::new("full-album"),
                    egui::Id::new("full-return"),
                    egui::Id::new(("card", true, "full-mute")),
                    egui::Id::new(("card", true, ("m-mode", epoch))),
                    egui::Id::new(("card", true, ("m-queue", epoch))),
                    egui::Id::new(("card", true, ("m-mode-choice", epoch, 1_usize))),
                ] {
                    if let Some(r) = ctx.read_response(key) {
                        rects.insert(key, r.interact_rect);
                    }
                }
            });
            *capture.lock().unwrap() = Some(rendered);
        });
        let outer = self.h.ctx.run(
            egui::RawInput {
                time: Some(t),
                ..Default::default()
            },
            |ctx| {
                self.h
                    .app
                    .full_player_frame(ctx, self.h.screen_locked, &mut self.h.cmds)
            },
        );
        self.hits = hits.lock().unwrap().clone();
        let Some(child) = output.lock().unwrap().take() else {
            assert!(!self.h.app.full_player_open());
            return;
        };
        let id = egui::ViewportId::from_hash_of("dynamic-island-listening");
        // Egui flushes commands for immediate children on the outer pass.
        let commands = &outer.viewport_output[&id].commands;
        if commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(true)))
        {
            self.opening_count += 1;
            assert!(commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Visible(true))));
            assert!(commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Focus)));
        }
        assert_eq!(
            self.opening_count, 1,
            "enter fullscreen once without stealing focus again"
        );
        if let Some(r) = &mut self.h.music_preview {
            r.update_textures(&outer.textures_delta);
            r.update_textures(&child.textures_delta);
            r.free_textures(&outer.textures_delta);
            r.free_textures(&child.textures_delta);
        }
        self.h.shapes = child.shapes;
    }
    fn click(&mut self, at: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos: at,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            }]);
        }
    }
    fn key(&mut self, key: egui::Key) {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
    }
    fn snapshot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR") else {
            return;
        };
        let Some(r) = &mut self.h.music_preview else {
            return;
        };
        let prim = self.h.ctx.tessellate(self.h.shapes.clone(), self.scale);
        r.w = (self.size[0] as f32 * self.scale).round() as usize;
        r.h = (self.size[1] as f32 * self.scale).round() as usize;
        r.buf.resize(r.w * r.h, [0.; 4]);
        r.buf.fill([0., 0., 0., 1.]);
        r.draw(&prim, self.scale);
        let mut data = Vec::new();
        r.to_rgba8(&mut data);
        image::save_buffer(
            std::path::PathBuf::from(dir).join(name),
            &data,
            r.w as u32,
            r.h as u32,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

#[test]
fn fullscreen_all_docks_double_click_preserves_pin_and_player() {
    use crate::model::{Dock, IslandShape};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (dock, on_bar, words, pin) in [
        (Dock::Top, false, true, false),
        (Dock::Bottom, false, true, true),
        (Dock::Left, false, true, false),
        (Dock::Right, false, true, true),
        (Dock::Bottom, true, true, true),
        (Dock::Bottom, true, false, false),
        (Dock::Top, false, false, true),
    ] {
        let mut h = player(410);
        h.app.settings.dock = dock;
        h.app.settings.taskbar = on_bar;
        h.app.settings.island_shape = if pin {
            IslandShape::Pill
        } else {
            IslandShape::Notch
        };
        h.app.show_lyrics = words;
        if !on_bar {
            h.app.set_taskbar_slot(None);
            h.app.update_taskbar_lane(None, 1.);
        }
        for _ in 0..65 {
            h.frame(vec![]);
        }
        expand(&mut h);
        h.app.hold_open = pin;
        open_view(&mut h);
        assert_eq!(h.app.settings.dock, dock);
        assert_eq!(h.app.settings.in_taskbar(), on_bar);
    }
}

#[test]
fn fullscreen_cover_lyrics_layout_reflow_and_theme() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (size, scale, name) in [
        ([1440, 900], 1., "fullscreen-landscape.png"),
        ([720, 1100], 1., "fullscreen-portrait.png"),
        ([1366, 768], 1.25, "fullscreen-dpi.png"),
    ] {
        let mut ui = Screen::new(size, scale);
        let outer = Rect::from_min_size(Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let album = ui.hits[&egui::Id::new("full-album")];
        // The sample has no writable mode controls. In particular it must
        // not leave a phantom click target under the song list icon.
        assert!(!ui.hits.contains_key(&egui::Id::new(("card",true,("m-mode",ui.h.app.mode_menu.epoch)))));
        assert_eq!(ui.hits.len(), 8);
        assert!((album.width() - album.height()).abs() < 0.1);
        for item in ui.hits.values() {
            assert!(outer.contains_rect(*item) && item.is_positive(), "{item:?}");
        }
        let prev = shape_text(&ui.h, "晚风把").unwrap();
        let active = shape_text(&ui.h, "远处的船").unwrap();
        let next = shape_text(&ui.h, "让浪声").unwrap();
        assert!(prev.bottom() < active.top() && active.bottom() < next.top());
        assert!(active.left() > album.right() || active.top() > album.bottom());
        ui.h.app
            .preview_meter(&[0.31, 0.72, 0.26, 0.14, 0.48, 0.68, 0.86, 0.32]);
        ui.frame(vec![]);
        ui.snapshot(name);
        if size[0] == 1440 {
            ui.h.app.settings.player.album_color = false;
            ui.h.app.settings.skin = crate::model::Skin::Cream;
            ui.frame(vec![]);
            ui.snapshot("fullscreen-light.png");
        }
    }
}

#[test]
fn playback_mode_fullscreen_keeps_escape_and_lyrics_separate() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ui = Screen::new([1180, 740], 1.);
    ui.h.app.media.modes.can_shuffle = true;
    ui.h.app.media.modes.can_repeat = true;
    ui.h.app.media.modes.shuffle = Some(false);
    ui.h.app.media.modes.repeat = Some(crate::smtc::Repeat::Off);
    ui.frame(vec![]);
    let epoch = ui.h.app.mode_menu.epoch;
    let mode = ui.hits[&egui::Id::new(("card", true, ("m-mode", epoch)))].center();
    ui.click(mode);
    assert!(ui.h.app.mode_menu.full());
    for _ in 0..10 {ui.frame(vec![]);}
    ui.snapshot("mode-fullscreen.png");
    ui.key(egui::Key::Escape);
    assert!(!ui.h.app.mode_menu.full() && ui.h.app.full_player_open());
    ui.click(mode);
    ui.frame(vec![]);
    let lyric = shape_text(&ui.h, "晚风把").unwrap().center();
    ui.click(lyric);
    assert!(ui.h.cmds.is_empty());
    assert!(!ui.h.app.mode_menu.full());
    ui.click(mode);
    ui.frame(vec![]);
    let shuffle = ui.hits[&egui::Id::new(("card", true, ("m-mode-choice", epoch, 1_usize)))].center();
    ui.click(shuffle);
    assert_eq!(ui.h.cmds, [Cmd::Media(Transport::PlaybackMode(crate::smtc::ModeChange::Shuffle(true)))]);
}

#[test]
fn fullscreen_actions_seek_volume_exit_and_manual_scroll() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ui = Screen::new([1280, 800], 1.);
    for (id, action) in [
        (-1, Transport::Prev),
        (0, Transport::Toggle),
        (1, Transport::Next),
    ] {
        ui.h.cmds.clear();
        let button = ui.hits[&egui::Id::new(("card", true, ("full-control", id)))].center();
        ui.click(button);
        assert_eq!(ui.h.cmds, vec![Cmd::Media(action)]);
    }
    ui.h.cmds.clear();
    ui.key(egui::Key::Space);
    assert_eq!(ui.h.cmds, vec![Cmd::Media(Transport::Toggle)]);
    ui.h.cmds.clear();
    let next = shape_text(&ui.h, "让浪声").unwrap().center();
    ui.click(next);
    assert!(
        matches!(ui.h.cmds.as_slice(),[Cmd::Media(Transport::Seek(s))] if (*s-57.65).abs()<0.02),
        "{:?}",
        ui.h.cmds
    );
    ui.h.cmds.clear();
    let progress = ui.hits[&egui::Id::new(("card-drag", true, "m-seek"))].center();
    ui.click(progress);
    assert!(matches!(ui.h.cmds.as_slice(),[Cmd::Media(Transport::Seek(s))] if (*s-104.).abs()<0.1));
    ui.h.cmds.clear();
    let vol = ui.hits[&egui::Id::new(("card-drag", true, "full-volume"))].center();
    ui.click(vol);
    assert!(ui
        .h
        .cmds
        .iter()
        .any(|cmd| matches!(cmd, Cmd::MusicVolume(Transport::SetVolume(50), _))));
    ui.h.cmds.clear();
    ui.frame(vec![
        egui::Event::PointerMoved(next),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., 160.),
            modifiers: Default::default(),
        },
    ]);
    for _ in 0..20 {
        ui.frame(vec![]);
    }
    assert!(ui.h.cmds.is_empty());
    ui.key(egui::Key::Escape);
    assert!(!ui.h.app.full_player_open() && !ui.h.app.hold_open);
}

#[test]
fn fullscreen_native_close_double_click_and_lock() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for how in 0..4 {
        let mut ui = Screen::new([1050, 670], 1.);
        match how {
            0 => {
                ui.close = true;
                ui.frame(vec![]);
            }
            1 => {
                let cover = ui.hits[&egui::Id::new("full-album")].center();
                ui.click(cover);
                ui.click(cover);
            }
            2 => {
                ui.h.screen_locked = true;
                ui.frame(vec![]);
            }
            _ => {
                let exit = ui.hits[&egui::Id::new("full-return")].center();
                ui.click(exit);
            }
        }
        assert!(
            !ui.h.app.full_player_open() && ui.h.cmds.is_empty(),
            "exit {how}"
        );
    }
}

#[test]
fn fullscreen_wrap_keeps_future_rows_dim_and_resets_on_new_track() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ui = Screen::new([1280, 800], 1.);
    let text = "沿着海岸慢一点走还有一段很远很远的路在前面等着我们";
    let mut doc = crate::lyrics::parse_lrc(&format!(
        "[00:43]天边云朵低垂\n[00:54]{text}\n[01:00]穿过蓝色的风\n[01:04]向山那边去"
    ));
    doc.lines[1].spans = text
        .char_indices()
        .enumerate()
        .map(|(n, (i, c))| crate::lyrics::TimedSpan {
            from: i,
            to: i + c.len_utf8(),
            start_ms: 54000 + n as u32 * 220,
            end_ms: 54220 + n as u32 * 220,
        })
        .collect();
    ui.h.app.media.position = 54.2;
    ui.h.app.set_lyrics(
        &ui.h.media.title,
        &ui.h.media.artist,
        ui.h.media.duration,
        doc,
    );
    ui.frame(vec![]);
    let wrapped =
        ui.h.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(&t.galley.rows),
                _ => None,
            })
            .expect("wrapped current line");
    assert!(wrapped.len() > 1);
    let alpha = |r: &egui::epaint::text::Row| {
        r.visuals
            .mesh
            .vertices
            .iter()
            .map(|v| v.color.a())
            .max()
            .unwrap()
    };
    assert!(alpha(&wrapped[0]) >= 245);
    assert!(wrapped[1..].iter().all(|r| alpha(r) <= 145));
    ui.snapshot("fullscreen-wrap.png");
    ui.h.app.media.title = "山海之间".to_owned();
    ui.frame(vec![]);
    assert!(shape_text(&ui.h, text).is_none() && shape_text(&ui.h, "暂无歌词").is_some());
    ui.h.app.set_lyrics(
        "山海之间",
        &ui.h.media.artist,
        ui.h.media.duration,
        crate::lyrics::from_plain("夜幕将至\n穿过林间\n去看星星"),
    );
    ui.frame(vec![]);
    let point = shape_text(&ui.h, "穿过林间").unwrap().center();
    ui.h.cmds.clear();
    ui.click(point);
    assert!(ui.h.cmds.is_empty(), "untimed lines do not seek");
}
#[test]
fn fullscreen_interlude_shows_meter_in_place_of_marker_and_restores_lyrics() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ui = Screen::new([1280, 800], 1.);
    ui.h.app.set_lyrics(
        &ui.h.media.title, &ui.h.media.artist, ui.h.media.duration,
        crate::lyrics::parse_lrc("[00:10]起点\n[00:50]【间奏】\n[01:00]回到歌词\n[01:30]终点"),
    );
    ui.h.app.preview_meter(&[0.31,0.72,0.26,0.14,0.48,0.68,0.86,0.32]);
    for _ in 0..10 { ui.frame(vec![]); }
    assert!(shape_text(&ui.h,"间奏").is_none() && shape_text(&ui.h,"•••").is_none());
    let area=Rect::from_min_max(egui::pos2(570.,250.),egui::pos2(1250.,540.));
    let bars=||ui.h.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Rect(r)
        if area.contains(r.rect.center()) && (3.0..=5.1).contains(&r.rect.width()))).count();
    assert_eq!(bars(),23);
    ui.snapshot("fullscreen-interlude.png");
    ui.h.app.media.position=62.;
    for _ in 0..25 { ui.frame(vec![]); }
    assert!(shape_text(&ui.h,"回到歌词").is_some());
}

#[test]
fn fullscreen_unplug_closes_only_the_player_and_retains_display_choice() {
    use crate::display_layout::Display;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let display = |id: &str, left: i32, dpi: u32| {
        let bounds = Bounds {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        };
        Display {
            id: id.into(),
            label: id.into(),
            bounds,
            primary: left == 0,
            work: Bounds {
                bottom: 1032,
                ..bounds
            },
            auto_bottom: 0,
            dpi,
            refresh_millihertz: 60_000,
        }
    };
    let mut h = player(700);
    let laptop = display("built-in", 0, 144);
    h.app.settings.display_id = "external".into();
    h.app
        .update_displays(vec![laptop.clone(), display("external", -1920, 96)], &h.ctx);
    expand(&mut h);
    h.app.hold_open = true;
    open_view(&mut h);
    h.app.update_displays(vec![laptop], &h.ctx);
    h.app.full_player_frame(&h.ctx, false, &mut h.cmds);
    assert!(!h.app.full_player_open() && h.app.hold_open);
    assert_eq!(h.app.settings.display_id, "external");
    assert!(h.cmds.is_empty());
}
