//! Collapsed side view. All distances are in Card coordinates.
use super::*;
use std::f32::consts::FRAC_PI_2;

fn upright(ch: char) -> bool {
    matches!(ch as u32, 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff
        | 0xff01..=0xffef | 0x1f000..=0x1faff | 0x20000..=0x323af)
}

// Keep each Latin word in one galley, including apostrophes and hyphens.
fn next_run(text: &str) -> (&str, bool) {
    let first = text.chars().next().unwrap();
    if upright(first) || first.is_whitespace() {
        return (&text[..first.len_utf8()], false);
    }
    let stop = text.find(|c: char| upright(c) || c.is_whitespace()).unwrap_or(text.len());
    let word = &text[..stop];
    let number = word.len() <= 3 && word.bytes().all(|b| b.is_ascii_digit());
    (word, !number)
}

impl App {
    pub(super) fn side_music_capsule(&mut self, c: &Card, w: f32, h: f32, cmds: &mut Vec<Cmd>) {
        if w < 20.0 || h < 40.0 || c.s <= 0.0 { return; }
        let cx = w * 0.5;
        let idle = self.media.title.trim().is_empty();
        let motion = motion::enabled(c.ui.ctx());
        let accent = theme::WHITE;
        let pos = self.music_seek_ui.as_ref()
            .filter(|(_, title)| self.t < self.music_seek_quiet_until && title == &self.media.title)
            .map_or(self.media.position, |(p, _)| *p).max(0.0) as f32;
        // A square must clear the arc at both top corners of a vertical pill.
        let pad=if self.rounded_music_capsule(){8.0}else{0.0};
        let inner=c.shifted(0.0,pad);
        let c=&inner;
        let h=h-2.0*pad;
        let top=if self.settings.player.hide_cover {18.} else {
            let art = c.scaled(cx, 28.0, (w / 56.0).min(1.0));
            self.island_cover(&art, cx - 21.0, 7.0, 42.0);
            61.
        };
        let bottom=if idle {40.}else{14.+26.*self.meter_fraction(c)};
        let view=(h-top-bottom).max(0.);
        if !idle && self.settings.player.progress && self.media.duration > 0.0 {
            let fraction = (pos / self.media.duration as f32).clamp(0.0, 1.0);
            let length=view;
            let track_x=if self.dock()==model::Dock::Left {4.}else{w-6.};
            self.paint_music_progress(c, |ink,rail| {
                c.fill(track_x,top,2.,length,1.,rail);
                if fraction>0. { c.fill(track_x,top,2.,length*fraction,1.,ink); }
            });
        }

        if idle {
            c.centered_text(cx, 72.0, crate::tr!("音乐", "Music"), 13.0, W::Semibold, theme::GRAY, H::Center);
        } else if view>=24. && self.island_interlude() && self.meter_fraction(c)>0.001 {
            let zone=Rect::from_center_size(
                egui::pos2(cx,top+view*0.5),egui::vec2((w-16.).clamp(1.,32.),view.min(138.)));
            self.interlude_bars(c,zone,true,self.meter_fraction(c));
            return;
        } else if h >= 120.0 {
            let area = self.side_caption(c, w, view, top, motion, accent);
            self.compact_lyric_hit(c, area, cmds);
        }

        if !idle { self.island_meter(c,cx,h-22.,1.12); }
    }

    fn side_caption(&self, c: &Card, w: f32, view: f32, top:f32, motion: bool, accent: Color32) -> Rect {
        let lyric = self.island_lyric();
        let text = lyric.map_or(self.media.title.trim(), |(_, text)| text);
        let mut rest = text;
        let mut runs = Vec::new();
        let mut length = 0.0;
        while !rest.is_empty() {
            let (word, rotate) = next_run(rest);
            let start = text.len() - rest.len();
            rest = &rest[word.len()..];
            if word.trim().is_empty() { length += 5.0; continue; }
            let size = if rotate || word.is_ascii() { 14.0 } else { 15.0 };
            let weight = if lyric.is_some() { self.lyric_weight() } else { W::Semibold };
            let g = c.galley(word, size, weight, Color32::PLACEHOLDER);
            let extent = if rotate { g.size().x / c.s + 1.0 } else { 18.0 };
            runs.push((start, word, rotate, g, length, extent));
            length += extent;
        }

        // Map timed source byte ranges to the measured vertical advances, including mixed scripts.
        let now = self.lyric_position();
        let mut edge = 0.0;
        if let Some(((index, _), lyrics)) = lyric.zip(self.ly.lyrics.as_ref()) {
            let line = &lyrics.lines[index];
            let trim = line.text.len() - line.text.trim_start().len();
            let at = |byte: usize| {
                let b = byte.saturating_sub(trim);
                let i = runs.partition_point(|(start, word, ..)| start + word.len() <= b);
                let Some((start, word, _, _, y, extent)) = runs.get(i) else { return length; };
                let n = word.get(..b.saturating_sub(*start)).unwrap_or("").chars().count();
                y + extent * n as f32 / word.chars().count() as f32
            };
            let time=self.sweep_time(line,now);
            edge=performance::vertical_edge(line,lyrics.line_end(index,self.media.duration as f32),time,at);
        }
        let overflow = (length - view).max(0.0);
        let offset = if !motion {
            // Step between whole-word pages without animating their positions.
            let mut page = 0.0;
            for &(_, _, _, _, y, extent) in &runs {
                if y > edge { break; }
                if y + extent > page + view { page = y; }
            }
            page
        } else if lyric.is_some() {
            (edge - view * 0.58).clamp(0.0, overflow)
        } else {
            let phase = now.max(0.0).rem_euclid(16.0);
            overflow * smoothstep(0.8, 7.0, phase.min(16.0 - phase))
        };
        let origin = top + (view - length).max(0.0) * 0.5 - offset;
        let column = c.clipped(2.0, top, w - 4.0, view);
        let highlight = lyric.is_some() && self.settings.player.highlight;
        for (_, _, rotate, g, y, extent) in runs {
            let start = origin + y;
            if start + extent <= top || start >= top + view || !g.mesh_bounds.is_positive() { continue; }
            let margin = (start - top).min(top + view - start - extent);
            if !motion && margin < -0.01 && extent <= view { continue; }
            let center = c.pos(w * 0.5, start + extent * 0.5);
            let ink = g.mesh_bounds.center();
            let (pos, angle) = if rotate {
                (center + Vec2::new(ink.y, -ink.x), FRAC_PI_2)
            } else { (center - ink.to_vec2(), 0.0) };
            let opacity = if motion && !rotate { smoothstep(-4.0, 0.0, margin) } else { 1.0 };
            let shape = |color| egui::epaint::TextShape::new(pos, g.clone(), color)
                .with_angle(angle).with_opacity_factor(opacity);
            if !highlight || edge < y + extent {
                column.painter.add(shape(if highlight { Color32::from_white_alpha((self.lyric_rest_opacity(true)*255.) as u8) } else { theme::WHITE }));
            }
            if highlight && edge > y {
                column.clipped(0.0, top, w, (origin + edge - top).max(0.0)).painter.add(shape(accent));
            }
        }
        let half = (w * 0.5 - 5.0).min(13.0);
        Rect::from_min_max(Pos2::new(w * 0.5 - half, top.max(origin)),
            Pos2::new(w * 0.5 + half, (top + view).min(origin + length)))
    }
}
