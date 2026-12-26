//! The expanded player's mode control. Paint the underlying card as a ghost
//! while the picker is up so an item can never seek, mute, or drag the island.
use super::*;
use crate::smtc::{ModeChange, PlaybackModes, Repeat};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct ModeMenu {
    #[cfg(windows)]
    pub(crate) queue: super::queue_controls::QueueMenu,
    panel: bool,
    full: bool,
    opened_at: f64,
    focus: Option<usize>,
    pending: Option<Pending>,
    failed_until: f64,
    // Change the interaction IDs as soon as the destination or its controls
    // change, including between pointer-down and pointer-up.
    pub(crate) epoch: u64,
}

struct Pending {
    change: ModeChange,
    deadline: f64,
    result: Option<Receiver<bool>>,
}

impl ModeMenu {
    pub(crate) fn panel(&self) -> bool {
        #[cfg(windows)]
        if self.queue.open == Some(false) {
            return true;
        }
        self.panel
    }
    pub(crate) fn full(&self) -> bool {
        #[cfg(windows)]
        if self.queue.open == Some(true) {
            return true;
        }
        self.full
    }
    pub(crate) fn both_controls(&self, m: &PlaybackModes) -> bool {
        #[cfg(windows)]
        {
            self.queue.available() && m.available()
        }
        #[cfg(not(windows))]
        {
            let _ = m;
            false
        }
    }
    pub(crate) fn close(&mut self) {
        #[cfg(windows)]
        {
            self.queue.open = None;
        }
        self.panel = false;
        self.full = false;
        self.focus = None;
    }

    pub(crate) fn reset(&mut self) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(crate) fn update(
        &mut self,
        old: &NowPlaying,
        new: &NowPlaying,
        now: f64,
        ctx: &egui::Context,
    ) {
        if old.source != new.source || !old.modes.same_controls(&new.modes) {
            self.reset();
            return;
        }
        let Some(p) = self.pending.as_mut() else {
            return;
        };
        let failed = match p.result.as_ref().map(Receiver::try_recv) {
            Some(Ok(false) | Err(TryRecvError::Disconnected)) => true,
            Some(Ok(true)) => {
                p.result = None;
                false
            }
            _ => false,
        };
        // An accepted async request is not proof of a change. Only the
        // independent playback info snapshot can update the checkmark.
        if new.modes.confirms(p.change) {
            self.pending = None;
            self.close();
        } else if failed || now >= p.deadline {
            self.pending = None;
            self.failed_until = now + 2.0;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

impl ModeChange {
    fn label(self, dual: bool) -> &'static str {
        match self {
            ModeChange::Shuffle(false) => crate::tr!("顺序播放", "Play in Order"),
            ModeChange::Shuffle(true) => crate::tr!("随机播放", "Shuffle"),
            ModeChange::Repeat(Repeat::Off) if dual => {
                crate::tr!("不循环", "Repeat Off")
            }
            ModeChange::Repeat(Repeat::Off) => {
                crate::tr!("顺序播放", "Play in Order")
            }
            ModeChange::Repeat(Repeat::All) => crate::tr!("列表循环", "Repeat All"),
            ModeChange::Repeat(Repeat::One) => crate::tr!("单曲循环", "Repeat One"),
        }
    }
    fn selected(self, m: &PlaybackModes) -> bool {
        m.confirms(self)
    }
}

const ORDER: [ModeChange; 2] = [ModeChange::Shuffle(false), ModeChange::Shuffle(true)];
const REPEAT: [ModeChange; 3] = [
    ModeChange::Repeat(Repeat::Off),
    ModeChange::Repeat(Repeat::All),
    ModeChange::Repeat(Repeat::One),
];
const BOTH: [ModeChange; 5] = [ORDER[0], ORDER[1], REPEAT[0], REPEAT[1], REPEAT[2]];

fn items(m: &PlaybackModes) -> &'static [ModeChange] {
    match (m.can_shuffle, m.can_repeat) {
        (true, true) => &BOTH,
        (true, false) => &ORDER,
        (false, true) => &REPEAT,
        _ => &[],
    }
}

fn description(m: &PlaybackModes) -> String {
    let title = crate::tr!("播放模式", "Playback Mode");
    let dual = m.can_shuffle && m.can_repeat;
    let labels = items(m)
        .iter()
        .filter(|i| i.selected(m))
        .map(|i| i.label(dual))
        .collect::<Vec<_>>();
    if labels.is_empty() {
        title.to_owned()
    } else {
        format!("{title} · {}", labels.join(" · "))
    }
}

fn mark(c: &Card, x: f32, y: f32, item: Option<ModeChange>, ink: Color32) {
    let pen = 1.45;
    let path = |p: &[(f32, f32)]| {
        c.path(
            &p.iter()
                .map(|(dx, dy)| (x + dx, y + dy))
                .collect::<Vec<_>>(),
            pen,
            ink,
        )
    };
    match item {
        Some(ModeChange::Repeat(mode @ (Repeat::All | Repeat::One))) => {
            path(&[
                (-6., 0.5),
                (-6., -1.5),
                (-5.6, -3.),
                (-4.4, -4.),
                (-3., -4.3),
                (4.5, -4.3),
            ]);
            path(&[(2.3, -6.5), (4.8, -4.3), (2.3, -2.1)]);
            path(&[
                (6., -0.5),
                (6., 1.5),
                (5.6, 3.),
                (4.4, 4.),
                (3., 4.3),
                (-4.5, 4.3),
            ]);
            path(&[(-2.3, 6.5), (-4.8, 4.3), (-2.3, 2.1)]);
            if mode == Repeat::One {
                path(&[(-1.3, -1.), (0.2, -2.), (0.2, 2.)]);
            }
        }
        Some(ModeChange::Shuffle(true)) => {
            path(&[
                (-6.5, 4.),
                (-4.5, 4.),
                (-3., 3.4),
                (2., -3.2),
                (3.5, -4.),
                (6., -4.),
            ]);
            path(&[(-6.5, -4.), (-4.5, -4.), (-3., -3.4), (-2., -2.)]);
            path(&[(1.2, 2.), (2.2, 3.3), (3.5, 4.), (6., 4.)]);
            for d in [-1., 1.] {
                path(&[(4., 4. * d - 2.), (6.2, 4. * d), (4., 4. * d + 2.)]);
            }
        }
        Some(_) => {
            for dy in [-3.5, 3.5] {
                path(&[(-6., dy), (5.5, dy)]);
                path(&[(3.3, dy - 2.3), (5.8, dy), (3.3, dy + 2.3)]);
            }
        }
        None => {
            // No state has been reported yet. Keep the queue icon exclusive
            // to a selectable list of tracks.
            path(&[(-6., -2.), (-4., -4.), (5., -4.)]);
            path(&[(3., -6.), (5.5, -4.), (3., -2.)]);
            path(&[(6., 2.), (4., 4.), (-5., 4.)]);
            path(&[(-3., 6.), (-5.5, 4.), (-3., 2.)]);
        }
    }
}

fn spinner(c: &Card, x: f32, y: f32, now: f64) {
    let a = if motion::enabled(c.ui.ctx()) {
        (now * 6.) as f32
    } else {
        0.
    };
    c.arc(x, y, 5., a, a + 4.3, 1.5, Color32::WHITE);
}

impl App {
    pub fn mode_reply(&mut self, rx: Option<Receiver<bool>>) {
        if let Some(p) = self.mode_menu.pending.as_mut() {
            if rx.is_none() {
                p.deadline = self.t;
            }
            p.result = rx;
        }
    }

    fn choose_mode(&mut self, item: ModeChange, cmds: &mut Vec<Cmd>) {
        if self.mode_menu.pending.is_some() {
            return;
        }
        self.mode_menu.failed_until = 0.;
        if item.selected(&self.media.modes) {
            self.mode_menu.close();
            return;
        }
        if self.media.modes.allows(item) {
            self.mode_menu.pending = Some(Pending {
                change: item,
                deadline: self.t + 2.,
                result: None,
            });
            cmds.push(Cmd::Media(Transport::PlaybackMode(item)));
        }
    }

    pub(super) fn mode_control(
        &mut self,
        c: &Card,
        x: f32,
        y: f32,
        width: f32,
        full: bool,
        cmds: &mut Vec<Cmd>,
    ) {
        #[cfg(windows)]
        if !self.mode_menu.panel && !self.mode_menu.full {
            let qx = if full {
                371.
            } else if !self.media.modes.available() {
                x
            } else if self.show_lyrics {
                x - 27.
            } else {
                x + 26.
            };
            self.queue_button(c, qx, y, full);
        }
        let m = &self.media.modes;
        if !self.media.is_music() || !m.available() {
            return;
        }
        let ctx = c.ui.ctx();
        let r = if full { 21. } else { 12. };
        let open = if full {
            self.mode_menu.full
        } else {
            self.mode_menu.panel
        };
        let button = c
            .hit(
                x - r,
                y - r,
                2. * r,
                2. * r,
                ("m-mode", self.mode_menu.epoch),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let shuffle = m.can_shuffle && m.shuffle == Some(true);
        let repeat = m.can_repeat && matches!(m.repeat, Some(Repeat::All | Repeat::One));
        let item = if shuffle {
            Some(ORDER[1])
        } else if repeat || !m.can_shuffle {
            REPEAT.iter().find(|i| i.selected(m)).copied()
        } else {
            ORDER.iter().find(|i| i.selected(m)).copied()
        };
        let active = repeat || shuffle;
        let ink = Color32::from_white_alpha(if button.hovered() || open || active {
            255
        } else {
            172
        });
        let glyph = c.scaled(x, y, if full { 1.45 } else { 1. });
        if open || button.hovered() || button.has_focus() {
            c.circle(
                x,
                y,
                r,
                Color32::from_white_alpha(if open { 43 } else { 25 }),
            );
        }
        if self.mode_menu.pending.is_some() && !open {
            spinner(&glyph, x, y, self.t);
        } else {
            mark(&glyph, x, y, item, ink);
            if active {
                glyph.circle(x, y + 9., 1.3, ink);
            }
            if shuffle && repeat {
                let label = if m.repeat == Some(Repeat::One) {
                    "1"
                } else {
                    "↻"
                };
                glyph.circle(x + 7., y + 4.5, 5., Color32::from_gray(32));
                glyph.centered_text(x + 7., y + 4.5, label, 9., W::Semibold, ink, H::Center);
            }
        }
        if !c.live {
            return;
        }
        let clicked = button.clicked();
        button.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                crate::tr!("播放模式", "Playback Mode"),
            )
        });
        if button.hovered() && !open {
            button.on_hover_text(description(m));
        }
        if clicked {
            if open {
                self.mode_menu.close();
                return;
            }
            if self.mode_menu.pending.is_some() {
                return;
            }
            self.music_volume_open = false;
            if m.can_shuffle && !m.can_repeat {
                if let Some(active) = m.shuffle {
                    self.choose_mode(ORDER[usize::from(!active)], cmds);
                    ctx.request_repaint();
                    return;
                }
            }
            self.mode_menu.panel = !full;
            self.mode_menu.full = full;
            self.mode_menu.opened_at = self.t;
            self.mode_menu.focus = None;
            ctx.request_repaint();
            // Do not interpret this release as an outside click.
            return;
        }
        if self.mode_menu.panel && !full || self.mode_menu.full && full {
            self.mode_picker(c, x, y - r - 4., width, cmds);
        } else if self.t < self.mode_menu.failed_until {
            let label = crate::tr!("未切换，请重试", "Couldn’t change. Try again.");
            let w = c.text_w(label, 12., W::Regular) + 24.;
            let left = (x - w * 0.5).clamp(8., width - w - 8.);
            c.fill(left, y - r - 34., w, 28., 10., Color32::from_gray(36));
            c.centered_text(
                left + w * 0.5,
                y - r - 20.,
                label,
                12.,
                W::Regular,
                Color32::WHITE,
                H::Center,
            );
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                self.mode_menu.failed_until - self.t,
            ));
        }
    }

    fn mode_picker(&mut self, base: &Card, x: f32, bottom: f32, width: f32, cmds: &mut Vec<Cmd>) {
        let m = &self.media.modes;
        let options = items(m);
        let ctx = base.ui.ctx();
        let dual = options.len() == 5;
        let t = if motion::enabled(ctx) {
            ((self.t - self.mode_menu.opened_at) / 0.12).clamp(0., 1.) as f32
        } else {
            1.
        };
        if t < 1. {
            ctx.request_repaint();
        }
        let c = base.faded(t);
        let col = options
            .iter()
            .map(|i| c.text_w(i.label(dual), 12., W::Regular) + 51.)
            .fold(104.0_f32, f32::max)
            .ceil();
        let w = col * if dual { 2. } else { 1. } + 8.;
        let h = options.len().min(3) as f32 * 24. + 8.;
        let inset: f32 = if !self.mode_menu.full && !self.settings.player.hide_cover {
            if self.show_lyrics {
                186.
            } else {
                136.
            }
        } else {
            8.
        };
        let left = (x - w * 0.5).clamp(inset.min(width - w - 8.), width - w - 8.);
        let top = bottom - h;
        let area = c.rect(left, top, w, h);
        if ctx.input(|i| {
            i.pointer.any_click() && i.pointer.interact_pos().is_none_or(|p| !area.contains(p))
        }) {
            self.mode_menu.close();
            ctx.request_repaint();
            return;
        }
        c.fill(left, top + 2., w, h, 10., Color32::from_black_alpha(60));
        c.fill(left, top, w, h, 10., Color32::from_rgb(28, 28, 30));
        c.stroke(left, top, w, h, 10., 0.8, Color32::from_white_alpha(42));
        if dual {
            c.seg(
                (left + 4. + col, top + 9.),
                (left + 4. + col, bottom - 9.),
                0.75,
                Color32::from_white_alpha(40),
            );
        }
        let mut pick = None;
        let busy = self.mode_menu.pending.is_some();
        if !busy {
            use egui::Key::*;
            for key in [ArrowDown, ArrowUp, ArrowLeft, ArrowRight, Enter] {
                if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    continue;
                }
                let current = self.mode_menu.focus.unwrap_or(0);
                let next = match key {
                    ArrowDown if self.mode_menu.focus.is_none() => 0,
                    ArrowUp => (current + options.len() - 1) % options.len(),
                    ArrowLeft if dual => current.saturating_sub(2).min(1),
                    ArrowRight if dual => {
                        if current < 2 {
                            current + 2
                        } else {
                            current
                        }
                    }
                    Enter => {
                        pick = Some(options[current]);
                        current
                    }
                    _ => (current + 1) % options.len(),
                };
                self.mode_menu.focus = Some(next);
            }
        }
        for (index, &item) in options.iter().enumerate() {
            let right = dual && index >= 2;
            let px = left + 4. + if right { col } else { 0. };
            let py = top + 4. + (if right { index - 2 } else { index }) as f32 * 24.;
            let hit = c.hit(
                px,
                py,
                col,
                24.,
                ("m-mode-choice", self.mode_menu.epoch, index),
            );
            let selected = item.selected(m);
            let pending = self
                .mode_menu
                .pending
                .as_ref()
                .is_some_and(|p| item == p.change);
            let focused = self.mode_menu.focus == Some(index);
            if (hit.hovered() || focused) && !busy {
                c.fill(
                    px + 1.,
                    py,
                    col - 2.,
                    24.,
                    6.,
                    Color32::from_white_alpha(27),
                );
                if focused {
                    c.stroke(
                        px + 1.,
                        py,
                        col - 2.,
                        24.,
                        6.,
                        1.,
                        Color32::from_white_alpha(125),
                    );
                }
            }
            let ink = Color32::from_white_alpha(if busy && !pending {
                140
            } else if selected {
                255
            } else {
                222
            });
            let cx = px + 14.;
            let cy = py + 12.;
            mark(&c.scaled(cx, cy, 0.87), cx, cy, Some(item), ink);
            c.centered_text(
                px + 27.,
                cy,
                item.label(dual),
                12.,
                W::Regular,
                ink,
                H::Left,
            );
            let status = px + col - 13.;
            if pending {
                spinner(&c, status, cy, self.t);
            } else if selected {
                c.path(
                    &[
                        (status - 4., cy),
                        (status - 1.5, cy + 2.8),
                        (status + 4., cy - 3.),
                    ],
                    1.6,
                    ink,
                );
            }
            hit.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::RadioButton,
                    !busy,
                    selected,
                    item.label(dual),
                )
            });
            if !busy
                && hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                pick = Some(item);
            }
        }
        if self.t < self.mode_menu.failed_until {
            // Use the vacant cell next to Repeat One in a two-column menu.
            let label = if dual {
                crate::tr!("未切换，请重试", "Try again")
            } else {
                crate::tr!("未切换，请重试", "Change failed")
            };
            let len = c.text_w(label, 11., W::Regular) + 16.;
            let (bx, by) = if dual {
                (left + 4. + (col - len) * 0.5, top + 52.)
            } else if left > len + 10. {
                (left - len - 4., top)
            } else {
                ((left + w + 4.).min(width - len - 6.), top)
            };
            if !dual {
                c.fill(bx, by, len, 24., 8., Color32::from_gray(40));
            }
            c.centered_text(
                bx + len * 0.5,
                by + 12.,
                label,
                11.,
                W::Regular,
                Color32::from_rgb(255, 174, 139),
                H::Center,
            );
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                self.mode_menu.failed_until - self.t,
            ));
        }
        if let Some(item) = pick {
            self.choose_mode(item, cmds);
            ctx.request_repaint();
        }
    }
}
