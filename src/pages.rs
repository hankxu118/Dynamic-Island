use crate::anim::lerp;
use crate::app::{App, Cmd, Env};
use crate::paint::{self, Card, H};
use crate::smtc::Transport;
use crate::theme::{self, size, W};
use eframe::egui::{self, Color32, Pos2, Rect};
const MUSIC_VOLUME_RECT: Rect = Rect::from_min_max(Pos2::new(345.0, 6.0), Pos2::new(389.0, 104.0));
pub(crate) fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// 由标题生成稳定的封面渐变色。
fn cover_colors(title: &str) -> (Color32, Color32) {
    let mut h: u64 = 1469598103934665603;
    for b in title.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    let palette = [
        (Color32::from_rgb(255, 94, 98), Color32::from_rgb(255, 153, 102)),
        (Color32::from_rgb(86, 204, 242), Color32::from_rgb(47, 128, 237)),
        (Color32::from_rgb(168, 85, 247), Color32::from_rgb(236, 72, 153)),
        (Color32::from_rgb(52, 211, 153), Color32::from_rgb(16, 120, 200)),
        (Color32::from_rgb(251, 191, 36), Color32::from_rgb(239, 68, 68)),
    ];
    palette[(h % palette.len() as u64) as usize]
}

impl App {
    // ================= 音乐 =================
    pub(crate) fn page_music(&mut self, c: &Card, _env: &Env, cmds: &mut Vec<Cmd>) {
        let np = self.media.clone();
        if np.title.is_empty() {
            if self.music_launcher.draw(c, &self.settings, cmds) {
                self.settings_tab = 1;
                self.open_settings();
                self.music_picker.show(c.ui.ctx());
            }
            return;
        }
        let ctx = c.ui.ctx().clone();
        let playing_t = ctx.animate_bool_with_time(egui::Id::new("np-playing"), np.playing, 0.22);
        let art_size = 62.0;
        let art_y = 13.0;
        if let Some((image, texture)) = &self.music_artwork {
            let [w, h] = image.size;
            let (uw, vh) = if w > h {
                (h as f32 / w as f32, 1.0)
            } else {
                (1.0, w as f32 / h as f32)
            };
            let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), egui::vec2(uw, vh));
            c.painter.add(
                egui::epaint::RectShape::filled(
                    c.rect(44.0, art_y, art_size, art_size),
                    10.0 * c.s,
                    Color32::WHITE,
                )
                .with_texture(texture.id(), uv),
            );
        } else {
            let (a, b) = cover_colors(&np.title);
            let cc = c.clipped(44.0, art_y, art_size, art_size);
            cc.vgrad(44.0, art_y, art_size, art_size, 10.0, a, b);
            paint::note(
                &cc,
                44.0 + art_size / 2.0,
                art_y + art_size / 2.0,
                art_size * 0.39,
                Color32::from_white_alpha(235),
            );
        }
        let text_x = 121.0;
        let text_width = 220.0;
        let title_size = 14.0;
        c.text(
            text_x,
            53.0,
            &c.fit(&np.title, title_size, W::Bold, text_width),
            title_size,
            W::Bold,
            theme::WHITE,
            H::Left,
        );
        let subtitle = crate::tr!("浏览器媒体", "Browser media");
        c.text(
            text_x,
            67.0,
            &c.fit(subtitle, size::BODY, W::Regular, text_width),
            size::BODY,
            W::Regular,
            theme::GRAY,
            H::Left,
        );

        let tc = theme::WHITE;
        let (bx, bw, by) = (96.0, 221.0, 92.6);
        let bar = c.hit_drag(bx - 4.0, by - 7.0, bw + 8.0, 14.0, "m-seek");
        let seek_position = if np.duration > 0.0
            && (bar.is_pointer_button_down_on() || bar.clicked() || bar.drag_stopped())
        {
            bar.interact_pointer_pos()
                .or_else(|| ctx.input(|i| i.pointer.interact_pos()))
                .map(|pointer| ((c.to_local(pointer).x - bx) / bw).clamp(0.0, 1.0) as f64 * np.duration)
        } else {
            None
        };
        // 松手后播放器的新位置要等下一轮采样才回来（QQ 音乐尤其慢），先用目标值顶着，否则滑块会先弹回旧位置再跳过去。
        let pending_position = self
            .music_seek_ui
            .as_ref()
            .filter(|(_, title)| *title == np.title)
            .map(|(target, _)| *target);
        // 切到上一首 / 下一首后先本地归零：新歌位置要等下一轮采样，否则会拿旧歌进度配新歌名停一下。
        let restart = self
            .music_restart_at
            .filter(|at| self.t < at + 1.5)
            .map(|at| (self.t - at).max(0.0));
        let position = seek_position
            .or(pending_position)
            .unwrap_or_else(|| match restart {
                Some(fresh) if np.position > fresh + 1.0 => fresh,
                _ => np.position,
            });
        let frac = if np.duration > 0.0 {
            (position / np.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let (time_y, time_size, right) = (97.0, 15.0, 375.0);
        c.text(44.0, time_y, &mmss(position), time_size, W::Regular, tc, H::Left);
        let remaining = if np.duration <= 0.0 {
            "--:--".into()
        } else {
            format!("-{}", mmss((np.duration - position).max(0.0)))
        };
        c.text(right, time_y, &remaining, time_size, W::Regular, tc, H::Right);
        let (bh, _) = c.hover_t(&bar);
        let th = lerp(3.5, 5.0, bh);
        c.fill(bx, by - th / 2.0, bw, th, th / 2.0, Color32::from_gray(90));
        if frac > 0.0 {
            c.fill(bx, by - th / 2.0, (bw * frac).max(th), th, th / 2.0, theme::WHITE);
        }
        if bh > 0.01 {
            c.faded(bh).circle(bx + bw * frac, by, 4.5, theme::WHITE);
        }
        if bar.clicked() || bar.drag_stopped() {
            if let Some(position) = seek_position {
                self.music_seek_ui = Some((position, np.title.clone()));
                self.music_seek_quiet_until = self.t + 2.5;
                cmds.push(Cmd::Media(Transport::Seek(position)));
            }
        }

        let y = 118.0;
        let ic = theme::WHITE;
        let btn = |x: f32, w: f32, id: &str| {
            let response = c.hit(x - w / 2.0, y - 12.0, w, 24.0, id);
            let (hover, pressed) = c.hover_t(&response);
            let card = c.scaled(x, y, 1.0 - 0.1 * pressed);
            if hover > 0.01 {
                c.faded(hover).circle(x, y, 12.5, Color32::from_white_alpha(20));
            }
            (response, card)
        };
        let (previous, previous_card) = btn(162.0, 30.0, "m-prev");
        paint::skip(&previous_card, 162.0, y, -1.0, ic);
        let (play, play_card) = btn(210.5, 30.0, "m-play");
        paint::play_pause(&play_card, 211.0, y, 15.0, playing_t, ic);
        let (next, next_card) = btn(258.0, 30.0, "m-next");
        paint::skip(&next_card, 258.0, y, 1.0, ic);
        let (volume_button, volume_card) = btn(367.0, 26.0, "m-volume");
        let (volume, muted) = self.music_volume_ui.unwrap_or((0, false));
        paint::speaker(
            &volume_card,
            367.0,
            y,
            muted,
            if self.music_volume_ui.is_some() {
                ic
            } else {
                theme::GRAY
            },
        );
        let hint = if self.music_volume_ui.is_some() {
            crate::tr!("音乐应用音量 {volume}%{mute} · 点击展开 · 滚轮调节", "Music volume {volume}%{mute} · Click for controls · Scroll to adjust"; mute=if muted{crate::tr!("（已静音）", " (muted)")}else{""})
        } else {
            crate::tr!("暂无可调节的音乐音频会话", "No music session to adjust").into()
        };
        let volume_button = volume_button.on_hover_text(hint);
        if c.live && self.music_volume_ui.is_some() {
            if volume_button.clicked() {
                self.music_volume_open = !self.music_volume_open;
            }
            if volume_button.hovered() {
                let delta = c.ui.ctx().input(|i| i.raw_scroll_delta.y);
                if delta.abs() > 0.5 {
                    self.change_music_volume(
                        Transport::SetVolume(
                            (volume as f32 + delta / 120.0 * 4.0).round().clamp(0.0, 100.0) as u32
                        ),
                        cmds,
                    );
                }
            }
        }
        if previous.clicked() {
            self.music_restart_at = Some(self.t);
            self.music_seek_ui = None;
            cmds.push(Cmd::Media(Transport::Prev));
        }
        if play.clicked() {
            cmds.push(Cmd::Media(Transport::Toggle));
        }
        if next.clicked() {
            self.music_restart_at = Some(self.t);
            self.music_seek_ui = None;
            cmds.push(Cmd::Media(Transport::Next));
        }
    }

    pub(crate) fn change_music_volume(&mut self, command: Transport, cmds: &mut Vec<Cmd>) {
        let Some((volume, _)) = self.music_volume_ui else {
            return;
        };
        let next = match command {
            Transport::SetVolume(v) => (v, false),
            Transport::SetMute(muted) => (volume, muted),
            _ => return,
        };
        if self.music_volume_ui == Some(next) {
            return;
        }
        self.music_volume_ui = Some(next);
        self.music_volume_quiet_until = self.t + 0.9;
        cmds.push(Cmd::MusicVolume(command, self.media.source.clone()));
    }

    pub(crate) fn music_volume_bounds(&self) -> Rect {
        MUSIC_VOLUME_RECT
    }

    pub(crate) fn draw_music_volume(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let ctx = c.ui.ctx();
        let placed = self.music_volume_bounds();
        let bounds = MUSIC_VOLUME_RECT;
        let panel = c.rect(placed.min.x, placed.min.y, placed.width(), placed.height());
        let trigger = if self.media.is_music() && !self.show_lyrics {
            c.rect(370., 93., 30., 30.)
        } else {
            c.rect(354.0, 106.0, 26.0, 24.0)
        };
        if self.music_volume_open
            && ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !panel.contains(p) && !trigger.contains(p))
            })
        {
            self.music_volume_open = false;
        }
        let a = ctx.animate_bool_with_time(egui::Id::new("music-volume-open"), self.music_volume_open, 0.12);
        let Some((volume, muted)) = self.music_volume_ui else {
            return;
        };
        if a < 0.01 {
            return;
        }
        let popup = c
            .shifted(placed.min.x - bounds.min.x, placed.min.y - bounds.min.y)
            .faded(a);
        let popup = if self.music_volume_open {
            popup
        } else {
            popup.ghost()
        };
        // 浮条最后绘制并占据整块命中区域，防止点击穿到后面的翻页按钮。
        popup.hit(
            bounds.min.x,
            bounds.min.y,
            bounds.width(),
            bounds.height(),
            "m-volume-surface",
        );
        popup.fill(
            bounds.min.x,
            bounds.min.y,
            bounds.width(),
            bounds.height(),
            12.0,
            Color32::from_gray(36),
        );
        popup.stroke(
            bounds.min.x,
            bounds.min.y,
            bounds.width(),
            bounds.height(),
            12.0,
            1.0,
            Color32::from_gray(60),
        );
        let track = popup.hit_drag(351.0, 27.0, 32.0, 54.0, "m-volume-track");
        let mut command = None;
        if popup.live && (track.clicked() || track.dragged() || track.is_pointer_button_down_on()) {
            if let Some(pointer) = track.interact_pointer_pos() {
                command = Some(Transport::SetVolume(
                    ((75.0 - popup.to_local(pointer).y) / 43.0 * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u32,
                ));
            }
        } else if popup.live && panel.contains(ctx.pointer_hover_pos().unwrap_or(Pos2::ZERO)) {
            let delta = ctx.input(|i| i.raw_scroll_delta.y);
            if delta.abs() > 0.5 {
                command = Some(Transport::SetVolume(
                    (volume as f32 + delta / 120.0 * 4.0).round().clamp(0.0, 100.0) as u32,
                ));
            }
        }
        let mute = popup
            .hit(353.0, 82.0, 28.0, 20.0, "m-volume-mute")
            .on_hover_text(if muted {
                crate::tr!("恢复音乐音量", "Unmute music")
            } else {
                crate::tr!("静音音乐，保留当前音量", "Mute music and keep the volume level")
            });
        let (hover, press) = popup.hover_t(&mute);
        if popup.live && mute.clicked() {
            command = Some(Transport::SetMute(!muted));
        }
        if let Some(command) = command {
            self.change_music_volume(command, cmds);
        }
        let (volume, muted) = self.music_volume_ui.unwrap_or((volume, muted));
        let ink = if muted { theme::GRAY } else { theme::WHITE };
        popup.centered_text(
            367.0,
            20.0,
            &format!("{volume}%"),
            10.5,
            W::Semibold,
            ink,
            H::Center,
        );
        popup.fill(364.5, 32.0, 5.0, 43.0, 2.5, Color32::from_gray(68));
        let head = 75.0 - 43.0 * volume as f32 / 100.0;
        if volume > 0 {
            popup.fill(364.5, head, 5.0, (75.0 - head).max(2.5), 2.5, ink);
        }
        popup.circle(367.0, head, if track.dragged() { 5.5 } else { 4.5 }, ink);
        popup.fill(
            353.0,
            82.0,
            28.0,
            20.0,
            6.0,
            paint::mix(theme::BTN, theme::BTN_HOVER, if muted { 1.0 } else { hover }),
        );
        let label = if muted {
            crate::tr!("恢复", "Unmute")
        } else {
            crate::tr!("静音", "Mute")
        };
        let label_size = 9.5 * (24.0 / popup.text_w(label, 9.5, W::Semibold)).min(1.0);
        popup.scaled(367.0, 92.0, 1.0 - 0.06 * press).centered_text(
            367.0,
            92.0,
            label,
            label_size,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
    }
}
