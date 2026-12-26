//! An independent viewport over the same track, transport and lyric timeline.
//! All textures, scrolling and interaction state are discarded when it closes.
use super::*;
use egui::{pos2, vec2, TextureHandle, ViewportCommand as Window};
use std::sync::Arc;

pub(crate) struct FullPlayer {
    display: Option<String>,
    opening: bool,
    missing_since: Option<f64>,
    drift: f32,
    art: Option<Artwork>,
    words: Option<Words>,
    last_volume: Option<u32>,
}
struct Artwork {
    key: egui::TextureId,
    image: TextureHandle,
    uv: Rect,
    backdrop: TextureHandle,
}
struct Words {
    key: egui::Id,
    manual: Option<(f32, f64)>,
    motion: motion::Scroll,
    rows: Vec<Row>,
}
struct Row {
    index: usize,
    text: Arc<egui::Galley>,
    map: Vec<(usize, bool)>,
}
#[derive(Clone, Copy)]
struct Layout {
    sleeve: Rect,
    controls: Rect,
    words: Rect,
    size: f32,
    vertical: bool,
}

// Leave breathing room around the cover. A tall display puts the same
// controls next to a smaller sleeve, above the lyric column.
fn layout(view: Rect) -> Layout {
    let (w, h) = (view.width(), view.height());
    let vertical = w < h * 1.08;
    if vertical {
        let edge = (w * 0.36).min(h * 0.235);
        let margin = (w * 0.077).max(8.);
        let top = (h * 0.079).max(48.);
        let gap = w * 0.049;
        let sleeve = Rect::from_min_size(view.min + vec2(margin, top), Vec2::splat(edge));
        let controls = Rect::from_min_max(
            sleeve.right_top() + vec2(gap, 0.),
            pos2(view.right() - margin, sleeve.bottom()),
        );
        let words = Rect::from_min_max(
            sleeve.left_bottom() + vec2(0., h * 0.047),
            view.max - vec2(margin, h * 0.044),
        );
        let size = (words.width() / 14.8)
            .min(words.height() / 11.4)
            .clamp(14., 58.);
        Layout {
            sleeve,
            controls,
            words,
            size,
            vertical,
        }
    } else {
        let wide = w.min(h * 1.90);
        let x = view.center().x - wide * 0.5;
        let pad = wide * 0.108;
        let edge = (wide * 0.303).min(h * 0.50);
        let deck_h = edge * 0.50;
        let sleeve = Rect::from_min_size(
            pos2(x + pad, view.center().y - (edge + deck_h) * 0.5),
            Vec2::splat(edge),
        );
        let controls = Rect::from_min_size(sleeve.left_bottom(), vec2(edge, deck_h));
        let words = Rect::from_min_max(
            pos2(x + wide * 0.49, view.top() + h * 0.052),
            pos2(x + wide * 0.937, view.bottom() - h * 0.052),
        );
        let size = (words.width() / 15.4).min(h / 20.8).clamp(14., 61.);
        Layout {
            sleeve,
            controls,
            words,
            size,
            vertical,
        }
    }
}

// Draw the cover at source resolution. The background is computed once,
// from a small set of album samples, without blurring a full-size frame.
fn backdrop(image: &egui::ColorImage) -> egui::ColorImage {
    let [w, h] = image.size;
    let side = w.min(h);
    let mut grid = [[0.0f32; 3]; 25];
    for j in 0..40 {
        for i in 0..40 {
            let x = (w - side) / 2 + (i * 2 + 1) * side / 80;
            let y = (h - side) / 2 + (j * 2 + 1) * side / 80;
            let [r, g, b, _] = image.pixels[y * w + x].to_array();
            let cell = &mut grid[j / 8 * 5 + i / 8];
            for (c, value) in cell.iter_mut().zip([r, g, b]) {
                *c += value as f32 / 64.;
            }
        }
    }
    let mut pixels = Vec::with_capacity(96 * 64);
    for j in 0..64 {
        for i in 0..96 {
            let x = i as f32 / 95.;
            let y = j as f32 / 63.;
            let u = 4.9 * x - 0.42 + 0.8 * (y * 4. + 0.6).sin();
            let v = 4.95 * y - 0.45 + 0.93 * (x * 5.2 + 0.3).cos();
            let mut rgb = [0.0f32; 3];
            let mut norm = 0.;
            for (n, sample) in grid.iter().enumerate() {
                let d = (u - (n % 5) as f32).powi(2) + (v - (n / 5) as f32).powi(2);
                let weight = (-d * 0.74).exp();
                norm += weight;
                for k in 0..3 {
                    rgb[k] += sample[k] * weight;
                }
            }
            let [r, g, b] = rgb.map(|value| value / norm.max(0.0001));
            let gray = r * 0.24 + g * 0.65 + b * 0.11;
            let gain = (0.64 - 0.21 * x - 0.105 * y).min(88. / gray.max(1.));
            let tone = |c: f32| (9. + gain * (c + (c - gray) * 0.22)).clamp(8., 158.) as u8;
            pixels.push(Color32::from_rgb(tone(r), tone(g), tone(b)));
        }
    }
    egui::ColorImage {
        size: [96, 64],
        pixels,
    }
}

impl FullPlayer {
    fn new(app: &App) -> Self {
        let display = crate::display_layout::selected(&app.displays, app.island_display_id())
            .map(|d| d.id.clone());
        Self {
            display,
            opening: true,
            missing_since: None,
            drift: 0.,
            art: None,
            words: None,
            last_volume: None,
        }
    }
    fn artwork(&mut self, app: &App, ctx: &egui::Context) {
        let Some((source, thumb)) = app.music_artwork.as_ref() else {
            self.art = None;
            return;
        };
        if self
            .art
            .as_ref()
            .is_some_and(|cache| cache.key == thumb.id())
        {
            return;
        }
        let [w, h] = source.size;
        if w.min(h) == 0 || w.checked_mul(h) != Some(source.pixels.len()) {
            self.art = None;
            return;
        }
        let size = w.min(h) as f32;
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(size / w as f32, size / h as f32));
        let bg = ctx.load_texture("album-wash", backdrop(source), egui::TextureOptions::LINEAR);
        let image = if source.size == thumb.size() {
            thumb.clone()
        } else {
            ctx.load_texture(
                "large-album-cover",
                source.clone(),
                egui::TextureOptions::LINEAR,
            )
        };
        self.art = Some(Artwork {
            key: thumb.id(),
            image,
            uv,
            backdrop: bg,
        });
    }
}

impl App {
    pub fn full_player_open(&self) -> bool {
        self.full_player.is_some()
    }

    pub(super) fn album_click(&mut self, hit: &egui::Response, cover: bool) {
        // Keep a single click immediate. The second one restores the original
        // pin instead of leaving a permanent toggle when returning.
        let slot = egui::Id::new("full-player-first-press");
        let now = self.t;
        let point = hit
            .interact_pointer_pos()
            .or(self.touch_tap)
            .unwrap_or(hit.rect.center());
        let prior = hit.ctx.data_mut(|d| {
            let previous = d.get_temp::<(egui::Id, Pos2, f64, bool)>(slot);
            d.remove::<(egui::Id, Pos2, f64, bool)>(slot);
            previous
        });
        if let Some((_, _, _, held)) = prior.filter(|(id, p, t, _)| {
            cover
                && self.open
                && *id == hit.id
                && (0.0..=0.40).contains(&(now - t))
                && point.distance(*p) <= 6.
        }) {
            self.hold_open = held;
            self.full_player = Some(FullPlayer::new(self));
            self.music_volume_open = false;
        } else {
            if cover {
                hit.ctx
                    .data_mut(|d| d.insert_temp(slot, (hit.id, point, now, self.hold_open)));
            }
            self.hold_open = !self.hold_open;
        }
    }

    pub fn full_player_frame(&mut self, ctx: &egui::Context, locked: bool, cmds: &mut Vec<Cmd>) {
        let Some(mut state) = self.full_player.take() else {
            return;
        };
        let frame_started = std::time::Instant::now();
        let chosen = state
            .display
            .as_ref()
            .and_then(|id| self.displays.iter().find(|d| d.id == *id));
        if locked
            || !self.settings.player.enabled
            || self.settings_open
            || (state.display.is_some() && chosen.is_none() && !self.displays.is_empty())
        {
            self.mode_menu.close();
            ctx.request_repaint();
            return;
        }
        if !self.media.is_music() {
            if self.t - *state.missing_since.get_or_insert(self.t) > 2. {
                ctx.request_repaint();
                return;
            }
        } else {
            state.missing_since = None;
        }
        let target = chosen.map(|d| {
            let b = d.bounds;
            pos2(
                (b.left + (b.right - b.left) / 4) as f32,
                (b.top + (b.bottom - b.top) / 4) as f32,
            )
        });
        let id = egui::ViewportId::from_hash_of("dynamic-island-listening");
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::tr!("全屏播放", "Full Screen Player"))
            .with_decorations(false)
            .with_active(false)
            .with_visible(false)
            .with_resizable(false)
            .with_inner_size([520., 340.])
            .with_window_level(egui::WindowLevel::Normal);
        let mut exit = false;
        ctx.show_viewport_immediate(id, builder, |child, class| {
            if class == egui::ViewportClass::Embedded {
                exit = true;
                return;
            }
            if state.opening {
                // Move first: Borderless(None) uses the window's current display.
                if let Some(p) = target {
                    child.send_viewport_cmd(Window::OuterPosition(p / child.pixels_per_point()));
                }
                child.send_viewport_cmd(Window::Fullscreen(true));
                child.send_viewport_cmd(Window::Visible(true));
                child.send_viewport_cmd(Window::Focus);
                state.opening = false;
            }
            if self.mode_menu.full() && child.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.mode_menu.close();
            }
            exit =
                child.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
            if !exit {
                if !self.mode_menu.full() && child.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                    cmds.push(Cmd::Media(Transport::Toggle));
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(child, |ui| {
                        exit = self.draw_full_player(ui, &mut state, cmds);
                    });
            }
            if exit {
                child.send_viewport_cmd(Window::Visible(false));
            }
        });
        if exit {
            self.mode_menu.close();
            self.hover_lock = false;
            self.leave_since = None;
            self.forced_open_until = self.t + 0.72;
            ctx.request_repaint();
        } else {
            self.full_player = Some(state);
            let predicted = ctx.input(|i| Duration::from_secs_f32(i.predicted_dt));
            let interval = if self.media.playing && motion::enabled(ctx) {
                super::super::playback_period(predicted)
            } else if self.media.playing {
                Duration::from_secs_f64(1./30.)
            } else {
                Duration::from_millis(220)
            };
            // egui pre-subtracts one predicted frame from a delayed request.
            ctx.request_repaint_after(predicted + interval.saturating_sub(frame_started.elapsed()));
        }
    }

    pub(crate) fn draw_full_player(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut FullPlayer,
        cmds: &mut Vec<Cmd>,
    ) -> bool {
        let view = ui.max_rect();
        let l = layout(view);
        let ctx = ui.ctx();
        state.artwork(self, ctx);
        let c = Card::new(ui, view.min, view);
        let light =
            !self.settings.player.album_color && self.effective_skin() == model::Skin::Cream;
        c.painter.rect_filled(
            view,
            0.,
            if light {
                Color32::from_gray(245)
            } else {
                Color32::from_rgb(14, 14, 17)
            },
        );
        if let Some(art) = state
            .art
            .as_ref()
            .filter(|_| self.settings.player.album_color)
        {
            // The crop drifts very slightly behind a stationary, sharp sleeve.
            // Freeze in place when paused. Seeking must not move the backdrop.
            if motion::enabled(ctx) && self.media.playing {
                state.drift += self.dt.clamp(0., 0.1) * 0.09;
            }
            let t = state.drift;
            let crop = Rect::from_center_size(
                pos2(0.5 + 0.038 * t.sin(), 0.5 + 0.04 * (t * 0.79).sin()),
                vec2(0.91, 0.91),
            );
            c.painter
                .image(art.backdrop.id(), view, crop, Color32::WHITE);
        }
        let side = l.sleeve.width();
        for k in 1..=12 {
            let f = k as f32 / 12.;
            let r = l
                .sleeve
                .translate(vec2(0., side * 0.032))
                .expand(f * side * 0.065);
            c.painter.rect_filled(
                r,
                side * (0.047 + 0.052 * f),
                Color32::from_black_alpha(((1. - f) * if light { 5. } else { 10. }) as u8),
            );
        }
        let radius = side * 0.045;
        if let Some(art) = &state.art {
            c.painter.add(
                egui::epaint::RectShape::filled(l.sleeve, radius, Color32::WHITE)
                    .with_texture(art.image.id(), art.uv),
            );
        } else {
            c.painter
                .rect_filled(l.sleeve, radius, Color32::from_rgb(56, 55, 67));
            let d = Card::new(ui, l.sleeve.min, l.sleeve);
            paint::note(
                &d,
                side * 0.50,
                side * 0.49,
                side * 0.46,
                Color32::from_white_alpha(147),
            );
        }
        c.painter.rect_stroke(
            l.sleeve,
            radius,
            egui::Stroke::new(0.8_f32, Color32::from_white_alpha(25)),
            egui::StrokeKind::Inside,
        );
        let art = ui
            .interact(l.sleeve, egui::Id::new("full-album"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let layer = c.painter.layer_id();
        let mark = crate::skin_paint::shape_count(ctx, layer);
        let picker_open = self.mode_menu.full();
        self.full_controls(ui, l, state, cmds);
        self.full_lyrics(ui, l, state, cmds, !picker_open);
        // One quiet, always reachable exit affordance. Never cover a lyric.
        let s = (l.size * 0.91).clamp(31., 42.);
        let at = pos2(view.right() - s * 1.07, view.top() + s * 1.07);
        let hit = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(s + 6.)),
                egui::Id::new("full-return"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() {
            c.painter
                .circle_filled(at, s * 0.5, Color32::from_white_alpha(24));
        }
        let ink = Color32::from_white_alpha(if hit.hovered() { 255 } else { 142 });
        for sign in [-1.0, 1.0] {
            let corner = at + vec2(1., -1.) * (s * sign * 0.043);
            for dir in [vec2(1., 0.), vec2(0., -1.)] {
                let end = corner + dir * (s * sign * 0.17);
                c.painter
                    .line_segment([corner, end], egui::Stroke::new(1.9_f32, ink));
            }
            c.painter.line_segment(
                [corner, corner + vec2(1., -1.) * (s * sign * 0.19)],
                egui::Stroke::new(1.9_f32, ink),
            );
        }
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                crate::tr!("退出全屏", "Exit full screen"),
            )
        });
        if light {
            let end = crate::skin_paint::shape_count(ctx, layer);
            crate::skin_paint::recolor_layer(
                ctx,
                layer,
                &[(mark, end)],
                &crate::skin_paint::SOLID_LIGHT,
            );
        }
        !picker_open && (hit.clicked() || art.double_clicked())
            || picker_open && cmds.iter().any(|cmd|matches!(cmd, Cmd::OpenMusicPlayer(_)))
    }

    fn full_controls(
        &mut self,
        ui: &egui::Ui,
        layout: Layout,
        state: &mut FullPlayer,
        cmds: &mut Vec<Cmd>,
    ) {
        let area = layout.controls;
        let scale = (area.width() / 420.).min(area.height() / 201.).max(0.1);
        let deck = Rect::from_center_size(area.center(), vec2(420., 201.) * scale);
        let controls = Card::new(ui, deck.min, area.expand(3.)).scaled(0., 0., scale);
        #[cfg(windows)]
        if self.queue_page(&controls, 420., 201., true, cmds) {return;}
        let c = if self.mode_menu.full() { controls.ghost() } else { controls.clone() };
        let meter = self.meter_fraction(&c);
        let title = c.fit(&self.media.title, 22., W::Semibold, 420. - 59. * meter);
        let artist = c.fit(&self.media.artist, 18., W::Regular, 420. - 40. * meter);
        let base = if layout.vertical { 17. } else { 29. };
        let center = if artist.is_empty() { base + 11. } else { base };
        c.centered_text(
            0.,
            center,
            &title,
            22.,
            W::Semibold,
            Color32::WHITE,
            H::Left,
        );
        if !artist.is_empty() {
            c.centered_text(
                0.,
                base + 26.,
                &artist,
                18.,
                W::Regular,
                Color32::from_white_alpha(170),
                H::Left,
            );
        }
        if self.track_title_enabled(&c, 360.)
            && c.hit(
                0.,
                center - 14.,
                c.text_w(&title, 22., W::Semibold),
                28.,
                ("full-title", &self.media.source, &self.media.title),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            cmds.push(Cmd::OpenMusicPlayer(self.media.source.clone()));
        }
        let gap = self.ly.lyrics.as_ref().is_some_and(|doc| {
            doc.synced && !self.music_lyrics_limited() && lyric_key_matches(&self.ly.key, &self.media)
                && doc.index_at(self.lyric_position()).is_some_and(|i| doc.lines[i].interlude())
        });
        if !gap {
            self.island_meter(&c, 401., base + 10., 1.38);
        }
        let progress = self.island_scrubber(&c, 0., 85., 420., false, cmds);
        let remaining = if self.media.duration > 0. {
            format!(
                "−{}",
                crate::pages::mmss((self.media.duration - progress).max(0.))
            )
        } else {
            "--:--".into()
        };
        let ink = Color32::from_white_alpha(165);
        c.centered_text(
            0.,
            103.,
            &crate::pages::mmss(progress),
            12.5,
            W::Regular,
            ink,
            H::Left,
        );
        c.centered_text(420., 103., &remaining, 12.5, W::Regular, ink, H::Right);
        let has_volume = self.music_volume_ui.is_some();
        let y = if has_volume { 143. } else { 154. };
        let playing = if self.media.playing { 1. } else { 0. };
        for (dir, action, label) in [
            (-1, Transport::Prev, crate::tr!("上一首", "Previous")),
            (
                0,
                Transport::Toggle,
                if self.media.playing {
                    crate::tr!("暂停", "Pause")
                } else {
                    crate::tr!("播放", "Play")
                },
            ),
            (1, Transport::Next, crate::tr!("下一首", "Next")),
        ] {
            let x = 210. + dir as f32 * 82.;
            let hit = c
                .hit(x - 26., y - 24., 52., 48., ("full-control", dir))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let (hover, press) = c.hover_t(&hit);
            if hover > 0. {
                c.circle(x, y, 23., Color32::from_white_alpha((23. * hover) as u8));
            }
            let zoom = if dir == 0 { 2.45 } else { 1.95 };
            island_transport(
                &c.scaled(x, y, zoom * (1. - press * 0.08)),
                x,
                y,
                dir,
                playing,
                true,
            );
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            if hit.clicked() {
                if dir != 0 {
                    self.music_restart_at = Some(self.t);
                    self.music_seek_ui = None;
                }
                cmds.push(Cmd::Media(action));
            }
        }
        if let Some((volume, muted)) = self.music_volume_ui {
            let (x, y, w) = (37., 188., 346.);
            let speaker = c
                .hit(0., y - 12., 29., 24., "full-mute")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let tone = if speaker.hovered() {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(180)
            };
            paint::speaker(&c.scaled(12., y, 0.94), 12., y, muted || volume == 0, tone);
            if speaker.clicked() {
                self.change_music_volume(Transport::SetMute(!muted), cmds);
            }
            paint::speaker(
                &c.scaled(408., y, 1.19),
                408.,
                y,
                false,
                Color32::from_white_alpha(200),
            );
            let slider = c
                .hit_drag(x - 6., y - 12., w + 12., 24., "full-volume")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let mut shown = volume;
            if slider.clicked() || slider.is_pointer_button_down_on() || slider.drag_stopped() {
                if let Some(pointer) = slider.interact_pointer_pos() {
                    shown = (((c.to_local(pointer).x - x) / w).clamp(0., 1.) * 100.).round() as u32;
                    if state.last_volume != Some(shown) {
                        self.change_music_volume(Transport::SetVolume(shown), cmds);
                        state.last_volume = Some(shown);
                    }
                }
            } else {
                state.last_volume = None;
            }
            let head = x + w * shown.min(100) as f32 / 100.;
            let ink = Color32::from_white_alpha(if muted { 100 } else { 193 });
            c.fill(x, y - 1.8, w, 3.6, 1.8, Color32::from_white_alpha(51));
            c.fill(x, y - 1.8, head - x, 3.6, 1.8, ink);
            c.circle(head, y, if slider.hovered() { 6.4 } else { 4.8 }, ink);
        }
        self.mode_control(&controls, 49., y, 420., true, cmds);
    }

    fn full_lyrics(
        &mut self,
        ui: &egui::Ui,
        l: Layout,
        state: &mut FullPlayer,
        cmds: &mut Vec<Cmd>,
        interactive: bool,
    ) {
        let zone = l.words;
        let ctx = ui.ctx();
        let card = Card::new(ui, zone.min, zone);
        let Some(doc) = self
            .ly
            .lyrics
            .as_ref()
            .filter(|d| !d.lines.is_empty() && lyric_key_matches(&self.ly.key, &self.media))
        else {
            state.words = None;
            let label = if self.ly.loading {
                crate::tr!("正在查找歌词…", "Finding lyrics…")
            } else {
                crate::tr!("暂无歌词", "No lyrics available")
            };
            card.centered_text(
                0.,
                zone.height() * 0.5,
                label,
                l.size * 0.78,
                W::Semibold,
                Color32::from_white_alpha(154),
                H::Left,
            );
            return;
        };
        let synced = doc.synced && !self.music_lyrics_limited();
        let last = doc.lines.len() - 1;
        let at = self.lyric_position();
        let current = if synced { doc.index_at(at) } else { None };
        let focus = current.unwrap_or(0) as f32;
        let size = (l.size * 2.).round() * 0.5;
        let key = egui::Id::new((
            &self.ly.key,
            self.media.song_id,
            doc.lines.as_ptr() as usize,
            last,
            synced,
            zone.width().to_bits(),
            size.to_bits(),
            ctx.pixels_per_point().to_bits(),
            self.settings.player.bold_lyrics,
        ));
        let words = state.words.get_or_insert_with(|| Words {
            key,
            manual: None,
            motion: motion::Scroll::new(key.value(), focus, self.t),
            rows: Vec::new(),
        });
        if words.key != key {
            words.key = key;
            words.manual = None;
            words.rows.clear();
            words.motion = motion::Scroll::new(key.value(), focus, self.t);
        }
        if synced && words.manual.is_some_and(|(_, t)| t <= self.t) {
            words.manual = None;
        }
        let wheel = ctx.input(|i| {
            if interactive && i.pointer.hover_pos().is_some_and(|p| zone.contains(p)) {
                i.raw_scroll_delta.y
            } else {
                0.
            }
        });
        if wheel.abs() > 0.01 {
            let base = words.manual.map_or(focus, |m| m.0);
            words.manual = Some((
                (base - (wheel / 52.).clamp(-3., 3.)).clamp(0., last as f32),
                self.t + 3.5,
            ));
        }
        let target = words.manual.map_or(focus, |v| v.0);
        let len = current.map_or(3., |i| {
            doc.line_end(i, self.media.duration as f32) - doc.lines[i].t
        });
        let animate = motion::enabled(ctx);
        let manual = words.manual.is_some();
        if words
            .motion
            .update(key.value(), target, self.t, animate, manual, len)
        {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let middle = words.motion.center(self.t).round() as usize;
        let count = ((zone.height() / size / 2.).ceil() as usize + 3).min(20);
        let start = middle.saturating_sub(count);
        let stop = middle.saturating_add(count).min(last);
        words.rows.retain(|row| (start..=stop).contains(&row.index));
        // Keep only the currently visible lines and a small overscan. The
        // original UTF-8 offsets survive word wrapping and bidi layout.
        let font = card.font(size, self.lyric_weight());
        for index in start..=stop {
            if words.rows.iter().any(|row| row.index == index) {
                continue;
            }
            let line = doc.lines[index].text.trim_end();
            let text = if synced && doc.lines[index].interlude() { " " } else { line };
            let ink = Color32::WHITE;
            let measure = |s: &str| {
                card.painter
                    .layout_no_wrap(s.to_owned(), font.clone(), ink)
                    .size()
                    .x
            };
            let (mut job, map) = if text.len() <= crate::lyrics_style::STYLED_TEXT_LIMIT {
                crate::lyrics_style::job(text, font.clone(), ink, zone.width() - 2., measure)
            } else {
                (
                    egui::text::LayoutJob::simple(
                        text.chars().take(300).collect(),
                        font.clone(),
                        ink,
                        zone.width() - 2.,
                    ),
                    Vec::new(),
                )
            };
            job.wrap.max_rows = 4;
            words.rows.push(Row {
                index,
                text: card.painter.layout_job(job),
                map,
            });
        }
        words.rows.sort_unstable_by_key(|r| r.index);
        let mut cursor = 0.;
        let stops = words
            .rows
            .iter()
            .map(|row| {
                let height = row.text.size().y.max(size);
                let point = cursor + height * 0.5;
                cursor += height + size * 0.66;
                point
            })
            .collect::<Vec<f32>>();
        let offset = |index: f32| {
            let local = (index - start as f32).clamp(0., (stops.len() - 1) as f32);
            let lo = local.floor() as usize;
            lerp(
                stops[lo],
                stops[(lo + 1).min(stops.len() - 1)],
                local.fract(),
            )
        };
        let mut seek = None;
        let center = zone.center().y - zone.height() * 0.022;
        let mut pointer = None;
        let base = if synced { 0.41 } else { 0.66 };
        for (row, &stop) in words.rows.iter().zip(&stops) {
            let i = row.index;
            let y = center + stop - offset(words.motion.position(i, self.t));
            let height = row.text.size().y;
            let pos = pos2(zone.left(), y - height * 0.5);
            let bounds = Rect::from_min_size(pos, vec2(zone.width(), height));
            if !zone.intersects(bounds) {
                continue;
            }
            let fade = 1.
                - smoothstep(
                    0.48,
                    1.05,
                    ((y - zone.center().y) / (zone.height() * 0.5)).abs(),
                );
            if fade < 0.009 {
                continue;
            }
            let line = &doc.lines[i];
            let active = Some(i) == current;
            // An instrumental cue occupies one normal line. The surrounding
            // verses stay scrollable and seekable while the meter is visible.
            if synced && line.interlude() {
                if active {
                    let width=(size*5.4).min(zone.width()*0.8).min(240.);
                    self.interlude_meter(&card,0.,y-zone.top(),width,size*0.95,fade*self.meter_fraction(&card));
                }
                continue;
            }
            let mut hover = false;
            if interactive && synced && !line.text.trim().is_empty() && self.media.duration > 0. {
                let id = egui::Id::new(("full-line", key, i, line.t.to_bits()));
                let hit = ui
                    .interact(
                        bounds.expand2(vec2(0., size * 0.22)).intersect(zone),
                        id,
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                hover = hit.hovered();
                if hover {
                    pointer = Some(bounds);
                }
                if hit.clicked() {
                    seek = Some(line.t);
                }
            }
            let alpha = if active {
                1.
            } else if hover {
                0.94
            } else if !synced && (i as f32 - target).abs() < 0.6 {
                1.
            } else {
                base
            };
            let row_card = card.faded(fade * alpha);
            if active
                && !line.text.trim().is_empty()
                && !row.map.is_empty()
                && self.settings.player.highlight
            {
                let accent = self
                    .ly
                    .accents
                    .get_or_init(|| lyric_accents::analyze(doc))
                    .get(i)
                    .copied()
                    .unwrap_or_default();
                performance::Voice {
                    line,
                    time: self.sweep_time(line, at),
                    end: doc.line_end(i, self.media.duration as f32),
                    moving: animate,
                    compact: false,
                    accent,
                    rest: self.lyric_rest_opacity(false) * 0.50 + 0.35,
                }
                .draw(&row_card, pos, row.text.clone(), &row.map, zone.width());
            } else {
                row_card
                    .painter
                    .galley(pos, row.text.clone(), Color32::WHITE);
            }
        }
        if let Some(rect) = pointer {
            ui.painter().rect_filled(
                rect.expand2(vec2(12., size * 0.20)),
                size * 0.34,
                Color32::from_white_alpha(12),
            );
        }
        if let Some(point) = seek {
            words.manual = None;
            self.seek_lyric(point, cmds);
        }
    }
}
