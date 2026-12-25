//! Smooth transitions between album colors.
use eframe::egui::{Color32, ColorImage};

/// 换曲时底色交叉淡入的时长（秒）。
const TINT_FADE: f64 = 0.45;
pub const NEUTRAL: [f32; 3] = [0.62, 0.66, 0.74];

/// A real swatch from the visible square, sampled once per image, never per frame.
/// Keep competing hues separate so a warm cover on blue does not turn grey.
#[derive(Clone, Copy)]
pub(crate) struct ProgressTint {
    pub dark: Color32,
    pub light: Color32,
    pub on_album: Color32,
}

impl ProgressTint {
    pub fn sample(image: &ColorImage) -> Option<Self> {
        let [w, h] = image.size;
        let side = w.min(h);
        let samples = side.min(24);
        let mut hues = [[0.0_f32; 4]; 12];
        for y in 0..samples {
            for x in 0..samples {
                let at = |i: usize| (2 * i + 1) * side / (2 * samples);
                let p = image[((w - side) / 2 + at(x), (h - side) / 2 + at(y))];
                if p.a() < 160 { continue; }
                let [r, g, b, _] = p.to_array().map(f32::from);
                let hi = r.max(g).max(b);
                let delta = hi - r.min(g).min(b);
                if hi < 35.0 || delta < 18.0 { continue; }
                let hue = if hi == r { (g - b) / delta }
                    else if hi == g { 2.0 + (b - r) / delta }
                    else { 4.0 + (r - g) / delta };
                let bin = (2.0 * hue).round().rem_euclid(12.0) as usize;
                let weight = delta.sqrt();
                for (total, value) in hues[bin].iter_mut().zip([r, g, b, 1.0]) {
                    *total += weight * value;
                }
            }
        }
        let (i, bin) = hues.iter().enumerate().max_by(|a,b| a.1[3].total_cmp(&b.1[3]))?;
        if bin[3] == 0.0 { return None; }
        // Let nearby cover hues soften a highly saturated accent without
        // averaging opposing colors into grey. Only run when artwork changes.
        let mut chroma = *bin;
        for j in [(i+11)%12, (i+1)%12] {
            for (v, a) in chroma.iter_mut().zip(hues[j]) { *v += 0.35*a; }
        }
        let [r,g,b] = [chroma[0],chroma[1],chroma[2]].map(|v|v/chroma[3]);
        let gray=0.299*r + 0.587*g + 0.114*b;
        let spread=r.max(g).max(b)-r.min(g).min(b);
        let chroma=(105.0/spread.max(1.0)).min(0.82);
        // Give bright orange and lime the same restrained luminance range
        // as indigo. Never increase the accent to compensate for the rail.
        let tone=|target:f32| {
            let shade=|center:f32| [r,g,b].map(|v|(center+(v-gray)*chroma).clamp(18.,232.));
            let (mut low,mut high)=(0.,255.);
            for _ in 0..10 {
                let mid=(low+high)*0.5;
                let rgb=shade(mid).map(|v|v/255.);
                if crate::glass::rel_luminance(rgb)<target {low=mid;} else {high=mid;}
            }
            let [r,g,b]=shade((low+high)*0.5).map(|v|v.round() as u8);
            Color32::from_rgb(r,g,b)
        };
        Some(Self {
            dark: tone(0.29+0.000155*gray),
            light: tone(0.082+0.000087*gray),
            on_album: tone(0.33+0.000135*gray),
        })
    }

    /// Keep the unplayed rail opaque so the varying album gradient cannot
    /// wash out the boundary. The warm/cool cast is shared with the fill.
    pub fn rail(ink:Color32,dark:bool,album:bool)->Color32 {
        if album {
            // A recessed rail remains visible on a muted sleeve without a white
            // highlight or separate end marker. Plain black uses a raised rail.
            crate::paint::mix(Color32::from_gray(2),ink,0.048)
        } else {
            crate::paint::mix(Color32::from_gray(if dark {22}else{237}),ink,0.17)
        }
    }

}

pub struct Fluid {
    t: f64,
    /// 交叉淡入的两端：`tint_from → tint_to`，`tint_at` 为起点。
    tint_from: [f32; 3],
    tint_to: [f32; 3],
    tint_at: f64,
}

impl Default for Fluid {
    fn default() -> Self {
        Self {
            t: 0.0,
            tint_from: NEUTRAL,
            tint_to: NEUTRAL,
            tint_at: f64::NEG_INFINITY,
        }
    }
}

impl Fluid {
    /// 中性色（音乐停止时淡回的颜色）。
    pub fn neutral() -> [f32; 3] {
        NEUTRAL
    }
    pub fn advance(&mut self, t: f64) {
        self.t = t;
    }
    pub fn set_tint(&mut self, rgb: [f32; 3]) {
        if rgb == self.tint_to {
            return;
        }
        self.tint_from = self.tint_now();
        self.tint_to = rgb;
        self.tint_at = self.t;
    }

    /// 当前封面主色（向白色提亮 `to_white`），供进度条追光等元素共用，
    /// 这样换歌时界面上的光会跟着一起换色，整体才协调。
    pub fn tint_color(&self, to_white: f32) -> Color32 {
        let c = self.tint_now();
        let k = to_white.clamp(0.0, 1.0);
        let q = |v: f32| ((v + (1.0 - v) * k) * 255.0).clamp(0.0, 255.0) as u8;
        Color32::from_rgb(q(c[0]), q(c[1]), q(c[2]))
    }

    /// 当前应当显示的封面主色。
    pub fn tint_now(&self) -> [f32; 3] {
        let u = ((self.t - self.tint_at) / TINT_FADE).clamp(0.0, 1.0) as f32;
        let e = 1.0 - (1.0 - u).powi(3);
        let mut out = [0.0; 3];
        for i in 0..3 {
            out[i] = self.tint_from[i] + (self.tint_to[i] - self.tint_from[i]) * e;
        }
        out
    }
    pub fn animating(&self) -> bool {
        (self.t - self.tint_at) < TINT_FADE
    }

    // ---------- 取色 ----------

    /// 从封面图取一个「不太脏」的主色：暗部和低饱和像素权重更低，
    /// 取完再把明度归一，保证淡彩看得见但不会变成霓虹。
    pub fn tint_from_image(image: &ColorImage) -> [f32; 3] {
        let [w, h] = image.size;
        if w == 0 || h == 0 {
            return NEUTRAL;
        }
        let step = (w.min(h) / 16).max(1);
        let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut y = 0;
        while y < h {
            let mut x = 0;
            while x < w {
                let p = image.pixels[y * w + x];
                let (rr, gg, bb) = (p.r() as f32 / 255.0, p.g() as f32 / 255.0, p.b() as f32 / 255.0);
                let mx = rr.max(gg).max(bb);
                let mn = rr.min(gg).min(bb);
                let sat = if mx > 0.001 { (mx - mn) / mx } else { 0.0 };
                let wgt = (0.25 + sat) * (0.30 + mx);
                r += rr * wgt;
                g += gg * wgt;
                b += bb * wgt;
                n += wgt;
                x += step;
            }
            y += step;
        }
        if n <= 0.0 {
            return NEUTRAL;
        }
        normalize([r / n, g / n, b / n])
    }

    /// 没有封面时的兜底色：去饱和的标题哈希色，只作很淡的暗示。
    pub fn tint_from_title(title: &str) -> [f32; 3] {
        if title.trim().is_empty() {
            return NEUTRAL;
        }
        let mut h: u32 = 2166136261;
        for b in title.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(16777619);
        }
        normalize(hsv((h % 360) as f32, 0.30, 0.92))
    }
}

/// 把颜色归一：最大分量抬到 0.9，避免深色封面把淡彩压没。
fn normalize(c: [f32; 3]) -> [f32; 3] {
    let mx = c[0].max(c[1]).max(c[2]).max(1e-3);
    let k = 0.90 / mx;
    [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)]
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_of(color: Color32) -> ColorImage {
        ColorImage {
            size: [8, 8],
            pixels: vec![color; 64],
        }
    }

    #[test]
    fn tint_from_image_ignores_dark_borders() {
        let mut img = image_of(Color32::from_rgb(0, 0, 0));
        for y in 2..6 {
            for x in 2..6 {
                img.pixels[y * 8 + x] = Color32::from_rgb(220, 60, 90);
            }
        }
        let t = Fluid::tint_from_image(&img);
        assert!(t[0] > t[1] && t[0] > t[2], "主色应当偏红：{t:?}");
    }
}
