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
    pub(super) fn side_music_capsule(&self, c: &Card, w: f32, h: f32) {
        if w < 20.0 || h < 40.0 || c.s <= 0.0 { return; }
        let cx = w * 0.5;
        let idle = self.media.title.trim().is_empty();
        let motion = motion::enabled(c.ui.ctx());
        let accent = Color32::from_rgb(92,207,196);
        let pos = self.music_seek_ui.as_ref()
            .filter(|(_, title)| self.t < self.music_seek_quiet_until && title == &self.media.title)
            .map_or(self.media.position, |(p, _)| *p).max(0.0) as f32;
        // A square must clear the arc at both top corners of a vertical pill.
        let pad=if self.rounded_music_capsule(){8.0}else{0.0};
        let inner=c.shifted(0.0,pad);
        let c=&inner;
        let h=h-2.0*pad;
        let art = c.scaled(cx, 28.0, (w / 56.0).min(1.0));
        self.island_cover(&art, cx - 21.0, 7.0, 42.0);
        if !idle && self.settings.player.progress && self.media.duration > 0.0 {
            let fraction = (pos / self.media.duration as f32).clamp(0.0, 1.0);
            let length=(h-101.).max(0.);
            let track_x=if self.dock()==model::Dock::Left {4.}else{w-6.};
            c.fill(track_x,61.,2.,length,1.,Color32::from_white_alpha(40));
            if fraction>0. { c.fill(track_x,61.,2.,length*fraction,1.,accent); }
        }

        if idle {
            c.centered_text(cx, 72.0, crate::tr!("音乐", "Music"), 13.0, W::Semibold, theme::GRAY, H::Center);
        } else if h >= 120.0 {
            self.side_caption(c, w, h, motion, accent);
        }

        if !idle { self.island_meter(c,cx,h-22.,1.12); }
    }

    fn side_caption(&self, c: &Card, w: f32, h: f32, motion: bool, accent: Color32) {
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
            let g = c.galley(word, size, W::Semibold, Color32::PLACEHOLDER);
            let extent = if rotate { g.size().x / c.s + 1.0 } else { 18.0 };
            runs.push((start, word, rotate, g, length, extent));
            length += extent;
        }

        // Map timed source byte ranges to the measured vertical advances, including mixed scripts.
        let now = self.lyric_position();
        let top = 61.0;
        let view = h - top - 40.0;
        let mut edge = 0.0;
        if let Some(((index, _), lyrics)) = lyric.zip(self.ly.lyrics.as_ref()) {
            let line = &lyrics.lines[index];
            if line.spans.is_empty() {
                let end = lyrics.line_end(index, self.media.duration as f32);
                let span = (end - line.t).max(0.1).min(1.0 + length / 30.0);
                edge = length * ((now - line.t) / span).clamp(0.0, 1.0);
            } else {
                let trim = line.text.len() - line.text.trim_start().len();
                let at = |byte: usize| {
                    let b = byte.saturating_sub(trim);
                    let i = runs.partition_point(|(start, word, ..)| start + word.len() <= b);
                    let Some((start, word, _, _, y, extent)) = runs.get(i) else { return length; };
                    let n = word.get(..b.saturating_sub(*start)).unwrap_or("").chars().count();
                    y + extent * n as f32 / word.chars().count() as f32
                };
                let ms = now * 1000.0;
                let i = line.spans.partition_point(|s| s.start_ms as f32 <= ms);
                if i > 0 {
                    let s = &line.spans[i - 1];
                    let t = (ms - s.start_ms as f32) / s.end_ms.saturating_sub(s.start_ms).max(1) as f32;
                    edge = lerp(at(s.from), at(s.to), t.min(1.0));
                }
            }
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
                column.painter.add(shape(if highlight { theme::GRAY } else { theme::WHITE }));
            }
            if highlight && edge > y {
                column.clipped(0.0, top, w, (origin + edge - top).max(0.0)).painter.add(shape(accent));
            }
        }
    }
}
