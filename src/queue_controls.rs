//! The queue shares the player card. Its rows and the controls underneath
//! never receive the same pointer release. No discovery runs on a paint thread.
use super::*;
use crate::smtc::play_queue::{self, List, Refresh};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

struct Pending {
    from: u64,
    to: u64,
    deadline: f64,
    sent: Option<Receiver<bool>>,
}

#[derive(Default)]
pub(crate) struct QueueMenu {
    pub(crate) open: Option<bool>, // Some(true) is the full-screen deck
    pub(crate) list: Option<List>,
    current: std::cell::Cell<Option<(u64, usize)>>,
    check: Option<(u64, Receiver<Option<Refresh>>)>,
    next_check: f64,
    pending: Option<Pending>,
    error_until: f64,
    pub(crate) offset: usize,
    wheel: f32,
    generation: u64,
    #[cfg(test)]
    injected: bool,
}
impl QueueMenu {
    pub(crate) fn available(&self) -> bool {
        self.list.is_some()
    }
    fn active(&self, id: u64) -> Option<usize> {
        if let Some((track, index)) = self.current.get() {
            if track == id {
                return Some(index);
            }
        }
        let index = self.list.as_ref()?.find(id)?;
        self.current.set(Some((id, index)));
        Some(index)
    }
    fn replace(&mut self, list: Option<List>) {
        self.current.set(None);
        self.list = list;
        self.generation = self.generation.wrapping_add(1);
        if !self.available() {
            self.open = None;
        }
    }
    fn tick(&mut self, view: &NowPlaying, now: f64, ctx: &egui::Context) {
        let Some(id) = play_queue::source(view) else {
            *self = Self::default();
            return;
        };
        if let Some(request) = self.pending.as_mut() {
            if request.to == id {
                // A successful process launch is not a playback confirmation.
                self.pending = None;
                self.error_until = 0.;
                self.next_check = 0.;
            } else {
                let refused = match request.sent.as_ref().map(Receiver::try_recv) {
                    Some(Ok(true)) => {
                        request.sent = None;
                        false
                    }
                    Some(Ok(false) | Err(TryRecvError::Disconnected)) => true,
                    _ => false,
                };
                if refused || now > request.deadline || request.from != id {
                    self.pending = None;
                    self.error_until = now + 2.6;
                    self.next_check = 0.;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        if self.list.is_some() && self.active(id).is_none() {
            self.replace(None);
            self.next_check = 0.;
        }
        if let Some((old, rx)) = &self.check {
            let answer = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return,
            };
            if *old == id {
                match answer {
                    Some(Refresh::Replace(new)) => self.replace(Some(new)),
                    Some(Refresh::Reuse) => {}
                    None => self.replace(None),
                }
                self.next_check = now + if self.open.is_some() { 1.5 } else { 4. };
            } else {
                self.next_check = 0.;
            }
            self.check = None;
        }
        #[cfg(test)]
        if self.injected {
            return;
        }
        if now < self.next_check {
            return;
        }
        let tx_ctx = ctx.clone();
        let prior = self.list.as_ref().map(|l| l.stamp);
        let (tx, rx) = mpsc::sync_channel(1);
        self.next_check = now + 4.;
        if std::thread::Builder::new()
            .name("netease-queue-view".into())
            .spawn(move || {
                let result = play_queue::refresh(id, prior);
                if tx.send(result).is_ok() {
                    tx_ctx.request_repaint();
                }
            })
            .is_ok()
        {
            self.check = Some((id, rx));
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture(&mut self, list: List) {
        *self = Self {
            injected: true,
            ..Default::default()
        };
        self.replace(Some(list));
    }
}

fn lines(c: &Card, x: f32, y: f32, ink: Color32) {
    for dy in [-4., 0., 4.] {
        c.circle(x - 5.5, y + dy, 1.05, ink);
        c.seg((x - 2.2, y + dy), (x + 5.7, y + dy), 1.5, ink);
    }
}

impl App {
    pub fn queue_reply(&mut self, rx: Option<Receiver<bool>>) {
        if let Some(p) = self.mode_menu.queue.pending.as_mut() {
            if rx.is_none() {
                p.deadline = self.t;
            }
            p.sent = rx;
        }
    }

    pub(super) fn queue_page(
        &mut self,
        c: &Card,
        width: f32,
        height: f32,
        full: bool,
        cmds: &mut Vec<Cmd>,
    ) -> bool {
        let ctx = c.ui.ctx();
        if !full && (!self.open || self.full_player.is_some()) {
            return false;
        }
        let epoch = self.mode_menu.epoch;
        let q = &mut self.mode_menu.queue;
        if c.live {
            q.tick(&self.media, self.t, ctx);
        }
        if q.open != Some(full) {
            return false;
        }
        let Some(id) = play_queue::source(&self.media) else {
            q.open = None;
            return false;
        };
        let Some(list) = &q.list else {
            q.open = None;
            return false;
        };
        let Some(active) = q.active(id) else {
            q.open = None;
            return false;
        };
        let len = list.rows.len();
        let view = c.rect(0., 0., width, height);
        if ctx.input(|i| {
            i.pointer.any_click() && i.pointer.interact_pos().is_none_or(|p| !view.contains(p))
        }) {
            q.open = None;
            ctx.request_repaint();
            return true;
        }
        let top = if full { 38. } else { 34. };
        let page = if height < 158. { 3 } else { 5 };
        let row_h = (height - top - 10.) / page as f32;
        let max_offset = len.saturating_sub(page);
        q.offset = q.offset.min(max_offset);
        let dim = Color32::from_white_alpha(163);
        let ink = Color32::WHITE;
        let accent = Color32::from_rgb(143, 222, 255);
        let cy = top * 0.5 + 1.;
        if full {
            c.fill(0., 0., width, height, 16., Color32::from_black_alpha(88));
        }
        let heading = crate::tr!("播放队列", "Play Queue");
        lines(c, 23., cy, ink);
        c.centered_text(38., cy, heading, 13., W::Semibold, ink, H::Left);
        let after = 46. + c.text_w(heading, 13., W::Semibold);
        if self.t < q.error_until {
            c.centered_text(
                after,
                cy,
                crate::tr!("未切换，请重试", "Track unchanged"),
                11.,
                W::Regular,
                Color32::from_rgb(255, 199, 113),
                H::Left,
            );
        } else {
            let text = format!("{} / {}", active + 1, len);
            c.centered_text(after, cy, &text, 11., W::Regular, dim, H::Left);
        }
        let start = q.offset;
        for (j, label) in [
            crate::tr!("上一页", "Previous page"),
            crate::tr!("下一页", "Next page"),
            crate::tr!("关闭队列", "Close queue"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = width - 82. + j as f32 * 29.;
            let enabled = match j {
                0 => q.offset > 0,
                1 => q.offset < max_offset,
                _ => true,
            };
            let b = c.hit(x - 13., cy - 13., 26., 26., ("queue-nav", epoch, j));
            if b.hovered() && enabled {
                c.circle(x, cy, 11., Color32::from_white_alpha(38));
            }
            let color = if enabled {
                ink
            } else {
                Color32::from_white_alpha(70)
            };
            if j == 2 {
                for sign in [-1., 1.] {
                    c.seg(
                        (x - 3.6, cy - 3.6 * sign),
                        (x + 3.6, cy + 3.6 * sign),
                        1.5,
                        color,
                    );
                }
            } else {
                let dy = if j == 0 { -2. } else { 2. };
                c.seg((x - 4., cy - dy), (x, cy + dy), 1.45, color);
                c.seg((x, cy + dy), (x + 4., cy - dy), 1.45, color);
            }
            if enabled {
                let b = b
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(label);
                if b.clicked() {
                    match j {
                        0 => q.offset = q.offset.saturating_sub(page),
                        1 => q.offset = (q.offset + page).min(max_offset),
                        _ => {
                            q.open = None;
                            ctx.request_repaint();
                            return true;
                        }
                    }
                }
            }
        }
        if ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| view.contains(p))) {
            q.wheel -= ctx.input(|i| i.raw_scroll_delta.y);
            if q.wheel.abs() >= 10. {
                let d = (q.wheel / 35.).round();
                let lines = if d == 0. {
                    q.wheel.signum()
                } else {
                    d.clamp(-5., 5.)
                };
                q.offset = q
                    .offset
                    .saturating_add_signed(lines as isize)
                    .min(max_offset);
                q.wheel = 0.;
            }
        }
        if start != q.offset {
            ctx.request_repaint();
        }
        c.seg(
            (15., top - 1.),
            (width - 15., top - 1.),
            0.7,
            Color32::from_white_alpha(40),
        );
        for (n, row) in list.rows.iter().enumerate().skip(q.offset).take(page) {
            let y = top + (n - q.offset) as f32 * row_h;
            let mid = y + row_h * 0.5;
            let current = row.id == id;
            let busy = q.pending.as_ref().is_some_and(|p| p.to == row.id);
            let enabled = row.enabled && !current && q.pending.is_none();
            let b = c.hit(
                10.,
                y,
                width - 20.,
                row_h,
                ("queue-track", epoch, q.generation, id, n, row.id),
            );
            let over = enabled && b.hovered();
            if current || over {
                c.fill(
                    10.,
                    y + 1.,
                    width - 20.,
                    row_h - 2.,
                    7.,
                    if current {
                        Color32::from_white_alpha(26)
                    } else {
                        Color32::from_white_alpha(23)
                    },
                );
            }
            let color = if current || row.enabled { ink } else { dim };
            if current {
                for (i, h) in [3., 6., 4., 2.].into_iter().enumerate() {
                    let x = 24. + i as f32 * 3.;
                    c.seg((x, mid - h), (x, mid + h), 1.8, accent);
                }
            } else if busy {
                let a = self.t as f32 * 5.;
                c.arc(28., mid, 5., a, a + 4.3, 1.4, ink);
            } else if over {
                c.painter.add(egui::Shape::convex_polygon(
                    vec![
                        c.pos(25., mid - 4.5),
                        c.pos(33., mid),
                        c.pos(25., mid + 4.5),
                    ],
                    ink,
                    egui::Stroke::NONE,
                ));
            } else {
                c.centered_text(
                    28.,
                    mid,
                    &format!("{}", n + 1),
                    10.,
                    W::Regular,
                    dim,
                    H::Center,
                );
            }
            let artist_start = width * 0.57;
            let title = c.fit(&row.title, 12.5, W::Semibold, artist_start - 55.);
            c.centered_text(46., mid, &title, 12.5, W::Semibold, color, H::Left);
            let artist = c.fit(&row.artist, 11., W::Regular, width - artist_start - 81.);
            c.centered_text(
                artist_start,
                mid,
                &artist,
                11.,
                W::Regular,
                if current { accent } else { dim },
                H::Left,
            );
            let time = if !row.enabled {
                crate::tr!("不可用", "N/A").into()
            } else if row.seconds > 0 {
                crate::pages::mmss(row.seconds as f64)
            } else {
                String::new()
            };
            c.centered_text(width - 24., mid, &time, 11., W::Regular, dim, H::Right);
            if enabled {
                let b = b.on_hover_cursor(egui::CursorIcon::PointingHand);
                if b.clicked() && start == q.offset {
                    if let Some(choice) = list.pick(id, n) {
                        cmds.push(Cmd::PlayFromQueue(choice));
                        q.pending = Some(Pending {
                            from: id,
                            to: row.id,
                            deadline: self.t + 5.,
                            sent: None,
                        });
                        q.error_until = 0.;
                        ctx.request_repaint();
                    }
                }
                if b.hovered() && (title != row.title || artist != row.artist) {
                    b.on_hover_text(format!("{}\n{}", row.title, row.artist));
                }
            }
        }
        if max_offset > 0 {
            let h = height - top - 12.;
            let bar = (h * page as f32 / len as f32).max(9.);
            let y = top + (h - bar) * q.offset as f32 / max_offset as f32;
            c.fill(width - 8., y, 2.5, bar, 2., Color32::from_white_alpha(105));
        }
        true
    }

    pub(super) fn queue_button(&mut self, c: &Card, x: f32, y: f32, full: bool) {
        let Some(id) = play_queue::source(&self.media) else {
            return;
        };
        let q = &self.mode_menu.queue;
        let Some(active) = q.active(id) else { return };
        let r = if full { 21. } else { 12. };
        let b = c
            .hit(
                x - r,
                y - r,
                2. * r,
                2. * r,
                ("m-queue", self.mode_menu.epoch),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("播放队列", "Play Queue"));
        if b.hovered() {
            c.circle(x, y, r, Color32::from_white_alpha(32));
        }
        lines(
            &c.scaled(x, y, if full { 1.45 } else { 1. }),
            x,
            y,
            Color32::from_white_alpha(if b.hovered() { 255 } else { 190 }),
        );
        if b.clicked() {
            self.music_volume_open = false;
            self.mode_menu.close();
            let q = &mut self.mode_menu.queue;
            q.open = Some(full);
            q.offset = active.saturating_sub(if !self.show_lyrics && !full { 1 } else { 2 });
            q.wheel = 0.;
            q.next_check = 0.;
            c.ui.ctx().request_repaint();
        }
    }
}
