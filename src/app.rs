//! Music panel, compact clock, docking and touch interaction.

#[path = "island_menu.rs"]
pub(crate) mod island_menu;
#[path = "lyric_accents.rs"]
mod lyric_accents;
#[path = "music_player.rs"]
mod music_player;
#[path = "lyric_sync.rs"]
mod lyric_sync;
#[path = "display_preview.rs"]
mod display_preview;
#[path = "card_resize.rs"]
mod card_resize;
#[path = "snap_feedback.rs"]
mod snap_feedback;
#[path = "drag_motion.rs"]
mod drag_motion;

use crate::anim::{self, lerp, smoothstep, Spring};
use crate::glass;
use crate::lyrics;
use crate::model;
use crate::paint::{self, Card, H};
use crate::shape;
use crate::smtc::{NowPlaying, Transport};
use crate::theme::{self, size, W};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::path::PathBuf;
use std::time::Duration;

// ---------- 几何（逻辑点；原版 125% 截图 ÷ 1.25） ----------
pub const PW: f32 = 419.0; // 展开面板宽
pub const PH: f32 = 140.0; // 展开面板高
pub const MUSIC_PAGE: usize = 0;

pub const BAR_W: f32 = 163.0; // 收起药丸宽
pub const BAR_H: f32 = 30.0; // 收起药丸高
pub const BAR_W_MIN: f32 = 44.0; // 极简小条
pub const BAR_H_MIN: f32 = 4.5;
const CLICK_BAR: (f32, f32) = (92.0, 20.0);
pub const FLARE: f32 = 17.6; // 顶部外翻肩宽
pub const FLARE_H: f32 = 16.0; // 外翻收敛高度
pub const RAD: f32 = 33.0; // 底部圆角
pub const WIN_W: f32 = 640.0; // 窗口（透明画布）
pub const WIN_H: f32 = 402.;
pub const PILL_GAP: f32 = 6.0;
/// 圆角矩形一圈轮廓点（顺时针、首尾闭合），用于沿胶囊外形逐段着色。
fn round_rect_points(r: Rect, radius: f32) -> Vec<Pos2> {
    let radius = radius.min(r.width().min(r.height()) * 0.5).max(0.0);
    let corners = [
        (Pos2::new(r.right() - radius, r.top() + radius), -90.0f32),
        (Pos2::new(r.right() - radius, r.bottom() - radius), 0.0),
        (Pos2::new(r.left() + radius, r.bottom() - radius), 90.0),
        (Pos2::new(r.left() + radius, r.top() + radius), 180.0),
    ];
    let mut points = Vec::with_capacity(4 * 9 + 1);
    for (c, a0) in corners {
        for i in 0..=8 {
            let a = (a0 + 90.0 * i as f32 / 8.0).to_radians();
            points.push(c + Vec2::new(a.cos(), a.sin()) * radius);
        }
    }
    points.push(points[0]);
    points
}

fn pill_shadow(painter: &egui::Painter, rect: Rect, radius: f32, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    for (grow, a) in [(10.0f32, 0.035f32), (6.5, 0.05), (3.5, 0.07), (1.5, 0.09)] {
        let r = Rect::from_min_max(
            rect.min - Vec2::new(grow * 0.6, grow * 0.3),
            rect.max + Vec2::new(grow * 0.6, grow),
        );
        painter.rect_filled(
            r,
            radius + grow * 0.8,
            Color32::from_black_alpha((255.0 * a * strength) as u8),
        );
    }
}
/// 移开后等待多久开始收起；这段时间内回来不会收。
const LEAVE_DELAY: f64 = 0.12;

const SWELL: (f32, f32) = (1.075, 1.13);
// 展开：欠阻尼，末段约 5% 过冲后回落；高度略软于宽度，像「垂落」下来。
const OPEN_W: (f32, f32) = (330.0, 0.70);
const OPEN_H: (f32, f32) = (290.0, 0.74);
// 收起：临界阻尼，约 0.18 s 干净收回，无回弹。
const CLOSE: (f32, f32) = (620.0, 1.0);
/// 跟随鼠标换屏后从细线弹回：胶囊悬空，回弹多一点；刘海贴边，轻微过冲即止。
const ARRIVE_PILL: (f32, f32) = (300.0, 0.62);
const ARRIVE_NOTCH: (f32, f32) = (420.0, 0.78);
const SWELL_K: (f32, f32) = (420.0, 0.8);

/// 手指点按展开或触摸操作后保持的时长：抬手后光标可能停在原地，先别急着收起。
const TOUCH_HOLD: f64 = 3.0;
/// 触摸收起后，指针要在岛外连续稳定停留这么久才重新允许悬停展开（秒），避开触摸残留光标的延迟落点。
const TOUCH_HOVER_GUARD_RELEASE: f64 = 0.25;

pub struct Options {
    /// 是否联网查歌词（录制/测试时关掉）。
    pub fetch_lyrics: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self { fetch_lyrics: true }
    }
}
#[derive(Clone, Default)]
pub struct Env {
    pub t: f64,
    pub interaction_interval: Duration,
    pub clock: String,
    pub cursor: Option<Pos2>,
    pub desktop_cursor: Option<(i32, i32)>,
    pub cancel_position_drag: bool,
    pub primary_down: Option<bool>,
    pub screen_locked: bool,
    pub fullscreen_hidden: bool,
    pub media: NowPlaying,
    pub screen: Option<Rect>,
    pub opaque_surface: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Media(Transport),
    IslandMenu(Option<(i32, i32)>),
    QuitIsland,
    OpenMusicPlayer(String),
    #[cfg(windows)]
    PlayFromQueue(crate::smtc::play_queue::Selection),
    Open(PathBuf),
    SetAutostart(bool),
    MusicVolume(Transport, String),
    RestartApp,
}
#[derive(Clone, Debug, PartialEq)]
pub enum GlassShape {
    /// 任意闭合轮廓。
    Outline(Vec<Pos2>),
    /// 岛体 / 通知胶囊：顶部外翻肩部 + 竖直侧边 + 底部圆角（参数同 `shape::fill`）。
    Notch {
        rect: Rect,
        flare: f32,
        flare_h: f32,
        radius: f32,
    },
    /// 停靠在左右边缘的岛体：肩部沿屏幕边缘展开（参数同 `shape::fill_docked`）。
    Docked {
        rect: Rect,
        dock: model::Dock,
        flare: f32,
        flare_h: f32,
        radius: f32,
    },
    /// 圆角矩形（通知详情、提示、浮动确认）。
    Round(Rect, f32),
}

impl GlassShape {
    /// 闭合轮廓（逻辑点）；窗口区域按它裁剪。
    pub fn outline(&self) -> Vec<Pos2> {
        match self {
            Self::Outline(points) => points.clone(),
            Self::Notch {
                rect,
                flare,
                flare_h,
                radius,
            } => shape::outline(*rect, *flare, *flare_h, *radius),
            Self::Docked {
                rect,
                dock,
                flare,
                flare_h,
                radius,
            } => shape::outline_docked(*rect, *dock, *flare, *flare_h, *radius),
            Self::Round(r, radius) => shape::outline(*r, 0.0, 0.5, *radius),
        }
    }
}

/// 一块系统模糊：物理像素的窗口坐标与圆角半径（0 = 直角）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurPiece {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

/// 把毛玻璃轮廓拆成合成引擎能直接表达的圆角矩形块：
/// 主体向上多延伸一个圆角半径，让顶部两角落在窗口外，只留下底部圆角；
/// 外翻的肩部按物理像素逐行拼出（相邻同宽的行合并），边缘误差不超过半个像素。
pub fn blur_pieces(shapes: &[GlassShape], ppp: f32) -> Vec<BlurPiece> {
    let mut out = Vec::new();
    for shape in shapes {
        match shape {
            GlassShape::Docked {
                rect,
                dock,
                flare,
                flare_h,
                radius,
            } => {
                if rect.width() <= 0.0 || rect.height() <= 0.0 {
                    continue;
                }
                // 在贴顶坐标系里按刘海拆块，再把每块映射到当前停靠边。
                let (map, frame) = shape::EdgeMap::of(*rect, *dock);
                let mut pieces = blur_pieces(
                    &[GlassShape::Notch {
                        rect: frame,
                        flare: *flare,
                        flare_h: *flare_h,
                        radius: *radius,
                    }],
                    ppp,
                );
                let anchor = map.apply(Pos2::ZERO);
                let edge = (anchor.x * ppp).round();
                for p in &mut pieces {
                    let (x, y, w, h) = (p.x, p.y, p.w, p.h);
                    if *dock == model::Dock::Bottom {
                        p.y = (anchor.y * ppp).round() - y - h;
                        continue;
                    }
                    *p = BlurPiece {
                        x: if *dock == model::Dock::Left {
                            edge + y
                        } else {
                            edge - y - h
                        },
                        y: x,
                        w: h,
                        h: w,
                        radius: p.radius,
                    };
                }
                out.extend(pieces);
            }
            GlassShape::Notch {
                rect,
                flare,
                flare_h,
                radius,
            } => {
                if rect.width() <= 0.0 || rect.height() <= 0.0 {
                    continue;
                }
                let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5).max(0.0) * ppp;
                let fh = flare_h.min(rect.height() * 0.5).max(0.5) * ppp;
                let (x0, x1, y0, y1) = (
                    (rect.left() * ppp).round(),
                    (rect.right() * ppp).round(),
                    (rect.top() * ppp).round(),
                    (rect.bottom() * ppp).round(),
                );
                out.push(BlurPiece {
                    x: x0,
                    y: y0 - r,
                    w: x1 - x0,
                    h: y1 - y0 + r,
                    radius: r,
                });
                let rows = fh.ceil() as i32;
                let mut i = 0;
                while i < rows {
                    let wing = |row: i32| {
                        (shape::shoulder_width(*flare, (row as f32 + 0.5) / fh) * ppp).round()
                    };
                    let w = wing(i);
                    if w < 1.0 {
                        break;
                    }
                    let mut h = 1;
                    while i + h < rows && wing(i + h) == w {
                        h += 1;
                    }
                    let y = y0 + i as f32;
                    out.push(BlurPiece {
                        x: x0 - w,
                        y,
                        w,
                        h: h as f32,
                        radius: 0.0,
                    });
                    out.push(BlurPiece {
                        x: x1,
                        y,
                        w,
                        h: h as f32,
                        radius: 0.0,
                    });
                    i += h;
                }
            }
            GlassShape::Round(r, radius) => {
                let (x, y, right, bottom) = (
                    (r.left() * ppp).round(),
                    (r.top() * ppp).round(),
                    (r.right() * ppp).round(),
                    (r.bottom() * ppp).round(),
                );
                let (w, h) = (right - x, bottom - y);
                if w <= 0.0 || h <= 0.0 {
                    continue;
                }
                // 收起动画先按物理边界取整，再限制圆角，避免上下圆弧在中线交叠。
                out.push(BlurPiece {
                    x,
                    y,
                    w,
                    h,
                    radius: (radius * ppp).max(0.0).min(w.min(h) * 0.5),
                });
            }
            GlassShape::Outline(points) => {
                // 任意轮廓只能退化为外接矩形；岛体本身走 Notch，不会用到这里。
                let b = Rect::from_points(points);
                if b.is_positive() {
                    out.push(BlurPiece {
                        x: (b.left() * ppp).round(),
                        y: (b.top() * ppp).round(),
                        w: (b.width() * ppp).round(),
                        h: (b.height() * ppp).round(),
                        radius: 0.0,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod blur_piece_tests {
    use super::*;

    fn covered(pieces: &[BlurPiece], x: f32, y: f32) -> bool {
        pieces.iter().any(|p| {
            if !(x >= p.x && x < p.x + p.w && y >= p.y && y < p.y + p.h) {
                return false;
            }
            // 圆角：只判断四角的圆弧外侧
            let r = p.radius;
            let cx = x.clamp(p.x + r, p.x + p.w - r);
            let cy = y.clamp(p.y + r, p.y + p.h - r);
            (x - cx).powi(2) + (y - cy).powi(2) <= r * r + 1e-3
        })
    }

    #[test]
    fn compact_shoulders_and_native_blur_agree_to_half_a_pixel() {
        let rect = Rect::from_min_size(Pos2::new(40., 0.), Vec2::new(320., 33.));
        let notch = GlassShape::Notch { rect, flare: 3., flare_h: 6., radius: 11. };
        for scale in [1.0_f32, 1.2, 1.25, 1.5, 1.8, 2.] {
            let pieces = blur_pieces(std::slice::from_ref(&notch), scale);
            for y in 0..(8. * scale).ceil() as i32 {
                let py = y as f32 + 0.5;
                let t = (py / (6. * scale)).min(1.);
                let width = 3. * scale * (1. - (1. - (1. - t).powi(2)).sqrt());
                for x in 0..8 {
                    let dx = x as f32 + 0.5;
                    if (dx - width).abs() < 0.001 { continue; }
                    for px in [rect.left() * scale - dx, rect.right() * scale + dx] {
                        assert_eq!(covered(&pieces, px, py), dx < width, "{scale} ({px}, {py})");
                    }
                }
            }
        }
    }

    #[test]
    fn blur_follows_the_island_outline_not_its_bounding_box() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let rect = Rect::from_min_size(Pos2::new(110.0, 0.0), Vec2::new(419.0, 140.0));
            let shape = GlassShape::Notch {
                rect,
                flare: 17.6,
                flare_h: 16.0,
                radius: 33.0,
            };
            let pieces = blur_pieces(std::slice::from_ref(&shape), ppp);
            let outline = shape.outline();
            // 轮廓内部的点都被模糊覆盖，外部（含底部圆角外、肩部外）都不覆盖；边缘留 1.5 像素容差。
            let inside = |x: f32, y: f32| {
                let mut c = false;
                let mut prev = *outline.last().unwrap();
                for &next in &outline {
                    if (next.y > y) != (prev.y > y)
                        && x < (prev.x - next.x) * (y - next.y) / (prev.y - next.y) + next.x
                    {
                        c = !c;
                    }
                    prev = next;
                }
                c
            };
            let mut checked = 0;
            for yi in 0..(150.0 * ppp) as i32 {
                for xi in ((80.0 * ppp) as i32..(560.0 * ppp) as i32).step_by(3) {
                    let (x, y) = (xi as f32 + 0.5, yi as f32 + 0.5);
                    let (lx, ly) = (x / ppp, y / ppp);
                    let deep_in = inside(lx, ly)
                        && [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)]
                            .iter()
                            .all(|(dx, dy)| inside(lx + dx / ppp, (ly + dy / ppp).max(0.01)));
                    let far_out = !inside(lx, ly)
                        && [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)]
                            .iter()
                            .all(|(dx, dy)| !inside(lx + dx / ppp, ly + dy / ppp));
                    if deep_in {
                        assert!(covered(&pieces, x, y), "{ppp} 缩放下岛体内 ({x},{y}) 没有模糊");
                        checked += 1;
                    }
                    if far_out && y >= 0.0 {
                        assert!(
                            !covered(&pieces, x, y),
                            "{ppp} 缩放下岛体外 ({x},{y}) 不能出现模糊"
                        );
                    }
                }
            }
            assert!(checked > 1000);
            assert!(pieces.len() < 60, "肩部合并后块数应很少：{}", pieces.len());
        }
    }

    #[test]
    fn docked_blur_follows_the_mapped_outline() {
        for dock in [model::Dock::Left, model::Dock::Right, model::Dock::Bottom] {
            for ppp in [1.0, 1.5] {
                let x = if dock == model::Dock::Left { 0.0 } else { 81.0 };
                let shape = GlassShape::Docked {
                    rect: Rect::from_min_size(Pos2::new(x, 200.0), Vec2::new(419.0, 140.0)),
                    dock,
                    flare: 17.6,
                    flare_h: 16.0,
                    radius: 33.0,
                };
                let pieces = blur_pieces(std::slice::from_ref(&shape), ppp);
                let outline = shape.outline();
                let inside = |x: f32, y: f32| {
                    let mut c = false;
                    let mut prev = *outline.last().unwrap();
                    for &next in &outline {
                        if (next.y > y) != (prev.y > y)
                            && x < (prev.x - next.x) * (y - next.y) / (prev.y - next.y) + next.x
                        {
                            c = !c;
                        }
                        prev = next;
                    }
                    c
                };
                let mut checked = 0;
                for yi in ((170.0 * ppp) as i32..(370.0 * ppp) as i32).step_by(2) {
                    for xi in (0..(500.0 * ppp) as i32).step_by(3) {
                        let (px, py) = (xi as f32 + 0.5, yi as f32 + 0.5);
                        let (lx, ly) = (px / ppp, py / ppp);
                        let near = [(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)];
                        let deep_in = inside(lx, ly)
                            && near
                                .iter()
                                .all(|(dx, dy)| inside((lx + dx / ppp).clamp(0.01, 499.99), ly + dy / ppp));
                        let far_out = !inside(lx, ly)
                            && near.iter().all(|(dx, dy)| !inside(lx + dx / ppp, ly + dy / ppp));
                        if deep_in {
                            assert!(
                                covered(&pieces, px, py),
                                "{dock:?} {ppp}: 岛体内 ({px},{py}) 没有模糊"
                            );
                            checked += 1;
                        }
                        let on_canvas = lx > 0.5 && lx < 499.5 && (dock != model::Dock::Bottom || ly < 340.0);
                        if far_out && on_canvas {
                            assert!(
                                !covered(&pieces, px, py),
                                "{dock:?} {ppp}: 岛体外 ({px},{py}) 不能有模糊"
                            );
                        }
                    }
                }
                assert!(checked > 1000);
            }
        }
    }

    #[test]
    fn collapsing_pill_blur_radius_fits_the_physical_bounds() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            for height in [30.02, 30.3, 30.49, 30.5, 30.8, 31.0, 31.2, 32.1, 35.3] {
                let rect = Rect::from_min_size(Pos2::new(230.23, 6.0), Vec2::new(179.31, height));
                let radius = 15.0 + (height - 30.0) * 0.1;
                let pieces = blur_pieces(&[GlassShape::Round(rect, radius)], ppp);
                assert_eq!(pieces.len(), 1);
                let p = pieces[0];
                assert!(
                    p.radius * 2.0 <= p.w.min(p.h),
                    "收起时圆弧不能超过物理边界：ppp={ppp}, height={height}, piece={p:?}"
                );
                assert_eq!(
                    p.x + p.w,
                    (rect.right() * ppp).round(),
                    "模糊与岛体右边界应使用同一像素位置"
                );
                assert_eq!(
                    p.y + p.h,
                    (rect.bottom() * ppp).round(),
                    "模糊与岛体下边界应使用同一像素位置"
                );
            }
        }
    }

    #[test]
    fn rounded_rectangles_and_empty_shapes() {
        let pieces = blur_pieces(
            &[GlassShape::Round(
                Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(100.0, 40.0)),
                10.0,
            )],
            1.5,
        );
        assert_eq!(
            pieces,
            vec![BlurPiece {
                x: 15.0,
                y: 30.0,
                w: 150.0,
                h: 60.0,
                radius: 15.0
            }]
        );
        assert!(blur_pieces(
            &[GlassShape::Notch {
                rect: Rect::NOTHING,
                flare: 5.0,
                flare_h: 8.0,
                radius: 12.0
            }],
            1.0
        )
        .is_empty());
        // 极简细条：没有肩部，只有一块
        let tiny = blur_pieces(
            &[GlassShape::Notch {
                rect: Rect::from_min_size(Pos2::new(298.0, 0.0), Vec2::new(44.0, 4.5)),
                flare: 0.0,
                flare_h: 8.0,
                radius: 2.25,
            }],
            1.25,
        );
        assert_eq!(tiny.len(), 1);
    }
}

pub struct FrameOut {
    /// 原生窗口应保留的可见区域（相对 `win` 左上角）。
    pub region: Rect,
    pub glass: Option<Vec<GlassShape>>,
    pub resident_clip: Option<Vec<GlassShape>>,
    /// 鼠标命中区（相对 `win` 左上角），区域外点击穿透到下层窗口。
    pub hit: Rect,
    /// 光标停在原触发区的岛外部分时，由原生监视线程检测移动。
    pub watch_outside_hover: bool,
    /// 悬停展开的极简细条将鼠标点击交给下面的应用。
    pub click_through: bool,
    pub resident_hit: Option<Rect>,
    /// 展开状态立即生效，不等待展开动画结束。
    pub expanded: bool,
    pub animating: bool,
    /// 岛或浮层的外接范围还在变化，保持本轮动画的原生外框。
    pub geometry_transitioning: bool,
    /// 展开、收起或歌词滚动仍有画面需要逐帧交付。
    pub interactive_transition: bool,
    /// 换屏淡出淡入的后半段。画面没有可靠透明通道时，不透明度淡不掉岛体，由外壳按隐藏处理。
    pub handoff_hidden: bool,
    pub repaint_after: std::time::Duration,
    pub cmds: Vec<Cmd>,
}
const NATIVE_RETRIES: u32 = 12;
const NETWORK_RETRIES: u32 = 10;

/// 与 `format!("{title}|{artist}|{duration:.0}")` 等价，但不分配内存：界面每帧要比较好几次。
fn lyric_key_matches(key: &str, media: &NowPlaying) -> bool {
    use std::io::Write;
    let Some(rest) = key
        .strip_prefix(media.title.as_str())
        .and_then(|rest| rest.strip_prefix('|'))
    else {
        return false;
    };
    let Some(rest) = rest
        .strip_prefix(media.artist.as_str())
        .and_then(|rest| rest.strip_prefix('|'))
    else {
        return false;
    };
    let mut buffer = [0u8; 32];
    let mut cursor = std::io::Cursor::new(&mut buffer[..]);
    if write!(cursor, "{:.0}", media.duration).is_err() {
        return rest == format!("{:.0}", media.duration);
    }
    let written = cursor.position() as usize;
    rest.as_bytes() == &buffer[..written]
}

#[test]
fn lyric_key_matches_the_formatted_key_without_allocating() {
    for (title, artist, duration) in [
        ("歌", "手", 120.4),
        ("A|B", "C", 0.0),
        ("歌", "", 239.5),
        ("歌", "手", 240.5),
        ("", "", f64::NAN),
        ("t", "a", 1e30),
    ] {
        let media = NowPlaying {
            title: title.into(),
            artist: artist.into(),
            duration,
            ..Default::default()
        };
        let key = format!("{}|{}|{:.0}", title, artist, duration);
        assert!(lyric_key_matches(&key, &media), "{key}");
        assert!(!lyric_key_matches(&format!("{key}0"), &media));
        assert!(!lyric_key_matches(&format!("x{key}"), &media));
    }
}

/// 发起歌词查询时的歌曲信息，用来判断之后的变化是换歌还是信息补全。
#[derive(Clone, Debug, Default)]
pub(crate) struct LyricSong {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub song_id: Option<u64>,
}
impl LyricSong {
    fn of(media: &NowPlaying) -> Self {
        Self {
            source: media.source.clone(),
            title: media.title.clone(),
            artist: media.artist.clone(),
            duration: media.duration,
            song_id: media.song_id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SongChange {
    /// 换了一首歌：立即清空旧歌词并重新查询。
    Different,
    /// 同一首，只是时长、写法等补全：已有同步歌词时不再查询。
    Same,
    /// 同一首，署名有补全：重新查询，但查询期间继续显示已有歌词。
    Refined,
}

fn song_change(previous: &LyricSong, media: &NowPlaying) -> SongChange {
    if !previous.source.eq_ignore_ascii_case(&media.source) {
        return SongChange::Different;
    }
    match (previous.song_id, media.song_id) {
        (Some(old), Some(new)) => {
            return if old == new {
                SongChange::Same
            } else {
                SongChange::Different
            }
        }
        _ => {}
    }
    // 同名的不同版本（现场版、伴奏等）时长通常不同：两边都已知且相差超过 3 秒视为不同歌曲。
    if previous.duration > 0.0 && media.duration > 0.0 && (previous.duration - media.duration).abs() > 3.0 {
        return SongChange::Different;
    }
    match lyrics::song_relation(&previous.title, &previous.artist, &media.title, &media.artist) {
        Some(true) => SongChange::Same,
        Some(false) => SongChange::Refined,
        None => SongChange::Different,
    }
}

/// 等待旧请求结束后再发起的在线查询（同一时间只保留一个网络线程）。
pub(crate) struct LyricsJob {
    source: String,
    title: String,
    artist: String,
    duration: f64,
    song_id: Option<u64>,
    cached: Option<lyrics::Lyrics>,
    native_only: Option<lyrics::PlayerCache>,
    manual: bool,
}

#[derive(Default)]
pub(crate) struct LyricsState {
    /// 切歌或关闭时随状态释放，使等待网络的 Apple Music 任务及时让位。
    pub(crate) lookup_token: Option<std::sync::Arc<()>>,
    pub key: String,
    /// 本次查询对应的歌曲；为空表示还没有按歌曲发起过查询。
    pub song: Option<LyricSong>,
    /// 旧请求未结束时排队的在线查询；本机歌词轮询不等它，换歌后立即开始。
    pub pending: Option<LyricsJob>,
    pub loading: bool,
    pub error: Option<lyrics::FetchError>,
    pub retry_at: Option<f64>,
    /// 查询时已知的歌曲 ID；稍后补全时可用于找本机缓存或补查缺失的歌词。
    pub song_id: Option<u64>,
    /// 同一首歌已自动重试的次数；达到上限后停止，避免整首歌期间反复读盘或联网。
    pub attempts: u32,
    /// 用户点了「重试」：下一次查询跳过近期「没有歌词」的记录。
    pub manual_retry: bool,
    pub lyrics: Option<lyrics::Lyrics>,
    pub(crate) accents: std::sync::OnceLock<Vec<lyric_accents::Accent>>,
    pub(crate) sync: lyric_sync::Calibration,
    sweep_clock: Option<lyric_sync::SweepClock>,
    pub rx: Option<std::sync::mpsc::Receiver<Result<(lyrics::Lyrics, bool), lyrics::FetchError>>>,
    pub native_rx: Option<std::sync::mpsc::Receiver<Option<lyrics::Lyrics>>>,
}
struct PositionDrag {
    original_display: String,
    original_monitor: Option<String>,
    start: Vec2,
    /// 本段拖动的起始偏移（未取整，换边后重置），单位与 `island_offset` 相同。
    offset: f32,
    original: (model::Dock, i32),
    /// 起点是否在任务栏里，以及原来选的位置。
    taskbar: (bool, model::TaskbarSpot),
    /// 起点的屏幕物理坐标。
    from: Option<(i32, i32)>,
    /// Horizontal pointer offset from the resident centre, in physical pixels.
    grip_x: f32,
    grip: Vec2,
    speed: drag_motion::PointerSpeed,
    original_float: Option<[u16;2]>,
}

/// 拿起 / 放下：略欠阻尼，提起时轻轻弹一下，放下时回落。
const LIFT_K: (f32, f32) = (420.0, 0.38);
/// 拿起后放大：沿停靠边方向 / 离开停靠边方向。
const LIFT_SCALE: (f32, f32) = (0.08, 0.14);
/// 窗口跟手：明显拖尾并略微冲过光标；松手后落位回弹一两下。
const GLIDE_FOLLOW: (f32, f32) = (320.0, 0.72);
const GLIDE_SETTLE: (f32, f32) = (380.0, 0.38);
/// 移动越快沿运动方向拉得越长（最多 22%），厚度方向相应收窄。
const STRETCH_MAX: f32 = 0.22;
const STRETCH_SPEED: f32 = 1400.0;
/// 吸附范围（`island_offset` 单位）：居中和拖动前的位置。
const DRAG_MAGNET: f32 = 5.0;
/// 吸住居中后要拖出更远才松开，停在中间时稳稳「咬住」，不会被手抖带走。
const CENTER_RELEASE: f32 = 9.0;

/// Keep playing lyrics on a regular display cadence. Avoid unbounded
/// refresh on high-Hz panels, and do not pay this cost while collapsed.
fn playback_period(refresh: Duration) -> Duration {
    let target = Duration::from_secs_f64(1./60.);
    if refresh.is_zero() { return target; }
    let frames = (target.as_secs_f64() / refresh.as_secs_f64()).round().clamp(1.,16.) as u32;
    refresh.saturating_mul(frames)
}

#[test]
fn playback_period_aligns_to_display_frames() {
    for (hz,step) in [(30.,1),(60.,1),(75.,1),(120.,2),(144.,2),(165.,3),(240.,4)] {
        let period = Duration::from_secs_f64(1./hz);
        assert_eq!(playback_period(period),period*step);
    }
    assert_eq!(playback_period(Duration::ZERO),Duration::from_secs_f64(1./60.));
}

struct VolumeReply {
    source: String,
    command: Transport,
    result: Option<std::sync::mpsc::Receiver<bool>>,
    verify_at: f64,
}

pub struct App {
    pub(crate) lyric_control_rects: Vec<(model::Dock, Rect)>,
    pub(crate) compact_lyric_rect: Option<Rect>,
    strip_width: f32,
    pub opts: Options,
    pub settings: model::Settings,
    pub capture_exclusion_request: Option<bool>,
    pub capture_exclusion_error: Option<String>,
    pub render_compat_running: bool,
    pub(crate) w: Spring,
    pub(crate) h: Spring,
    pub(crate) page_height: Spring,
    pub(crate) page_width: Spring,
    pub(crate) open: bool,
    pub(crate) hold_open: bool,
    hover_since: Option<f64>,
    pub(crate) leave_since: Option<f64>,
    hover_open_area: Option<Rect>,
    pub hover_lock: bool,
    pub(crate) touch_pending: Vec<crate::touch::Gesture>,
    touch_hold_until: f64,
    touch_recent_until: f64,
    touch_reveal_until: f64,
    touch_tap: Option<Pos2>,
    touch_opened_here: bool,
    touch_open_tap_pending: bool,
    touch_hover_guard: bool,
    touch_hover_out_since: Option<f64>,
    last_hit: Rect,
    last_music_home: Option<Rect>,
    pub(crate) last_island: Rect,
    pub(crate) reveal: f32,
    position_drag: Option<PositionDrag>,
    card_resize: Option<card_resize::Resize>,
    card_released: Option<(u32, f32)>,
    full_player: Option<music_player::FullPlayer>,
    grab_cursor: Option<(i32, i32)>,
    drag_glide: Option<anim::Spring>,
    drag_lift: anim::Spring,
    seam_guide: f32,
    crossed_at: f64,
    drag_stretch: anim::Spring,
    pub(crate) center_locked: bool,
    snap_pulse: Option<snap_feedback::Pulse>,
    pub(crate) page: usize,
    pub(crate) fullscreen_hidden: bool,
    game_hover_guard: bool,
    pub(crate) ly: LyricsState,
    pub(crate) ly_worker: Option<std::thread::JoinHandle<()>>,
    pub(crate) show_lyrics: bool,
    media_anchor: (String, f64, f64, bool),
    pub(crate) media: NowPlaying,
    music_signal: lyric_sync::Signal,
    progress_tint: Option<crate::fluid::ProgressTint>,
    pub(crate) music_artwork: Option<(std::sync::Arc<egui::ColorImage>, egui::TextureHandle)>,
    pub(crate) forced_open_until: f64,
    pub settings_open: bool,
    settings_window: std::sync::Arc<std::sync::Mutex<crate::settings_window::State>>,
    pub displays: Vec<crate::display_layout::Display>,
    taskbar_slot: Option<crate::taskbar_lane::Slot>,
    taskbar_drop: Option<crate::taskbar_lane::Slot>,
    pub(crate) taskbar_lane: Option<crate::taskbar_lane::Lane>,
    pub(crate) taskbar_lift: Spring,
    follow: crate::follow_display::Follow,
    cursor_display: Option<String>,
    pub(crate) fluid: crate::fluid::Fluid,
    fluid_art: Option<egui::TextureId>,
    fluid_title: String,
    screen: Option<Rect>,
    horizontal_width: f32,
    pub(crate) settings_focus_requested: bool,
    pub(crate) settings_tab: usize,
    pub(crate) settings_search: String,
    pub(crate) pending: Vec<Cmd>,
    pub(crate) toast: Option<(String, f64)>,
    pub(crate) toast_below: bool,
    last_t: Option<f64>,
    pub(crate) t: f64,
    pub(crate) dt: f32,
    pub(crate) cursor_local: Option<Pos2>,
    started: bool,
    pub(crate) music_volume_ui: Option<(u32, bool)>,
    volume_reply: Option<VolumeReply>,
    pub(crate) music_volume_quiet_until: f64,
    pub(crate) music_volume_open: bool,
    pub(crate) mode_menu: music_player::ModeMenu,
    pub(crate) music_launcher: crate::music_launcher::Launcher,
    pub(crate) music_picker: crate::avoidance::Picker,
    pub(crate) music_seek_ui: Option<(f64, String)>,
    pub(crate) music_seek_quiet_until: f64,
    pub(crate) music_restart_at: Option<f64>,
}
impl App {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        theme::load_fonts(ctx);
        egui_extras::install_image_loaders(ctx);
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.set_visuals(egui::Visuals::dark());
        ctx.style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.visuals.text_cursor.stroke = egui::Stroke::new(1.5_f32, theme::BLUE);
            s.visuals.selection.bg_fill = theme::alpha_blue(0.45);
        });
        let settings = model::Settings::load();
        crate::locale::set(settings.language);
        let (bw, bh) = (BAR_W, BAR_H);
        let initial_lyrics = settings.lyrics_enabled;
        let initial_page = MUSIC_PAGE;
        Self {
            lyric_control_rects: Vec::new(),
            compact_lyric_rect: None,
            strip_width: WIN_W,
            opts,
            render_compat_running: settings.render_compat,
            settings,
            capture_exclusion_request: None,
            capture_exclusion_error: None,
            w: Spring::new(bw, CLOSE.0, CLOSE.1),
            h: Spring::new(bh, CLOSE.0, CLOSE.1),
            page_height: Spring::new(PH, OPEN_H.0, OPEN_H.1),
            page_width: Spring::new(PW, OPEN_W.0, OPEN_W.1),
            open: false,
            hover_since: None,
            leave_since: None,
            hover_open_area: None,
            hover_lock: false,
            touch_pending: Vec::new(),
            touch_hold_until: 0.0,
            touch_recent_until: 0.0,
            touch_reveal_until: 0.0,
            touch_tap: None,
            touch_opened_here: false,
            touch_open_tap_pending: false,
            touch_hover_guard: false,
            touch_hover_out_since: None,
            last_hit: Rect::NOTHING,
            last_music_home: None,
            last_island: Rect::NOTHING,
            hold_open: false,
            reveal: 0.0,
            position_drag: None,
            card_resize: None,
            card_released: None,
            full_player: None,
            grab_cursor: None,
            drag_glide: None,
            seam_guide: 0.0,
            crossed_at: f64::NEG_INFINITY,
            drag_lift: anim::Spring::new(0.0, LIFT_K.0, LIFT_K.1),
            drag_stretch: anim::Spring::new(0.0, 260.0, 0.6),
            center_locked: false,
            snap_pulse: None,
            page: initial_page,
            fullscreen_hidden: false,
            game_hover_guard: false,
            ly: LyricsState::default(),
            ly_worker: None,
            show_lyrics: initial_lyrics,
            media_anchor: (String::new(), 0.0, 0.0, false),
            media: NowPlaying::default(),
            music_signal: Default::default(),
            progress_tint: None,
            music_artwork: None,
            settings_search: String::new(),
            forced_open_until: 0.0,
            settings_open: false,
            settings_window: std::sync::Arc::new(
                std::sync::Mutex::new(crate::settings_window::State::load()),
            ),
            displays: Vec::new(),
            taskbar_slot: None,
            taskbar_drop: None,
            taskbar_lane: None,
            taskbar_lift: Spring::new(0.0, CLOSE.0, 1.0),
            follow: Default::default(),
            cursor_display: None,
            fluid: Default::default(),
            fluid_art: None,
            fluid_title: String::new(),
            screen: None,
            horizontal_width: WIN_W,
            settings_focus_requested: false,
            settings_tab: 1,
            pending: vec![],
            toast: None,
            toast_below: false,
            last_t: None,
            t: 0.0,
            dt: 0.0,
            cursor_local: None,
            started: false,
            music_volume_ui: None,
            volume_reply: None,
            music_volume_quiet_until: 0.0,
            music_volume_open: false,
            mode_menu: Default::default(),
            music_launcher: Default::default(),
            music_picker: Default::default(),
            music_seek_ui: None,
            music_seek_quiet_until: 0.0,
            music_restart_at: None,
        }
    }
    pub fn say(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), self.t));
        self.toast_below = false;
    }

    fn volume_error() -> &'static str {
        crate::tr!("播放器未应用音量调整，请重试", "The player didn't apply the volume change. Try again.")
    }

    fn clear_volume_error(&mut self) {
        if self.toast.as_ref().is_some_and(|(text, _)| text == Self::volume_error()) {
            self.toast = None;
        }
    }

    pub fn volume_reply(&mut self, source: String, command: Transport, result: Option<std::sync::mpsc::Receiver<bool>>) {
        // Only the latest drag position can own feedback. Discard a stale
        // failure when the next gesture begins, preserving unrelated notices.
        self.clear_volume_error();
        self.volume_reply = Some(VolumeReply {
            source, command, result, verify_at: self.music_volume_quiet_until,
        });
    }

    fn check_volume_reply(&mut self, media: &NowPlaying, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(reply) = &mut self.volume_reply else { return };
        if reply.source != media.source {
            self.volume_reply = None;
            return;
        }
        if let Some(rx) = &reply.result {
            match rx.try_recv() {
                Ok(true) => { self.volume_reply = None; return; }
                Err(TryRecvError::Empty) => return,
                Ok(false) | Err(TryRecvError::Disconnected) => reply.result = None,
            }
        }
        // A failed write on a secondary session may still leave the active
        // mixer at our target. Wait for its normal poll, never the UI preview.
        if self.t < reply.verify_at {
            ctx.request_repaint_after(Duration::from_secs_f64(reply.verify_at - self.t));
            return;
        }
        let applied = media.volume.is_some_and(|(v, muted)| match reply.command {
            Transport::SetVolume(wanted) => v == wanted.min(100) && !muted,
            Transport::SetMute(wanted) => muted == wanted,
            _ => false,
        });
        self.volume_reply = None;
        if !applied { self.say(Self::volume_error()); }
    }

    pub fn seek_failed(&mut self, message:&str) {
        self.music_seek_ui=None;
        self.music_seek_quiet_until=0.0;
        self.say(message);
        self.toast_below=true;
    }

    pub(crate) fn expand_page(&mut self) {
        self.open = true;
        self.tune_opening();
        self.w.target = self.panel_width();
        self.h.target = self.expanded_height();
    }

    /// 触控层的手势入口：只排队，下一帧在 `touch_frame` 里按原有路径执行。
    pub fn touch_gesture(&mut self, gesture: crate::touch::Gesture) {
        self.touch_pending.push(gesture);
    }

    /// 触摸期间给展开状态续期：松手后灵动岛再停留一会儿，不会一抬手就收起。
    pub fn touch_hold(&mut self) {
        let until = self.t + TOUCH_HOLD;
        self.touch_hold_until = self.touch_hold_until.max(until);
        self.touch_recent_until = self.touch_recent_until.max(until);
        if self.t < self.touch_reveal_until {
            self.touch_reveal_until = self.touch_reveal_until.max(until);
        }
    }

    /// 全屏显示和同屏游戏的悬停保护各自独立。只在隐藏时拦截触摸唤醒。
    pub fn update_fullscreen(
        &mut self,
        activity: Option<crate::display_layout::Fullscreen>,
        island: Option<crate::display_layout::Bounds>,
    ) -> (bool, bool) {
        let hidden = activity.is_some_and(|active|
            active.hides_island(&self.settings, island, self.dragging_position()));
        let game_guard = activity.is_some_and(|active| active.guards_hover(&self.settings, island));
        if game_guard && !self.game_hover_guard {
            self.hover_since = None;
            self.hover_open_area = None;
            if self.open && !self.hold_open { self.hover_lock = true; }
        }
        self.game_hover_guard = game_guard;
        if hidden && game_guard {
            self.touch_reveal_until = 0.0;
            self.touch_hold_until = 0.0;
            self.touch_recent_until = 0.0;
            self.touch_pending.clear();
        }
        (hidden, game_guard)
    }

    /// 全屏隐藏状态下是否正由触摸唤醒（外壳据此临时恢复窗口显示与交互）。
    pub fn touch_revealed(&self) -> bool {
        self.t < self.touch_reveal_until
    }

    /// 下一帧原生层是否需要监听灵动岛窗口外的空白点击：触摸展开会话或常驻页强制展开期内临时开启低层钩子。
    pub fn touch_blank_watch_active(&self) -> bool {
        self.open
            && (self.t < self.touch_hold_until
                || self.t < self.touch_recent_until
                || self.t < self.forced_open_until)
    }

    /// 触点是否落在灵动岛实际显示区域内；点击展开只认显示区域，避免透明边误触。
    fn touch_island_at(&self, at: Pos2) -> bool {
        self.last_island.expand(1.0).contains(at)
            || self.last_hit.contains(at)
            || self.last_music_home.is_some_and(|bar| bar.contains(at))
    }

    /// 触摸手势展开：切到指定可用页面，清掉旧强制锁并续期停留时间，随后走原有展开动画。
    fn touch_open_here(&mut self) {
        self.hover_lock = false;
        self.hover_open_area = None;
        self.leave_since = None;
        self.expand_page();
        let until = self.t + TOUCH_HOLD;
        self.touch_hold_until = self.touch_hold_until.max(until);
        self.touch_recent_until = self.touch_recent_until.max(until);
        self.touch_opened_here = true;
        self.touch_hover_guard = false;
        self.touch_hover_out_since = None;
    }
    fn touch_finish_open_tap(&mut self) {
        if !std::mem::take(&mut self.touch_open_tap_pending) || self.open {
            return;
        }
        self.touch_open_here();
        self.touch_tap = None;
        let _ = crate::touch::take_blank_tap();
    }

    /// 上滑收回：沿用 Esc / 切走前台时的强制收起（`hover_lock`），光标离开岛体前不再自动展开；
    /// 清掉触摸停留期、常驻图标页的强制展开期限并跳过离开延迟，当帧就走原有 `morph(false)` 的收拢动画。
    fn touch_collapse_here(&mut self) {
        self.hover_lock = true;
        self.hover_open_area = None;
        self.touch_hold_until = 0.0;
        self.touch_recent_until = 0.0;
        self.forced_open_until = 0.0;
        self.touch_reveal_until = 0.0;
        self.leave_since = Some(self.t - LEAVE_DELAY - 1.0);
        self.touch_hover_guard = true;
        self.touch_hover_out_since = None;
    }

    /// 点击灵动岛显示区域展开、左右滑动切页、上滑收回；分别复用鼠标悬停展开、左右箭头翻页和原有的收起路径。
    fn touch_frame(&mut self, ctx: &egui::Context, env: &Env) {
        self.touch_tap = None;
        if self.touch_pending.is_empty() {
            return;
        }
        if env.screen_locked {
            self.touch_pending.clear();
            self.touch_open_tap_pending = false;
            return;
        }
        let gestures = std::mem::take(&mut self.touch_pending);
        self.touch_open_tap_pending = false;
        if env.fullscreen_hidden {
            // 全屏隐藏：点击灵动岛原本显示区域可临时唤出并展开页面管理中的第一个页面。
            let mut reveal = false;
            for gesture in gestures {
                match gesture {
                    crate::touch::Gesture::Press(..) => {
                        self.touch_opened_here = false;
                    }
                    crate::touch::Gesture::Tap(x, y) => {
                        if self.touch_island_at(Pos2::new(x, y)) {
                            reveal = true;
                        }
                    }
                    crate::touch::Gesture::NativeTap => {
                        reveal = true;
                    }
                    _ => {}
                }
            }
            if reveal {
                self.touch_reveal_until = self.t + TOUCH_HOLD;
                self.touch_open_here();
                // 展开这一下不能因为同一次触摸的残留 Tap/空白点击标记而立刻收回。
                self.touch_tap = None;
                let _ = crate::touch::take_blank_tap();
            }
            return;
        }
        for gesture in gestures {
            match gesture {
                // 收起状态轻点灵动岛显示区域：先标记待展开，等本帧界面处理常驻图标点击后再决定。
                // 轻点顶部时间区域：已开启时光岛时优先打开时光岛，否则仍打开页面管理中的第一个可用页面。
                // 展开状态轻点只记下位置，等这一帧算完命中区和通知区后再判断是不是点在空白处。
                crate::touch::Gesture::Tap(x, y) => {
                    let at = Pos2::new(x, y);
                    if self.open {
                        self.touch_tap = Some(at);
                        continue;
                    }
                    if !self.touch_island_at(at) {
                        continue;
                    }
                    self.touch_tap = Some(at);
                    self.touch_open_tap_pending = true;
                    continue;
                }
                crate::touch::Gesture::NativeTap => {
                    // 原生窗口子类已经在命中区内校验过轻点起点，不依赖 egui 触摸坐标。
                    // 提醒确认按钮刚点过时忽略紧随其后的原生轻点兜底，避免把同一次点击当成展开灵动岛。
                    if !self.open {
                        self.touch_open_tap_pending = true;
                    }
                    continue;
                }
                crate::touch::Gesture::Press(..) => {
                    // 仅记录新一次触摸开始；按下本身不展开，轻点抬起时才展开，避免按住不放误触。
                    self.touch_opened_here = false;
                    continue;
                }
                _ => {}
            }
            // 正在拖动岛上的控件（音量、进度条、时间轴、拖动位置）时不抢手势。
            if self.open && ctx.dragged_id().is_some() {
                continue;
            }
            match gesture {
                crate::touch::Gesture::Press(..)
                | crate::touch::Gesture::Tap(..)
                | crate::touch::Gesture::NativeTap => {}
                crate::touch::Gesture::Collapse => {
                    // 上滑只负责收回展开的灵动岛；收起状态不再用任何滑动展开。
                    if self.open && !self.touch_opened_here {
                        self.touch_collapse_here();
                    }
                }
                _ => {}
            }
        }
    }
    pub(crate) fn window_layout(&self) -> std::sync::MutexGuard<'_, crate::settings_window::State> {
        self.settings_window.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save_window_before_exit(&self) {
        self.window_layout().close();
    }
    pub fn active_mouse_passthrough_key(&self) -> Option<crate::model::MousePassthroughKey> {
        self.settings
            .mouse_passthrough_enabled
            .then_some(self.settings.mouse_passthrough_key)
    }

    pub fn open_settings_category(&mut self, _: usize) {
        self.settings_tab = 0;
        self.open_settings();
    }
    pub fn show_page(&mut self, _: usize) {
        self.expand_page();
        self.forced_open_until = self.t + 4.0;
    }
    pub fn open_settings(&mut self) {
        self.settings_open = true;
        self.settings_focus_requested = true;
    }
    pub fn oled_shift_idle(&self, ctx: &egui::Context) -> bool {
        crate::oled_shift::should_move(
            self.open,
            self.position_drag.is_some() || self.drag_glide.is_some(),
            false,
        ) && self.hover_since.is_none()
            && self.w.settled(self.panel_width())
            && self.h.settled(self.expanded_height())
            && self.drag_lift.settled(1.0)
            && self.drag_stretch.settled(1.0)
            && ctx.input(|i| {
                !i.pointer.any_down() && !i.pointer.any_pressed() && i.raw.hovered_files.is_empty()
            })
    }

    /// 慢帧日志用：当前页与展开状态。
    pub fn debug_state(&self) -> (usize, bool) {
        (self.page, self.open)
    }

    pub fn foreground_changed(&mut self, ctx: &egui::Context) {
        if ctx.viewport(|viewport| viewport.ime_owns_keys) {
            return;
        }
        self.hover_lock = !self.hold_open;
        self.mode_menu.close();
        // 切到别的程序时触摸的停留期也一并作废，和鼠标切走前台就收起一致。
        self.touch_hold_until = 0.0;
    }
    pub fn island_has_session(&self, media: &NowPlaying) -> bool {
        self.open || media.is_music() || self.settings.browser_audio && media.browser_audio()
    }

    pub fn media_poll_interval(&self) -> std::time::Duration {
        if self.open && self.page == MUSIC_PAGE && self.media.playing {
            crate::smtc::POLL_FAST
        } else if (self.open && !self.media.title.is_empty()) || self.island_lyrics_active() {
            crate::smtc::POLL_LYRICS
        } else {
            crate::smtc::POLL_BACKGROUND
        }
    }

    fn island_lyrics_active(&self) -> bool {
        self.settings.island_lyrics && self.media.is_music() && self.media.playing && !self.follow.minimal()
    }
    pub(crate) fn lyric_position(&self) -> f32 {
        // The pending seek already drives the scrubber. Keep both lyric views
        // on that same timeline until the next reliable player sample.
        let pos = match &self.music_seek_ui {
            Some((target, title)) if self.t < self.music_seek_quiet_until && title == &self.media.title => {
                *target
            }
            _ => self.media.position,
        };
        (pos - self.lyric_delay_seconds()) as f32
    }

    /// 当前歌曲没有进度采样且备用读取不可用时，岛上显示歌名。
    pub(crate) fn music_lyrics_limited(&self) -> bool {
        #[cfg(windows)]
        {
            self.media.sampled_at.is_none() && crate::smtc::music_compat::lyrics_limited(&self.media.source)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn island_line(&self) -> Option<(usize, &crate::lyrics::LyricsLine)> {
        if !self.island_lyrics_active() || self.music_lyrics_limited() {
            return None;
        }
        if !lyric_key_matches(&self.ly.key, &self.media) {
            return None;
        }
        let lyrics = self.ly.lyrics.as_ref().filter(|lyrics| lyrics.synced)?;
        let index = lyrics.index_at(self.lyric_position())?;
        Some((index, lyrics.lines.get(index)?))
    }

    pub(crate) fn island_interlude(&self) -> bool {
        self.island_line().is_some_and(|(_, line)| line.interlude())
    }

    pub(crate) fn island_lyric(&self) -> Option<(usize, &str)> {
        let (index, line) = self.island_line()?;
        (!line.interlude()).then_some((index, line.text.trim()))
    }

    pub(crate) fn effective_minimal(&self) -> bool {
        self.follow.minimal()
    }
    pub fn follows_cursor(&self) -> bool {
        self.settings.display_id == crate::follow_display::FOLLOW_CURSOR
    }

    /// 岛体当前所在屏幕的 ID：跟随鼠标时是换屏后的屏幕，否则是设置里选的屏幕。
    /// 外壳先定位窗口再推进跟随状态，刚启动还没有岛体所在的屏幕时先按光标所在的屏幕放。
    pub fn island_display_id(&self) -> &str {
        if self.follows_cursor() {
            self.follow
                .active()
                .or(self.cursor_display.as_deref())
                .unwrap_or("")
        } else {
            &self.settings.display_id
        }
    }

    fn set_island_display(&mut self, id: String) {
        if self.follows_cursor() {
            self.follow.set_active(id);
        } else {
            self.settings.display_id = id;
        }
    }

    /// Apply the display change in the library before the Windows shell reads the scale.
    pub fn update_displays(&mut self, displays: Vec<crate::display_layout::Display>, _ctx: &egui::Context) {
        self.displays = displays;
        self.follow_display_size(_ctx);
    }

    /// 外壳每帧告知光标所在的屏幕。
    pub fn set_cursor_display(&mut self, id: Option<String>) {
        self.cursor_display = id;
    }

    /// 跟随鼠标：岛体空闲时按光标所在的屏幕换屏。返回下一次需要检查的等待时间。
    /// `was_hidden` 是上一帧岛体是否被全屏程序隐藏。
    fn tick_follow(&mut self, env: &Env, was_hidden: bool) -> Option<f64> {
        if !self.follows_cursor() {
            // 记住岛体现在所在的屏幕，切到跟随鼠标时从这里出发，不先跳回主屏。
            let here = crate::display_layout::selected(&self.displays, &self.settings.display_id)
                .map(|d| d.id.as_str());
            if self.follow.active() != here || self.follow.minimal() || self.follow.growing(env.t) {
                let here = here.map(str::to_owned);
                self.follow = Default::default();
                if let Some(id) = here {
                    self.follow.set_active(id);
                }
            }
            return None;
        }
        // 在别的屏幕点一下就会让全屏程序失去前台，外壳同一帧便恢复显示原屏。
        // 上一帧还隐藏着也按隐藏处理，岛体直接去新屏，不在原屏露一下再走。
        let hidden = (env.fullscreen_hidden || was_hidden) && !env.screen_locked;
        let can_leave = !self.open && !self.hold_open && self.position_drag.is_none() && !env.screen_locked;
        let (bw, bh) = self.base_size();
        // 接近细线就开始淡出，不等弹簧完全停稳。
        let shrunk = (self.w.pos - bw).abs() < 8.0 && (self.h.pos - bh).abs() < 2.0;
        self.follow
            .step(self.cursor_display.as_deref(), env.t, can_leave, shrunk, hidden)
    }

    /// 收起时的弹簧：换屏后弹回原大小时，胶囊回弹更明显，刘海贴着屏幕边缘收敛得更稳。
    fn close_tune(&self) -> (f32, f32) {
        if !self.follow.growing(self.t) {
            return CLOSE;
        }
        if self.pill() {
            ARRIVE_PILL
        } else {
            ARRIVE_NOTCH
        }
    }
    fn rounded_music_capsule(&self) -> bool {
        self.pill()
            && (self.taskbar_lane.is_none() || self.settings.taskbar_pill)
    }

    fn music_closed_radius(&self, thickness: f32) -> f32 {
        thickness
            * if self.music_clock() || self.rounded_music_capsule() {
                0.5
            } else {
                0.27
            }
    }

    // A paused session stays intact behind the clock for one-click access.
    fn music_clock(&self) -> bool {
        !self.media.playing || self.media.title.trim().is_empty()
    }

    fn base_size(&self) -> (f32, f32) {
        if self.music_clock() {
            return (self.taskbar_lane.map_or(48., |lane| lane.width.min(48.)), 22.);
        }
        let round = self.rounded_music_capsule();
        if self.side() {
            return (56.0, if round { 260.0 } else { 240.0 });
        }
        let width = if round {
            self.settings.player.capsule_width() as f32
        } else {
            self.settings.player.bar_width as f32
        };
        return (
            self.taskbar_lane.map_or(width, |lane| width.min(lane.width)),
            BAR_H,
        );
    }
    pub fn island_scale_on(&self, display: &crate::display_layout::Display, zoom: f32) -> f32 {
        let work = display.work;
        let width = (work.right - work.left) as f32;
        let height = (work.bottom - work.top) as f32;
        if width <= 0.0 || height <= 0.0 {
            return self.settings.island_scale();
        }
        let dpi = display.scale(zoom);
        let mut scale = self
            .settings
            .island_scale()
            .min(width / (2.0 * crate::display_layout::ISLAND_HALF_EXTENT * dpi));
        // 胶囊连同悬停时的微胀都留在任务栏里。
        if let Some(slot) = self.taskbar_slot {
            scale = scale.min(slot.height() as f32 / ((BAR_H * SWELL.1 + 4.0) * dpi));
        }
        if self.open {
            let margin = if self.side() {
                2.0 * (FLARE + 4.0)
            } else {
                PILL_GAP + 2.0
            };
            scale = scale.min(height / ((self.h.target + margin) * dpi));
            if self.panel_width() > PW {
                scale = scale.min(width / ((self.panel_width() + 2.0 * FLARE) * dpi));
            }
        }
        scale.max(0.5)
    }

    /// 岛体按胶囊绘制。任务栏里没有可贴的边，始终用胶囊。
    pub fn pill(&self) -> bool {
        self.floating() || self.taskbar_lane.is_some() || self.settings.island_shape == model::IslandShape::Pill
    }

    pub fn set_taskbar_slot(&mut self, slot: Option<crate::taskbar_lane::Slot>) {
        self.taskbar_slot = slot;
    }

    pub fn set_taskbar_drop(&mut self, slot: Option<crate::taskbar_lane::Slot>) {
        self.taskbar_drop = slot;
    }

    pub fn taskbar_slot(&self) -> Option<crate::taskbar_lane::Slot> {
        self.taskbar_slot
    }

    fn taskbar_desired_width(&self) -> f32 {
        if self.music_clock() { 48. } else if self.settings.taskbar_pill {
            self.settings.player.capsule_width() as f32
        } else {
            self.settings.player.bar_width as f32
        }
    }

    /// 按本帧的像素比换算任务栏空位。
    pub fn update_taskbar_lane(&mut self, screen: Option<crate::display_layout::Bounds>, ppp: f32) {
        let desired = self.taskbar_desired_width();
        let lane = self.taskbar_slot.zip(screen).and_then(|(slot,screen)|
            crate::taskbar_lane::Lane::placed(&slot,screen,ppp,self.settings.taskbar_spot,desired));
        if lane.is_some() != self.taskbar_lane.is_some() {
            self.taskbar_lift
                .snap(if self.taskbar_raised() { 1.0 } else { 0.0 });
        }
        // The native owner and the previously submitted pixels must remain
        // stationary. Only the card inside that surface changes while resizing.
        self.taskbar_lane = lane.zip(screen).map(|(mut l, display)| {
            let half = (self.card_canvas_width() * ppp * 0.5).round() as i32;
            let bound = half.min((display.right - display.left).max(0) / 2);
            let center = l.center.max(display.left + bound).min(display.right - bound);
            l.left += (l.center - center) as f32 / ppp;
            l.center = center;
            l
        });
    }

    /// 任务栏模式的画布中线（物理像素）和画布高度（逻辑点）。
    pub fn taskbar_placement(&self) -> Option<(i32, f32)> {
        self.taskbar_lane.map(|lane| (lane.center, self.canvas_height()))
    }

    /// 横向停靠时的画布高度。任务栏模式下面板在任务栏上方，画布还要包含任务栏。
    pub fn canvas_height(&self) -> f32 {
        WIN_H + self.taskbar_lane.map_or(0.0, |lane| lane.height + PILL_GAP)
    }
    pub fn canvas_width(&self) -> f32 {
        WIN_W
    }
    pub fn canvas(&self, width: f32) -> crate::display_layout::Canvas {
        use crate::side_dock::{SIDE_H, SIDE_W};
        let side = (SIDE_W.max(600.0), SIDE_H);
        crate::display_layout::Canvas {
            width: width.max(WIN_W),
            height: self.canvas_height(),
            side,
            half_extent: self.strip_half_extent(),
        }
    }

    pub(crate) fn strip_half_extent(&self) -> f32 {
        let width = if self.strip_width > WIN_W {
            (self.strip_width / 64.0).ceil() * 64.0
        } else {
            WIN_W
        };
        crate::display_layout::horizontal_half_extent(width.min(self.horizontal_width.max(WIN_W)))
    }

    /// 展开面板的宽度。
    pub(crate) fn panel_width(&self) -> f32 {
        if self.show_lyrics && self.media.is_music() {
            return music_player::SINGLE_W;
        }
        PW
    }
    /// 横幅和展开面板停在任务栏上沿，收起的胶囊落在任务栏中间。
    fn taskbar_raised(&self) -> bool {
        self.open
    }

    /// The taskbar and the card are two surfaces of one layered window.
    /// Both hit testing and painting use these exact, independently clamped rects.
    pub(crate) fn music_taskbar_home(&self, win: Rect) -> Option<Rect> {
        // Keep the home hit box attached to its real taskbar position while
        // dragging. Only the elevated lyrics card disappears during a drag.
        let lane = self.taskbar_lane?;
        let (width, height) = self.base_size();
        Some(Rect::from_center_size(
            Pos2::new(
                win.center().x + lane.body_center(width),
                win.bottom() - lane.height * 0.5,
            ),
            Vec2::new(width, height.min(lane.height)),
        ))
    }

    fn music_flyout_visible(&self) -> bool {
        self.taskbar_lane.is_some()
            && self.position_drag.is_none()
            && (self.open || self.taskbar_lift.pos > 0.002)
    }

    fn music_taskbar_card(&self, win: Rect, home: Rect) -> Rect {
        let Some(lane) = self.taskbar_lane else {
            return home;
        };
        let bounds = self.screen.map_or(win, |screen| screen.intersect(win));
        let base_size = Vec2::new(self.panel_width(), self.expanded_height());
        let zoom = self.card_zoom().min((bounds.width()-8.).max(1.)/base_size.x)
            .min((bounds.height()-lane.height-10.).max(1.)/base_size.y);
        let size = base_size*zoom;
        let margin = ((bounds.width() - size.x) * 0.5).clamp(0.0, 12.0);
        let half = size.x * 0.5 + margin;
        // Compare the endpoints we actually pass to clamp. At fractional DPI,
        // the separate additions may differ by an ULP even when 2*half fits.
        let (left, right) = (bounds.left() + half, bounds.right() - half);
        let x = if left < right {
            home.center().x.clamp(left, right)
        } else {
            bounds.center().x
        };
        let lift = self.taskbar_lift.pos.clamp(0., 1.);
        let slide = if crate::bar_layout::animations_enabled() {
            7.0 * (1.0 - lift)
        } else {
            0.0
        };
        let bottom = (win.bottom() - lane.height).min(home.top()) - 8.0 + slide;
        Rect::from_center_size(Pos2::new(x, bottom - size.y * 0.5), size)
    }

    /// 内容直接嵌在任务栏里的程度：1 = 不画岛体底色，展开或弹出提示时降到 0。
    pub(crate) fn taskbar_embed(&self) -> f32 {
        if self.taskbar_lane.is_none() || self.settings.taskbar_pill || self.music_flyout_visible() {
            return 0.0;
        }
        1.0 - smoothstep(0.0, 0.35, self.taskbar_lift.pos)
    }

    /// 展开后胶囊原来的位置仍算悬停，鼠标从任务栏移向面板时不会收起。这里不接收点击。
    fn taskbar_bridge(&self, win: Rect, panel: Rect) -> Option<Rect> {
        let lane = self.taskbar_lane.filter(|_| self.open)?;
        if let Some(home) = self.music_taskbar_home(win) {
            // The transparent corridor is hover-only. Never consume desktop or taskbar clicks.
            return Some(Rect::from_min_max(
                Pos2::new(home.left().min(panel.left()), panel.bottom()),
                Pos2::new(home.right().max(panel.right()), home.top()),
            ));
        }
        // 歌词和未读图标也属于原来的悬停区域。
        let width = (self.base_size().0).min(lane.width);
        let x = win.center().x + lane.body_center(width);
        Some(Rect::from_min_max(
            Pos2::new(x - width / 2.0, panel.bottom().min(win.bottom())),
            Pos2::new(x + width / 2.0, win.bottom() + 1.0),
        ))
    }

    fn strip_request(&self) -> f32 {
        WIN_W
    }
    pub fn requested_horizontal_width(&self) -> f32 {
        if self.settings.in_taskbar() || self.taskbar_lane.is_some() || self.floating() {
            return self.card_canvas_width();
        }
        let wanted = self.strip_request().max(self.canvas_width());
        self.screen
            .map_or(wanted, |screen| wanted.min(screen.width().max(1.0)))
    }

    /// 0 = 药丸，1 = 完整面板（展开时可略超过 1）。

    pub fn progress(&self) -> f32 {
        let (bw, bh) = self.base_size();
        // 靠近细线时只放大点击目标，不提前显示面板内容。
        if !self.open
            && self.settings.expand_on_click
            && self.effective_minimal()
            && (if self.side() { self.w.pos } else { self.h.pos }) <= CLICK_BAR.1 + 0.5
        {
            return 0.0;
        }
        // 左右停靠时面板沿水平方向从边缘滑出，用宽度衡量展开程度。
        if self.side() {
            return (self.w.pos - bw) / (self.page_width.pos - bw).max(1.0);
        }
        (self.h.pos - bh) / (self.page_height.pos - bh).max(1.0)
    }

    fn expanded_height(&self) -> f32 {
        if self.show_lyrics && self.media.is_music() {
            music_player::SINGLE_H
        } else {
            PH
        }
    }
    pub fn frame(&mut self, ui: &mut egui::Ui, win: Rect, env: &Env) -> FrameOut {
        // 这一帧的工作副本：全屏隐藏时若触摸手势把灵动岛唤出，本帧剩余逻辑按“未隐藏”继续渲染。
        let mut env_storage = env.clone();
        let env = &mut env_storage;
        let ctx = ui.ctx().clone();
        let dt = match self.last_t {
            Some(t0) => (env.t - t0).clamp(0.0, 0.1) as f32,
            None => 0.0,
        };
        self.last_t = Some(env.t);
        self.t = env.t;
        self.touch_frame(&ctx, env);
        if env.fullscreen_hidden && self.touch_revealed() {
            env.fullscreen_hidden = false;
        }
        let was_hidden = std::mem::replace(&mut self.fullscreen_hidden, env.fullscreen_hidden);
        if env.fullscreen_hidden {
            ui.disable();
        }
        self.dt = dt;
        self.screen = env.screen;
        if !self.side() {
            self.horizontal_width = win.width();
        }
        self.strip_width = self.strip_width.max(self.strip_request());
        if !self.started {
            self.started = true;
            self.page_height.snap(self.expanded_height());
            self.page_width.snap(self.panel_width());
        }
        let mut cmds = Vec::new();
        self.update_media(env, &ctx);
        self.update_controls();
        #[cfg(windows)]
        if self.music_launcher.take_open_failure(&self.media.source) {
            self.say(crate::tr!(
                "未能唤起当前播放器，请从任务栏或托盘打开",
                "Open the current player from the taskbar or system tray."
            ));
            self.toast_below = !self.open;
        }
        if self.opts.fetch_lyrics {
            self.poll_lyrics();
            self.update_lyric_sync(env.screen_locked);
        }
        let pill = self.pill();
        let floating = self.floating();
        let top = win.top() + self.side_gap();
        let bottom = self.dock() == model::Dock::Bottom;
        let orient = |r: Rect| {
            if bottom {
                let axis = win.top() + win.bottom();
                Rect::from_min_max(
                    Pos2::new(r.left(), axis - r.bottom()),
                    Pos2::new(r.right(), axis - r.top()),
                )
            } else {
                r
            }
        };
        let side = self.side();
        let dock = self.dock();
        let p_prev = self.progress();
        let island_rect = self.island_rect(win, self.w.pos, self.h.pos);
        let offset = Vec2::ZERO;
        let home_before = self.music_taskbar_home(win);
        let flyout_before = home_before.filter(|_| self.music_flyout_visible());
        self.last_island = if let Some(home) = flyout_before {
            self.music_taskbar_card(win, home)
        } else {
            home_before.unwrap_or_else(|| island_rect.translate(offset))
        };
        let cx = self.last_island.center().x;
        let hit = if let Some(home) = home_before {
            if self.open {
                self.last_island
            } else {
                home
            }
        } else if floating {
            self.last_island
        } else if side {
            self.side_hit_rect(win, p_prev, self.page_height.pos)
                .translate(offset)
        } else {
            orient(self.hit_rect(cx, top, p_prev))
        };
        self.last_hit = hit;
        let over_bridge = self
            .taskbar_bridge(win, self.last_island)
            .zip(env.cursor)
            .is_some_and(|(r, c)| r.contains(c));
        let on_player = |point| hit.contains(point) || home_before.is_some_and(|home| home.contains(point));
        let inside = !env.fullscreen_hidden && env.cursor.is_some_and(|c| on_player(c) || over_bridge);
        let can_keep_hover = !env.fullscreen_hidden && !env.screen_locked && self.position_drag.is_none();
        if can_keep_hover
            && self.settings.player.enabled
            && env.cursor.is_some_and(on_player)
            && ctx.input(|i| i.pointer.secondary_clicked())
        {
            cmds.push(Cmd::IslandMenu(env.desktop_cursor));
        }
        let click_open = self.settings.expand_on_click
            && !self.open
            && can_keep_hover
            && !self.follow.minimal()
            && !self.touch_hover_guard
            && ui
                .interact(hit, ui.id().with("click-open-island"), egui::Sense::click())
                .clicked()
            && inside;
        if !can_keep_hover || !self.open && !self.hover_lock {
            self.hover_open_area = None;
        }
        let cursor_from_center = env.cursor.map(|c| c - win.center().to_vec2());
        let opening_area_hovered = self
            .hover_open_area
            .zip(cursor_from_center)
            .is_some_and(|(area, cursor)| area.contains(cursor));
        let page_hover = inside;
        if !inside && !opening_area_hovered {
            if self.touch_hover_guard {
                // 触摸收起后，系统会留下停在岛体位置上的模拟光标；指针在岛外稳定停留一阵才释放守卫。
                if env.cursor.is_some() {
                    let since = *self.touch_hover_out_since.get_or_insert(self.t);
                    if self.t - since >= TOUCH_HOVER_GUARD_RELEASE {
                        self.touch_hover_guard = false;
                        self.touch_hover_out_since = None;
                        self.hover_lock = false;
                    }
                } else {
                    self.touch_hover_out_since = None;
                }
            } else {
                self.hover_lock = false;
            }
        } else {
            self.touch_hover_out_since = None;
        }
        let mode_open = self.mode_menu.panel();
        if mode_open && (!can_keep_hover || !self.open || self.full_player.is_some()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) || i.pointer.secondary_clicked())
            || env.cancel_position_drag || !inside && env.primary_down == Some(true))
        {
            self.mode_menu.close();
        }
        if self.music_volume_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.music_volume_open = false;
        }
        let volume_dragging = ctx.is_being_dragged(egui::Id::new(("card-drag", true, "m-volume-track")))
            || ctx.is_being_dragged(egui::Id::new(("card-drag", true, "m-seek")));
        let (sizing, resize_cursor)=if mode_open {(false,None)}else{self.resize_card(&ctx,env,hit,home_before)};
        self.music_position_input(&ctx, env, hit, home_before, can_keep_hover, volume_dragging || sizing || mode_open);
        if opening_area_hovered && !page_hover && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.hover_lock = true;
        }
        // Allow a short click on a visible line even with instant hover enabled.
        // A stationary hover still expands the island, unlike a playback control.
        let on_caption = !self.open && self.compact_lyric_rect
            .zip(env.cursor).is_some_and(|(area, p)| area.contains(p));
        self.compact_lyric_rect = None;
        let page_hover = page_hover
            && !(on_caption && ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()))
            && (self.open
                || !env.cursor.is_some_and(|point| {
                    self.lyric_control_rects
                        .iter()
                        .any(|(edge, rect)| *edge == dock && rect.contains(point))
                }));
        self.lyric_control_rects.clear();
        let was_open = self.open;
        let blank_touch = crate::touch::take_blank_tap();
        if self.open
            && !self.hold_open
            && (self.t < self.touch_hold_until
                || self.t < self.touch_recent_until
                || self.t < self.forced_open_until)
        {
            let over_chrome = on_player;
            // 点在窗口透明边里的空白处：抬手时的触点不在岛体/通知上。
            let outside_tap = self.touch_tap.is_some_and(|p| !over_chrome(p));
            // 点在窗口外的屏幕空白处：原生低层钩子在触摸会话内直接记录；同时保留指针离开的兜底路径。
            let hook_tap = blank_touch;
            if outside_tap || hook_tap {
                self.hover_lock = true;
                self.hover_open_area = None;
                self.touch_hold_until = 0.0;
                self.touch_recent_until = 0.0;
                // 常驻图标页面的 4 秒强制展开也要让位给“点空白处立刻收起”。
                self.forced_open_until = 0.0;
                self.touch_reveal_until = 0.0;
                self.leave_since = Some(self.t - LEAVE_DELAY - 1.0);
            }
        }
        // Intentional clicks and pinned panels still work in a full-screen game.
        let hover_wants_open = (self.open || !self.settings.expand_on_click && !self.game_hover_guard)
            && (page_hover || self.open && opening_area_hovered)
            && !self.hover_lock
            && !self.touch_hover_guard;
        if blank_touch && mode_open {self.mode_menu.close();}
        let want = self.hold_open
            || self.mode_menu.panel()
            || hover_wants_open
            || (self.open && (self.t < self.forced_open_until || self.t < self.touch_hold_until))
            || volume_dragging || sizing || self.full_player.is_some();
        if let Some(wait) = self.tick_follow(env, was_hidden) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        let alpha = self.follow.alpha(env.t);
        if alpha < 1.0 {
            ui.multiply_opacity(alpha);
        }
        let want = want && !self.follow.minimal();
        let hover_delay = self.settings.expand_speed.hover_delay(self.effective_minimal());
        let hover_delay = if on_caption { hover_delay.max(0.36) } else { hover_delay };
        self.morph(want, hover_delay, env.t, dt);
        // 长条收窄后仍认原来的悬停位置，实际点击和滚轮继续按展开面板命中。
        if can_keep_hover && !was_open && self.open && hover_wants_open {
            self.hover_open_area = Some(hit.translate(-win.center().to_vec2()));
        }
        let p = self.progress();
        let (sx, sy) = self.drag_scale();
        // 拿起放大不能超出透明画布，否则两端会被切掉。
        let (max_w, max_h) = if side {
            (win.width(), win.height())
        } else {
            (win.width(), win.height())
        };
        let (w, h) = (
            (self.w.pos * sx).min((max_w - 24.0).max(self.w.pos)),
            (self.h.pos * sy).min((max_h - 24.0).max(self.h.pos)),
        );
        let panel = self.island_rect(win, w, h);
        let top = win.top() + self.side_gap();
        let home = self.music_taskbar_home(win);
        self.last_music_home = home;
        let detached = home.filter(|_| self.music_flyout_visible());
        let panel = if let Some(base) = detached {
            self.music_taskbar_card(win, base)
        } else {
            home.unwrap_or_else(|| panel.translate(offset))
        };
        let (w, h) = (panel.width(), panel.height());
        let p = if home.is_some() {
            if detached.is_some() {
                1.0
            } else {
                0.0
            }
        } else {
            p
        };
        let panel_zoom=if detached.is_some() {w/self.panel_width()}else{1.};
        let flyout_alpha = if detached.is_some() {
            smoothstep(0., 0.88, self.taskbar_lift.pos)
        } else {
            1.0
        };
        let cx = panel.center().x;
        let pc = anim::clamp01(p);
        let mut painter = ui.painter_at(ui.max_rect().expand(40.0));
        painter.multiply_opacity(flyout_alpha);
        let feather = 1.0 / ctx.pixels_per_point();
        let body = panel;
        let minimal_strip = self.effective_minimal() && !self.island_lyrics_active();
        let minimal_pill = minimal_strip && pc < 0.02;
        let flare = if minimal_pill || pill {
            0.0
        } else {
            lerp(5.0, FLARE, pc)
        };
        let k = (w / self.page_width.pos).clamp(0.3, 1.1);
        let thickness = if side { crate::side_dock::SIDE_BAR_W } else { BAR_H };
        let radius = if detached.is_some() {
            24.0*panel_zoom
        } else if pill {
            // Keep straight sides when closed and align the open corners with
            // the inset sleeve. All sizes are logical units, including at 150%.
            let short = w.min(h);
            self.music_closed_radius(short)
                .min(lerp(self.music_closed_radius(thickness), 24.0, pc))
        } else if !minimal_pill && self.show_lyrics && self.media.is_music() {
            lerp(12.5, 24.0 * k.min(1.0), pc)
        } else if minimal_pill {
            BAR_H_MIN / 2.0
        } else if pill {
            (w.min(h) * 0.5).min(lerp(thickness * 0.5, 26.0, pc))
        } else {
            lerp(12.5, RAD * k.min(1.0), pc)
        };
        let flare_h = lerp(8.0, FLARE_H, pc);
        let thick = glass::thickness(PH);
        let layer = painter.layer_id();
        let palette = self.island_palette();
        // 换色时跳过的图形范围（岛体底色、阴影、吉祥物）。
        let mut keep_colors: Vec<(usize, usize)> = Vec::new();
        // 毛玻璃：真实模糊下保留柔和投影增加层次；无模糊时阴影再减淡一些，保持轻盈。
        let shadow_k = glass::shadow_alpha(0.0, thick) / 0.12;
        let island_shadow = |r: Rect, flare: f32, flare_h: f32, radius: f32, strength: f32| {
            if pill {
                pill_shadow(&painter, r, radius, strength)
            } else if dock != model::Dock::Top {
                shape::shadow_docked(&painter, r, dock, flare, flare_h, radius, strength)
            } else {
                shape::shadow(&painter, r, flare, flare_h, radius, strength)
            }
        };
        // 拿起时投影加深，像被从屏幕边缘提起来。
        let lifted = self.drag_lift.pos.clamp(0.0, 1.2);
        let shadow_k = if pill {
            if detached.is_some() {
                shadow_k * 0.52
            } else if self.taskbar_lane.is_some() || side {
                0.0
            } else {
                shadow_k * 0.72
            }
        } else {
            shadow_k
        };
        let snap_bounds = self.draw_snap_pulse(
            &painter, body, radius, flare, flare_h, detached.is_some(),
        );
        island_shadow(
            body,
            flare,
            flare_h,
            radius,
            (smoothstep(0.1, 0.9, pc) + lifted * 0.9) * shadow_k,
        );
        if self.settings.player.album_color {
            let art = self.music_artwork.as_ref().map(|(_, texture)| texture.id());
            if art != self.fluid_art || self.media.title != self.fluid_title {
                let tint = if self.media.title.is_empty() {
                    crate::fluid::Fluid::neutral()
                } else if let Some((image, _)) = &self.music_artwork {
                    crate::fluid::Fluid::tint_from_image(image)
                } else {
                    crate::fluid::Fluid::tint_from_title(&self.media.title)
                };
                self.fluid.set_tint(tint);
                self.fluid_art = art;
                self.fluid_title.clone_from(&self.media.title);
            }
            self.fluid.advance(env.t);
        }
        let embed = self.taskbar_embed();
        let mut body_painter = painter.clone();
        if embed > 0.0 {
            body_painter.multiply_opacity(1.0 - embed);
            // 极淡的底：分层画面据此确认岛体已经画好，鼠标也不会从字缝漏到任务栏。
            painter.rect_filled(body, radius, Color32::from_black_alpha(3));
            let hover =
                ctx.animate_bool_with_time(egui::Id::new("taskbar-hover"), inside && !self.open, 0.12)
                    * embed;
            let highlight = if self.taskbar_slot.is_some_and(|slot| slot.light) {
                Color32::from_rgba_premultiplied(150, 150, 150, 150)
            } else {
                Color32::from_rgba_premultiplied(20, 20, 20, 20)
            };
            painter.rect_filled(body, 5.0, paint::alpha(highlight, hover));
        }
        self.paint_body(&body_painter, body, flare, flare_h, radius, feather);
        if lifted > 0.01 && !pill {
            self.paint_lift_halo(&painter, body, flare, flare_h, radius, lifted.min(1.0));
        }
        let arrival = 1.0 - smoothstep(0.0, 0.12, (self.t - self.crossed_at) as f32);
        if !pill && (self.seam_guide > 0.01 || arrival > 0.0) {
            let (center, along) = match dock {
                model::Dock::Left => (body.left_center() + Vec2::X * 2.0, Vec2::Y),
                model::Dock::Right => (body.right_center() - Vec2::X * 2.0, Vec2::Y),
                model::Dock::Bottom => (body.center_bottom() - Vec2::Y * 2.0, Vec2::X),
                model::Dock::Top => (body.center_top() + Vec2::Y * 2.0, Vec2::X),
            };
            let strength = self.seam_guide.max(arrival);
            let length = lerp(6.0, 20.0, strength) * (1.0 - 0.45 * arrival);
            painter.line_segment(
                [center - along * length, center + along * length],
                egui::Stroke::new(2.5_f32, Color32::from_white_alpha((210.0 * strength) as u8)),
            );
        }
        let content_from = crate::skin_paint::shape_count(&ctx, layer);
        let reveal = if detached.is_some() {
            flyout_alpha
        } else if self.open {
            smoothstep(0.50, 0.97, p)
        } else {
            smoothstep(0.55, 0.92, p)
        };
        self.reveal = reveal;
        let mut origin = self.content_origin(win) + offset;
        if home.is_some() || floating {
            origin = panel.min;
        } else if bottom {
            origin.y = panel.top();
        }
        let clip = panel.intersect(win);
        let base = Card::new(ui, origin, clip).scaled(0.,0.,panel_zoom);
        let base = if sizing {base.ghost()}else{base};
        self.cursor_local = env.cursor.map(|p| base.to_local(p));
        self.music_capsule(&base, panel, p, env, &mut cmds);
        if reveal > 0.004 {
            let dy = if detached.is_some() {
                0.0
            } else {
                (1.0 - reveal) * -5.0
            };
            let c = base.shifted(0.0, dy).faded(reveal);
            let c = if reveal < 0.6 || detached.is_some() && !self.open {
                c.ghost()
            } else {
                c
            };
            // During an edge drag the controls are passive. Reuse a single
            // high-resolution typography layout, then transform only this
            // card's primitives. No new glyph atlas for every subpixel zoom.
            let projection = (sizing && detached.is_some() && panel_zoom > 0.).then(|| {
                egui::emath::TSTransform::new(c.origin.to_vec2(), panel_zoom / 2.)
            });
            let mut content = c;
            if let Some(transform) = projection {
                content.origin = Pos2::ZERO;
                content.s = 2.;
                content.painter.set_clip_rect(transform.inverse().mul_rect(clip));
            }
            let start = projection.map(|_| ctx.graphics_mut(|g| g.entry(layer).next_idx()));
            self.panel_body(&content, env, &mut cmds);
            if !self.toast_below {
                self.toast_layer(&content, 106.);
            }
            if let Some((start, transform)) = start.zip(projection) {
                ctx.graphics_mut(|g| {
                    let shapes = g.entry(layer);
                    shapes.transform_range(start, shapes.next_idx(), transform);
                });
            }
        }
        if let Some(rect) = detached {
            let from = crate::skin_paint::shape_count(&ctx, layer);
            self.music_taskbar_resident(ui, rect, env, &mut cmds);
            keep_colors.push((from, crate::skin_paint::shape_count(&ctx, layer)));
        }
        // 岛下的确认提示使用独立裁剪区域，收起时跟随岛体下沿。
        let floating_toast = if self.toast_below && self.toast.is_some() {
            // 侧边停靠：提示出现在胶囊正下方，靠边时向内挪，保证完整显示。
            let toast_origin = if side {
                let center = if dock == model::Dock::Left {
                    panel.center().x.max(win.left() + 90.0)
                } else {
                    panel.center().x.min(win.right() - 90.0)
                };
                Pos2::new(center - self.page_width.pos / 2.0, panel.top())
            } else if let Some(lane) = self.taskbar_lane {
                // 胶囊在任务栏里，提示放到任务栏上方，靠屏幕边时向内挪。
                let bounds = self.screen.map_or(win, |screen| screen.intersect(win));
                let (low, high) = (bounds.left() + 176.0, bounds.right() - 176.0);
                let center = if low <= high {
                    panel.center().x.clamp(low, high)
                } else {
                    bounds.center().x
                };
                Pos2::new(
                    center - self.page_width.pos / 2.0,
                    panel.top().min(win.bottom() - lane.height),
                )
            } else {
                origin
            };
            let from = crate::skin_paint::shape_count(&ctx, layer);
            let toast = self.toast_layer(
                &Card::new(ui, toast_origin, win),
                if bottom { -36.0 } else { h + 8.0 },
            );
            // 提示有自己的底色，不跟着任务栏取色。
            if embed > 0.5 {
                keep_colors.push((from, crate::skin_paint::shape_count(&ctx, layer)));
            }
            toast
        } else {
            None
        };
        self.touch_finish_open_tap();
        if click_open && !self.open && !cmds.iter().any(|cmd| matches!(cmd, Cmd::Media(Transport::Seek(_)))) {
            self.hover_lock = false;
            self.leave_since = None;
            // A side capsule can be taller than the open card. Keep the click
            // origin alive through the transition just like a hover opening.
            self.hover_open_area = Some(hit.translate(-win.center().to_vec2()));
            self.expand_page();
            ctx.request_repaint();
        }

        // ---------- 输出 ----------
        let rel = |r: Rect| r.translate(-win.min.to_vec2());
        let mut region = if side {
            // 侧边：面板从边缘滑出，区域包含肩部（沿边缘上下）与外侧阴影，并一直延伸到屏幕边缘。
            let r = if p > 0.02 || self.open {
                let height = self.expanded_height().max(self.h.pos) * 1.08 + FLARE * 2.0 + 24.0;
                self.island_rect(win, self.panel_width().max(self.w.pos) + 20.0, height)
                    .union(panel.expand(20.0))
            } else {
                let (bw, bh) = self.base_size();
                self.island_rect(win, bw * SWELL.1 + 14.0, bh * SWELL.0 + FLARE + 16.0)
                    .union(panel.expand(12.0))
            };
            if dock == model::Dock::Left {
                Rect::from_min_max(Pos2::new(win.left(), r.top()), r.max)
            } else {
                Rect::from_min_max(r.min, Pos2::new(win.right(), r.bottom()))
            }
        } else if p > 0.02 || self.open {
            let height = self.expanded_height().max(self.h.pos) * 1.08 + 16.0;
            // 常驻条比展开面板宽时（比如开了综合监测），展开开头和收起末尾岛还比面板宽；
            // 窗口区域按当前岛宽取大，否则两侧会被系统按面板宽度直接切掉。
            Rect::from_center_size(
                Pos2::new(cx, top + height / 2.0),
                Vec2::new(self.panel_width().max(self.w.pos) + FLARE * 2.0 + 56.0, height),
            )
        } else {
            let (bw, bh) = self.base_size();
            Rect::from_center_size(
                Pos2::new(cx, top + (bh * SWELL.1 + 12.0) / 2.0),
                Vec2::new(bw * SWELL.0 + 24.0, bh * SWELL.1 + 12.0),
            )
        };
        region = if floating { panel.expand(20.) } else { orient(region) };
        if self.drag_lift.pos.abs() > 0.005 || self.drag_stretch.pos.abs() > 0.001 {
            region = region.union(panel.expand2(Vec2::new(18.0, 22.0)));
        }
        if let Some(r) = snap_bounds {
            region = region.union(r);
        }
        if let Some(rect) = detached {
            region = panel.expand(20.0).union(rect.expand(1.0)).union(region);
            region.max.y = win.bottom();
        } else if pill && bottom {
            region.max.y = if self.open && self.taskbar_lane.is_some() {
                panel.bottom() + PILL_GAP
            } else {
                win.bottom()
            };
        } else if pill && !side && !floating {
            region.min.y = region.min.y.min(win.top());
        }
        // 浅色皮肤：把这一帧岛体内容统一换成皮肤配色。
        if let Some(palette) = palette {
            let end = crate::skin_paint::shape_count(&ctx, layer);
            let mut ranges = Vec::new();
            let mut at = content_from;
            keep_colors.sort();
            for (from, to) in keep_colors {
                if from > at {
                    ranges.push((at, from));
                }
                at = at.max(to);
            }
            if end > at {
                ranges.push((at, end));
            }
            crate::skin_paint::recolor_layer(&ctx, layer, &ranges, &palette);
        }
        // 原生裁剪还需包含悬停提示；只扩大绘制区域，保持桌面点击穿透。
        let mut tooltips = Vec::new();
        ctx.memory(|memory| {
            for layer in memory.areas().visible_layer_ids() {
                if layer.order == egui::Order::Tooltip {
                    if let Some(rect) = memory.area_rect(layer.id) {
                        region = region.union(rect.expand(12.0));
                        tooltips.push(rect);
                    }
                }
            }
        });
        // 原生模糊与窗口裁剪共用岛体和浮层的绘制轮廓。
        let outlines = || {
            let outline = |r: Rect, flare: f32, flare_h: f32, radius: f32| {
                if pill {
                    GlassShape::Round(rel(r), radius.min(r.height().min(r.width()) * 0.5))
                } else if dock != model::Dock::Top {
                    GlassShape::Docked {
                        rect: rel(r),
                        dock,
                        flare,
                        flare_h,
                        radius,
                    }
                } else {
                    GlassShape::Notch {
                        rect: rel(r),
                        flare,
                        flare_h,
                        radius,
                    }
                }
            };
            let mut shapes = vec![outline(body, flare, flare_h, radius)];
            if let Some(rect) = detached {
                shapes.push(GlassShape::Round(
                    rel(rect),
                    self.music_closed_radius(rect.height()),
                ));
            }
            if let Some(r) = floating_toast {
                shapes.push(GlassShape::Round(rel(r), 11.0));
            }
            shapes.extend(tooltips.iter().map(|r| GlassShape::Round(rel(*r), 6.0)));
            shapes
        };
        // 常驻条两端的动画留白不能盖住相邻窗口按钮。
        let resident_clip = (!self.open
            && (!side && !minimal_strip)
            && pc <= 0.1
            && lifted < 0.001
            && self.drag_stretch.pos.abs() <= 0.001
            && self.w.settled(self.panel_width())
            && self.h.settled(self.expanded_height())
            && snap_bounds.is_none())
        .then(&outlines);
        let glass_region = env
            .opaque_surface
            .then(|| resident_clip.clone().unwrap_or_else(outlines));
        self.update_position_drag(&ctx, env, dt);
        let resizing = sizing || self.taskbar_lane.is_some() && !self.taskbar_lift.settled(1.0)
            || !self.w.settled(self.panel_width())
            || !self.h.settled(self.expanded_height());
        let lyric_glide = music_player::transitioning(&ctx, self.t);
        let interactive_transition = lyric_glide
            || resizing
            || self.position_drag.is_some()
            || self.drag_glide.is_some()
            || !self.drag_lift.settled(1.0)
            || !self.drag_stretch.settled(1.0)
            || snap_bounds.is_some()
            || self.follow.minimal();
        let transitioning = interactive_transition
            || self.hover_since.is_some() && !self.open
            || self.leave_since.is_some()
            || self.toast.is_some();
        let tinting = self.settings.player.album_color && self.fluid.animating();
        let ambient = (self.media.playing && (self.open || !minimal_pill)) || tinting;
        let animating = transitioning || ambient;
        let quiet = !self.open && !inside && !self.settings_open && !transitioning && !tinting;
        let repaint_after = if self.mode_menu.panel() && !interactive_transition {
            Duration::from_millis(33)
        } else if interactive_transition {
            env.interaction_interval
        } else if quiet && self.music_clock() {
            // Input, foreground, display and media changes still wake the viewport immediately.
            // The native host shortens this fallback at the next change of minute.
            Duration::from_secs(5)
        } else if quiet && ambient {
            Duration::from_millis(50)
        } else if self.open && self.media.playing && crate::bar_layout::animations_enabled()
            && ctx.style().animation_time>0. {
            playback_period(env.interaction_interval)
        } else if animating {
            Duration::from_secs_f64(1. / 30.)
        } else {
            Duration::from_secs(1)
        };
        cmds.append(&mut self.pending);
        let next_hit = if let Some(rect) = home {
            if self.open {
                panel
            } else {
                rect
            }
        } else if floating {
            panel
        } else if side {
            self.side_hit_rect(win, self.progress(), self.page_height.pos)
                .translate(offset)
        } else {
            orient(self.hit_rect(cx, top, self.progress()))
        };
        let geometry_transitioning = resizing
            || !self.drag_lift.settled(1.0)
            || !self.drag_stretch.settled(1.0)
            || self.position_drag.is_some()
            || self.drag_glide.is_some()
            || self.hover_since.is_some() && !self.open
            || self.leave_since.is_some();
        if self.position_drag.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if let Some(icon)=resize_cursor {
            ctx.set_cursor_icon(icon);
        }
        FrameOut {
            geometry_transitioning,
            region: rel(floating_toast
                .into_iter()
                .fold(region, Rect::union)
                .intersect(ui.max_rect())),
            glass: glass_region.filter(|_| alpha >= 0.5),
            handoff_hidden: env.opaque_surface && alpha < 0.5,

            resident_clip,
            hit: rel(next_hit),
            watch_outside_hover: opening_area_hovered && !inside
                || self.open
                    && (over_bridge || self.t < self.touch_hold_until || self.t < self.touch_recent_until),
            click_through: minimal_strip && !self.open && self.position_drag.is_none(),
            resident_hit: detached.filter(|_| self.open).map(rel),
            expanded: self.open,
            animating,
            interactive_transition,
            repaint_after,
            cmds,
        }
    }
    fn hit_rect(&self, cx: f32, top: f32, p: f32) -> Rect {
        let r = self.hit_rect_base(cx, top, p);
        // 胶囊离屏幕顶边有一段空隙：把光标推到屏幕最顶端也要能唤出岛。
        if self.pill() {
            // 收起时一直延伸到屏幕边，展开后让出任务栏上的按钮。
            let gap = if self.open { PILL_GAP } else { self.side_gap() };
            Rect::from_min_max(Pos2::new(r.left(), r.top() - gap), r.max)
        } else {
            r
        }
    }

    fn hit_rect_base(&self, cx: f32, top: f32, p: f32) -> Rect {
        if self.effective_minimal() && !self.open {
            let (width, height) = self.base_size();
            let width = self.w.pos.min(width);
            let height = self.h.pos.min(height);
            Rect::from_min_size(Pos2::new(cx - width / 2.0, top), Vec2::new(width, height))
        } else if p > 0.04 || self.open {
            let width = self.panel_width();
            Rect::from_min_size(
                Pos2::new(cx - width / 2.0 - 4.0, top),
                Vec2::new(width + 8.0, self.expanded_height() + 2.0),
            )
        } else {
            let (bw, bh) = self.base_size();
            // 任务栏里的胶囊有一端固定，胀大时中心会移动，命中区要跟着变宽，否则停在固定端的鼠标会反复进出。
            let max_w = if self.taskbar_lane.is_some() {
                bw * SWELL.0
            } else {
                bw
            };
            let (hit_w, hit_h) = (self.w.pos.min(max_w), bh + 4.0);
            Rect::from_min_size(Pos2::new(cx - hit_w / 2.0, top), Vec2::new(hit_w, hit_h))
        }
    }
    pub(crate) fn island_palette(&self) -> Option<crate::skin_paint::Palette> {
        // 没有岛体底色时，文字按任务栏的深浅取色。
        if self.taskbar_embed() > 0.5 {
            return Some(if self.taskbar_slot.is_some_and(|slot| slot.light) {
                crate::skin_paint::TASKBAR_LIGHT
            } else {
                crate::skin_paint::GLASS_DARK
            });
        }
        self.skin_palette()
    }
    pub fn effective_skin(&self) -> model::Skin {
        self.settings.skin
    }
    pub(crate) fn skin_palette(&self) -> Option<crate::skin_paint::Palette> {
        (self.settings.skin == model::Skin::Cream).then_some(crate::skin_paint::SOLID_LIGHT)
    }

    fn paint_body(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        flare: f32,
        flare_h: f32,
        radius: f32,
        feather: f32,
    ) -> egui::layers::ShapeIdx {
        if self.pill() {
            // The notch mesh deliberately omits the top feather. A freestanding
            // rounded rectangle needs one continuous antialiased boundary instead.
            return self.music_rounded_surface(painter, rect, radius);
        }

        if self.settings.player.album_color {
            let (map, frame) = shape::EdgeMap::of(rect, self.dock());
            let rows = shape::sections(frame, flare, flare_h, radius);
            let music_tint = self.music_surface_color();
            let mut mesh = shape::shade_mesh(frame, rows, feather, &|x, y| {
                let p = map.apply(Pos2::new(x, y)) - rect.min;
                self.sleeve_ground(
                    music_tint,
                    p.x / rect.width().max(1.),
                    p.y / rect.height().max(1.),
                )
            });
            if self.dock() != model::Dock::Top {
                for vertex in &mut mesh.vertices {
                    vertex.pos = map.apply(vertex.pos);
                }
            }
            return painter.add(egui::Shape::mesh(mesh));
        }

        shape::fill_docked(
            painter,
            rect,
            self.dock(),
            flare,
            flare_h,
            radius,
            self.glass_fill(),
            feather,
        )
    }
    fn glass_fill(&self) -> Color32 {
        if let Some(palette) = self.skin_palette() {
            let [r, g, b] = palette.paper;
            Color32::from_rgb(r, g, b)
        } else {
            Color32::BLACK
        }
    }
    /// 拿起时沿岛体轮廓的一圈柔光：外圈宽而淡，内圈细而亮。
    fn paint_lift_halo(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        flare: f32,
        flare_h: f32,
        radius: f32,
        amount: f32,
    ) {
        if rect.width() < 10.0 || rect.height() < 10.0 {
            return;
        }
        let pill = self.pill();
        let dock = self.dock();
        for (grow, width, alpha) in [(2.0f32, 4.0f32, 22.0f32), (0.5, 1.2, 90.0)] {
            let stroke = egui::Stroke::new(width, Color32::from_white_alpha((alpha * amount) as u8));
            let edge = rect.expand(grow);
            if pill {
                let r = radius.min(rect.height().min(rect.width()) * 0.5) + grow;
                painter.rect_stroke(edge, r, stroke, egui::StrokeKind::Middle);
            } else if dock != model::Dock::Top {
                painter.add(egui::Shape::line(
                    shape::outline_docked(edge, dock, flare, flare_h, radius + grow),
                    stroke,
                ));
            } else {
                painter.add(egui::Shape::line(
                    shape::outline(edge, flare, flare_h, radius + grow),
                    stroke,
                ));
            }
        }
    }

    fn update_position_drag(&mut self, ctx: &egui::Context, env: &Env, dt: f32) {
        let limit = model::ISLAND_OFFSET_MAX as f32;
        let mut seam_strength = 0.0;
        if self.position_drag.is_none() {
            self.grab_cursor = env.desktop_cursor;
        }
        if let Some(mut drag) = self.position_drag.take() {
            let current_id = self.island_display_id().to_owned();
            let monitor = if current_id == drag.original_display {
                drag.original_monitor.as_ref()
            } else {
                Some(&current_id)
            };
            let disconnected = monitor.is_some_and(|id| !self.displays.iter().any(|d| d.id == *id));
            if disconnected
                || env.screen_locked
                || env.fullscreen_hidden
                || env.cancel_position_drag
                || ctx.input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.set_island_display(drag.original_display);
                (self.settings.dock, self.settings.island_offset) = drag.original;
                (self.settings.taskbar, self.settings.taskbar_spot) = drag.taskbar;
                self.settings.player.floating_position = drag.original_float;
                self.drag_glide = None;
                self.drag_stretch.target = 0.0;
                self.hover_lock = true;
                self.center_locked = false;
                self.snap_pulse = None;
                self.crossed_at = f64::NEG_INFINITY;
                self.seam_guide = 0.0;
                return;
            }
            let mut speed = 0.0;
            let mut geometry = env.cursor.zip(env.screen).map(|(p, r)| (p - r.min, r.size()));
            let mut floating_geometry = None;
            let mut crossed = false;
            let mut seam = None;
            let mut bottom_inset = 0.0;
            let mut crossed_to = None;
            if let (Some(point), Some(active)) = (
                env.desktop_cursor,
                crate::display_layout::selected(&self.displays, &current_id),
            ) {
                let zoom = self.settings.island_scale() * ctx.zoom_factor();
                let target = crate::display_layout::drag_target(&self.displays, active, point, zoom);
                crossed = target.id != active.id;
                let scale = target.scale(self.island_scale_on(target, ctx.zoom_factor()) * ctx.zoom_factor());
                let b = target.dock_bounds(self.dock(), self.settings.avoids_top_bar());
                let work = target.work;
                if work.right > work.left && work.bottom > work.top {
                    floating_geometry = Some((
                        Vec2::new((point.0-work.left) as f32,(point.1-work.top) as f32)/scale,
                        Vec2::new((work.right-work.left) as f32,(work.bottom-work.top) as f32)/scale,
                    ));
                }
                if self.dock() != model::Dock::Bottom {
                    bottom_inset = (b.bottom - target.bottom_edge()) as f32 / scale;
                }
                geometry = Some((
                    Vec2::new((point.0 - b.left) as f32, (point.1 - b.top) as f32) / scale,
                    Vec2::new((b.right - b.left) as f32, (b.bottom - b.top) as f32) / scale,
                ));
                seam = self
                    .displays
                    .iter()
                    .filter(|d| d.id != target.id)
                    .filter_map(|d| crate::display_layout::shared_edge(target.bounds, d.bounds, point))
                    .map(|(depth, dock)| (depth as f32 / scale, dock))
                    .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
                if crossed {
                    crossed_to = Some(if Some(&target.id) == drag.original_monitor.as_ref() {
                        drag.original_display.clone()
                    } else {
                        target.id.clone()
                    });
                    self.crossed_at = self.t;
                    self.center_locked = false;
                }
            }
            if let Some(id) = crossed_to {
                self.set_island_display(id);
            }
            let was_docked = self.settings.in_taskbar();
            let was_free = self.floating();
            let previous_edge = self.dock();
            let ppp = ctx.pixels_per_point();
            let fast = env.desktop_cursor.map_or_else(|| false, |(x,y)| {
                drag.speed.sample(Pos2::new(x as f32,y as f32), self.t, ppp)
            });
            // An intentional pull is still needed to leave a taskbar. Never
            // grab a new taskbar or seam in the middle of a fast pass.
            let docked = (!fast || was_docked && !crossed)
                && self.drag_into_taskbar(&mut drag, env.desktop_cursor, ppp);
            if let Some((cursor, size)) = geometry.filter(|_| !docked) {
                let edges = [
                    (model::Dock::Top, cursor.y.max(0.0)),
                    (model::Dock::Left, cursor.x.max(0.0)),
                    (model::Dock::Right, (size.x - cursor.x).max(0.0)),
                    (model::Dock::Bottom, (size.y - bottom_inset - cursor.y).max(0.0)),
                ];
                let &(nearest, distance) = edges.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                let current = edges.iter().find(|(dock, _)| *dock == previous_edge).unwrap().1;
                // Different entry and exit distances prevent flicker while
                // turning a corner. Keep tracking an existing edge along it.
                let stay = !was_free && !was_docked && !crossed
                    && current <= 62. && (distance + 18. >= current || fast);
                if !stay && (fast || distance > 36.) {
                    let (point, space) = floating_geometry.unwrap_or((cursor, size));
                    self.move_freely(&drag, point, space);
                } else {
                    let switch = !stay;
                    self.settings.player.floating_position = None;
                    self.settings.taskbar = false;
                    if switch {
                        self.settings.dock = nearest;
                    }
                    if let Some((depth, _)) = seam.filter(|(_, dock)| *dock == self.dock()) {
                        seam_strength = (1.0 - smoothstep(16.0, 72.0, depth)) * smoothstep(-16.0, 0.0, depth);
                    }
                    let (position, length, extent, start) = if self.side() {
                        (cursor.y, size.y, crate::side_dock::SIDE_HALF_EXTENT, drag.start.y)
                    } else {
                        (cursor.x, size.x, self.strip_half_extent(), drag.start.x)
                    };
                    let travel = (length / 2.0 - extent).max(0.0);
                    let raw = if travel <= 0.0 {
                        0.0
                    } else if switch {
                        let grip = if was_free && !self.side() {drag.grip.x} else {0.};
                        (position - grip - length / 2.0) / travel * limit
                    } else {
                        drag.offset + (position - start) / travel * limit
                    };
                    let raw = raw.clamp(-limit, limit);
                    let original = Some(drag.original.1 as f32).filter(|_| {
                        !drag.taskbar.0
                            && self.dock() == drag.original.0
                            && self.island_display_id() == drag.original_display
                    });
                    // 起点吸附最多 12 个逻辑点，避免宽屏上短拖被吞掉。靠近中线的起点也不能一按就跳到居中。
                    let start_range = DRAG_MAGNET.min(12.0 * limit / travel.max(1.0));
                    let center_range = if self.center_locked {
                        CENTER_RELEASE
                    } else {
                        DRAG_MAGNET
                    };
                    let centered = !fast && raw.abs()
                        <= match original {
                            Some(0.0) => start_range,
                            Some(pos) => center_range.min(pos.abs() / 2.0),
                            None => center_range,
                        };
                    if centered && (!self.center_locked || was_docked || was_free || previous_edge != self.dock()) {
                        self.acknowledge(snap_feedback::Target::Edge(self.dock()));
                    } else if !centered {
                        self.snap_pulse = None;
                    }
                    self.center_locked = centered;
                    let target = if centered {
                        0.0
                    } else if fast || was_free || drag.original_float.is_some() {
                        raw
                    } else {
                        original.filter(|p| (raw - p).abs() <= start_range).unwrap_or(raw)
                    };
                    self.settings.island_offset = target.round() as i32;
                    let glide = self
                        .drag_glide
                        .get_or_insert_with(|| anim::Spring::new(drag.offset, GLIDE_FOLLOW.0, GLIDE_FOLLOW.1));
                    glide.target = target;
                    if fast { glide.snap(target); }
                    if switch {
                        // 换边时画布横竖互换，位置和外形直接到位，避免从旧边缘滑过去。
                        glide.snap(target);
                        drag.start = cursor;
                        drag.offset = raw;
                        let (bw, bh) = self.base_size();
                        self.w.snap(bw);
                        self.h.snap(bh);
                        self.drag_stretch.snap(0.0);
                    }
                    if travel > 0.0 {
                        speed = self.drag_glide.map_or(0.0, |g| g.vel.abs() / limit * travel);
                    }
                }
            }
            self.drag_stretch.target = (speed / STRETCH_SPEED).min(1.0) * STRETCH_MAX;
            if !env
                .primary_down
                .unwrap_or_else(|| ctx.input(|i| i.pointer.primary_down()))
            {
                self.position_drag = None;
                self.hover_lock = true;
                self.drag_stretch.target = 0.0;
                // 有空位却没放进去：任务栏停在高层，暂时挂不上。
                if docked && was_docked && self.taskbar_drop.is_some() && self.taskbar_slot.is_none() {
                    self.say(crate::tr!(
                        "任务栏暂时被系统占用，恢复后自动放进去",
                        "The taskbar is busy. The island will move in when it is ready"
                    ));
                    self.toast_below = true;
                }
                if let Some(glide) = &mut self.drag_glide {
                    glide.tune(GLIDE_SETTLE.0, GLIDE_SETTLE.1);
                    glide.target = self.settings.island_offset as f32;
                }
                if self.island_display_id() != drag.original_display
                    || (self.dock(), self.settings.island_offset) != drag.original
                    || self.settings.player.floating_position != drag.original_float
                    || (self.settings.taskbar, self.settings.taskbar_spot) != drag.taskbar
                {
                    self.settings.save();
                }
            } else {
                self.position_drag = Some(drag);
            }
        }
        self.seam_guide = anim::approach(self.seam_guide, seam_strength, 24.0, dt);
        self.drag_lift.target = if self.position_drag.is_some() { 1.0 } else { 0.0 };
        self.drag_lift.step(dt);
        self.drag_stretch.step(dt);
        if let Some(glide) = &mut self.drag_glide {
            glide.step(dt);
            if self.position_drag.is_none() && glide.settled(limit) {
                self.drag_glide = None;
            }
        }
        if self.position_drag.is_none() {
            self.center_locked = false;
        }
    }

    pub fn dragging_position(&self) -> bool {
        self.position_drag.is_some()
    }

    /// 岛体不抢键盘焦点，拖动期间仍需接收系统的 Esc 和松手状态。
    pub fn needs_drag_input(&self) -> bool {
        self.dragging_position() || self.card_resize.is_some() || self.mode_menu.panel()
    }
    /// 拖动中和落位期间窗口使用的位置（-1 … 1，不取整）；其余时候就是保存的位置。
    pub fn placement_offset(&self) -> f32 {
        let limit = model::ISLAND_OFFSET_MAX as f32;
        self.drag_glide.map_or(self.settings.island_offset_ratio(), |g| {
            (g.pos / limit).clamp(-1.0, 1.0)
        })
    }

    /// 拿起与速度拉伸带来的外形缩放：(宽, 高)。
    fn drag_scale(&self) -> (f32, f32) {
        if self.floating() { return (1.,1.); }
        let lift = self.drag_lift.pos.max(0.0);
        let stretch = self.drag_stretch.pos.max(0.0);
        let along = 1.0 + LIFT_SCALE.0 * lift + stretch;
        let arrival = 1.0 - smoothstep(0.0, 0.12, (self.t - self.crossed_at) as f32);
        let across = (1.0 + LIFT_SCALE.1 * lift - stretch * 0.5) * (1.0 - 0.22 * arrival);
        if self.side() {
            (across, along)
        } else {
            (along, across)
        }
    }

    /// Horizontal movement stays in the taskbar. An intentional upward
    /// pull clears the magnetic band. Re-entry requires touching the bar.
    fn drag_into_taskbar(&mut self, drag: &mut PositionDrag, cursor: Option<(i32, i32)>, ppp:f32) -> bool {
        let was=self.settings.in_taskbar();
        let Some(point)=cursor else{return was;};
        let display=crate::display_layout::selected(&self.displays,self.island_display_id());
        let scale=display.map_or(1.0,|d|d.scale(1.0));
        let bounds=display.map(|d|d.bounds);
        let slot=self.taskbar_drop.or(self.taskbar_slot).filter(|s|bounds.is_none_or(|b|
            s.bar.left>=b.left && s.bar.right<=b.right && (s.bar.bottom-b.bottom).abs()<=2));
        let bar=slot.map(|s|s.bar).or_else(||{
            // During a monitor handoff Explorer needs a moment to report a
            // new gap. Use its work area only to maintain an existing drag.
            let d=display.filter(|d|was && d.auto_bottom==0 && d.work.bottom<d.bounds.bottom)?;
            Some(crate::display_layout::Bounds{top:d.work.bottom,..d.bounds})
        });
        let Some(bar)=bar else{
            if was && self.taskbar_drop.is_none() && self.taskbar_slot.is_none() &&
                drag.from.is_some_and(|(_,y)|y-point.1<(84.*scale) as i32) {return true;}
            self.settings.taskbar=false;
            return false;
        };
        let rise=((bar.bottom-bar.top) as f32*1.45).max(64.*scale).round() as i32;
        let top=bar.top-if was {rise}else{0};
        if !(bar.left..bar.right).contains(&point.0) || !(top..=bar.bottom).contains(&point.1){
            self.settings.taskbar=false;
            drag.grip_x=0.;
            return false;
        }
        let width=(bar.right-bar.left).max(1) as f32;
        let x = (point.0 - bar.left) as f32 - drag.grip_x;
        let mid = width * 0.5;
        let range = if was && self.center_locked { 16. } else { 8. };
        let centered = !drag.speed.fast() && (x - mid).abs() <= range * ppp && slot.is_some_and(|slot| {
            let half = self.taskbar_desired_width() * ppp * 0.5;
            let center = bar.left as f32 + mid;
            center - half >= slot.left as f32 && center + half <= slot.right as f32
        });
        if centered && (!was || !self.center_locked) {
            self.acknowledge(snap_feedback::Target::Taskbar);
        } else if !centered {
            self.snap_pulse = None;
        }
        self.settings.taskbar_spot = model::TaskbarSpot::from_fraction(if centered { 0.5 } else { x / width });
        self.settings.player.floating_position = None;
        self.settings.dock = model::Dock::Bottom;
        self.settings.taskbar = true;
        self.settings.island_offset = 0;
        self.drag_glide = None;
        self.center_locked = centered;
        if !was {
            let (bw, bh) = self.base_size();
            self.w.snap(bw);
            self.h.snap(bh);
            self.drag_stretch.snap(0.0);
        }
        true
    }

    fn start_position_drag(&mut self, start: Pos2, screen: Rect) {
        if self.settings.player.position_locked {
            return;
        }
        let offset = self.settings.island_offset;
        let original_monitor =
            crate::display_layout::selected(&self.displays, self.island_display_id()).map(|d| d.id.clone());
        self.position_drag = Some(PositionDrag {
            original_display: self.island_display_id().to_owned(),
            original_monitor,
            start: start - screen.min,
            offset: offset as f32,
            original: (self.dock(), offset),
            taskbar: (self.settings.taskbar, self.settings.taskbar_spot),
            from: self.grab_cursor,
            grip_x: 0.,
            grip: if self.side() || self.open && self.last_music_home.is_none() {
                Vec2::ZERO
            } else {
                start - self.last_music_home.unwrap_or(self.last_island).center()
            },
            original_float: self.settings.player.floating_position,
            speed: drag_motion::PointerSpeed::new(self.grab_cursor
                .map_or(start,|(x,y)|Pos2::new(x as f32,y as f32)),self.t-self.dt as f64),
        });
        let mut glide = anim::Spring::new(offset as f32, GLIDE_FOLLOW.0, GLIDE_FOLLOW.1);
        if let Some(g) = self.drag_glide {
            glide.pos = g.pos;
            glide.vel = g.vel;
        }
        self.drag_glide = Some(glide);
        // A grab at an already centered position must not replay the cue.
        self.snap_pulse = None;
        self.center_locked = if self.settings.in_taskbar() {
            self.settings.taskbar_spot.fraction() == Some(0.5)
        } else {
            !self.floating() && offset == 0
        };
        // 拿起时给一点初速度，按下后立刻有反馈。
        self.drag_lift.vel = self.drag_lift.vel.max(4.0);
    }

    fn tune_opening(&mut self) {
        let rate = self.settings.expand_speed.motion_rate();
        // 保持阻尼比，等比例调整刚度和阻尼带来的展开速度。
        self.w.tune(OPEN_W.0 * rate * rate, OPEN_W.1);
        self.h.tune(OPEN_H.0 * rate * rate, OPEN_H.1);
    }

    /// 悬停状态机：意图缓冲 → 弹簧展开 → 离开延迟 → 临界阻尼收起；全程可打断。
    fn morph(&mut self, want: bool, hover_delay: f64, t: f64, dt: f32) {
        let (bw, bh) = self.base_size();
        if self.fullscreen_hidden || self.position_drag.is_some() {
            // 全屏期间清掉悬停意图，鼠标离开原区域后才重新接受悬停。
            self.open = false;
            self.hover_lock = true;
            self.hover_since = None;
            self.leave_since = None;
            self.forced_open_until = 0.0;
            self.music_volume_open = false;
            self.w.tune(CLOSE.0, CLOSE.1);
            self.h.tune(CLOSE.0, CLOSE.1);
            self.w.target = bw;
            self.h.target = bh;
            if self.fullscreen_hidden {
                self.w.snap(bw);
                self.h.snap(bh);
            }
        } else if want {
            self.leave_since = None;
            let since = *self.hover_since.get_or_insert(t);
            if !self.open && (t - since >= hover_delay) {
                self.expand_page();
            } else if !self.open {
                self.w.tune(SWELL_K.0, SWELL_K.1);
                self.h.tune(SWELL_K.0, SWELL_K.1);
                // 悬停时轻微胀大：厚度方向胀得多一点（侧边停靠时厚度是宽度）。
                let (sw, sh) = if self.taskbar_lane.is_some() {
                    (1., 1.)
                } else if self.side() {
                    (SWELL.1, SWELL.0)
                } else {
                    SWELL
                };
                self.w.target = bw * sw;
                // 给未读图标和相邻任务栏按钮留出位置，上弹的横幅不受空位限制。
                if self.taskbar_lane.is_some() {
                    self.w.target = self.w.target.min(self.taskbar_lane.unwrap().width);
                }
                self.h.target = bh * sh;
            }
        } else {
            self.hover_since = None;
            if self.open {
                let since = *self.leave_since.get_or_insert(t);
                if t - since >= LEAVE_DELAY {
                    self.open = false;
                    self.music_volume_open = false;
                    self.leave_since = None;
                    self.w.tune(CLOSE.0, CLOSE.1);
                    self.h.tune(CLOSE.0, CLOSE.1);
                    self.w.target = bw;
                    self.h.target = bh;
                }
            } else {
                let (k, zeta) = self.close_tune();
                self.w.tune(k, zeta);
                self.h.tune(k, zeta);
                self.w.target = bw;
                self.h.target = bh;
            }
        }
        self.page_height.target = self.expanded_height();
        self.page_width.target = self.panel_width();
        if self.open {
            self.h.target = self.page_height.target;
            self.w.target = self.page_width.target;
        }
        self.page_height.step(dt);
        // 岛体宽度已经和版面对齐时，两者一起变；收起时直接换好，下次展开不会再挪位置。
        let follow_width = self.open
            && !self.page_width.settled(self.page_width.target)
            && (self.w.pos - self.page_width.pos).abs() < 0.5;
        if !self.open && self.progress() < 0.03 {
            self.page_width.snap(self.page_width.target);
        } else if !follow_width {
            self.page_width.step(dt);
        }
        self.taskbar_lift.target = if self.taskbar_raised() { 1.0 } else { 0.0 };
        if self.open {
            let rate = self.settings.expand_speed.motion_rate();
            self.taskbar_lift.tune(OPEN_H.0 * rate * rate, 1.0);
        } else {
            self.taskbar_lift.tune(CLOSE.0, 1.0);
        }
        if self.fullscreen_hidden {
            self.taskbar_lift.snap(0.0);
        } else {
            self.taskbar_lift.step(dt);
        }
        let (prev_w, prev_h) = (self.w.pos, self.h.pos);
        self.w.step(dt);
        self.h.step(dt);
        if follow_width {
            self.page_width.pos = self.w.pos;
            self.page_width.vel = self.w.vel;
        }
        // 常驻条比展开面板还宽时（比如开了综合监测），展开是「由宽变窄」。宽高各走各的弹簧会出现又宽又高的空黑框。
        // 这时宽度不再单独弹，直接跟着高度的进度走：同一个动作里一边往下长一边收窄，收起时反过来，和短岛一样一气呵成。
        if !self.side()
            && self.position_drag.is_none()
            && bw > self.panel_width() + 1.0
            && !(self.open && follow_width)
        {
            let panel = self.panel_width();
            let full = self.expanded_height();
            // 从悬停微胀的形态起步；收起时回到微胀高度就交还给弹簧，悬停微胀照旧。
            let start = bh * SWELL.1;
            let from = if self.open { bw * SWELL.0 } else { bw };
            if self.open || self.h.pos > start + 0.5 {
                let k = ((self.h.pos - start) / (full - start).max(1.0)).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - k) * (1.0 - k);
                let width = lerp(from, panel, ease);
                // 展开时切到更高的页面，不能把已经收窄的宽度重新拉向常驻条。
                self.w.pos = if self.open {
                    width.min(prev_w.max(panel))
                } else {
                    width
                };
                self.w.vel = 0.0;
                self.w.target = if self.open { panel } else { bw };
            }
        }
        // 仅在从外侧越过目标时收住，扩展提示条时不强制跳到目标宽度。
        if !self.open {
            if prev_w >= bw && self.w.pos < bw {
                self.w.snap(bw);
            }
            if prev_h >= bh && self.h.pos < bh {
                self.h.snap(bh);
            }
        }
    }
    fn panel_body(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) -> bool {
        if self.media.is_music() {
            self.music_panel(c, env, cmds);
        } else {
            self.page_music(c, env, cmds);
            if c.live {
                self.draw_music_volume(c, cmds);
            }
        }
        return false;
    }
    fn toast_layer(&mut self, c: &Card, base_y: f32) -> Option<Rect> {
        let Some((msg, at)) = self.toast.clone() else {
            return None;
        };
        let e = (self.t - at) as f32;
        if e > 2.4 {
            self.toast = None;
            return None;
        }
        let a = smoothstep(0.0, 0.16, e) * (1.0 - smoothstep(2.1, 2.4, e));
        let rise = (1.0 - anim::ease_out_cubic(e / 0.3)) * 6.0;
        let msg = c.fit(&msg, size::BODY, W::Regular, 310.0);
        let w = c.text_w(&msg, size::BODY, W::Regular) + 26.0;
        let tc = c.faded(a);
        let y = base_y + rise;
        let center = self.page_width.pos / 2.0;
        tc.fill(center - w / 2.0, y, w, 22.0, 11.0, Color32::from_rgb(44, 44, 48));
        tc.text(
            center,
            y + 15.0,
            &msg,
            size::BODY,
            W::Regular,
            theme::WHITE,
            H::Center,
        );
        Some(tc.rect(center - w / 2.0, y, w, 22.0))
    }
    fn update_controls(&mut self) {
        if self.toast.as_ref().is_some_and(|(_, at)| self.t - at > 2.4) {
            self.toast = None;
        }
        // 跳转后先用本地目标位置显示；播放器回报追上了、换歌了或超时就交还真实位置。
        let seek_done = self.music_seek_ui.as_ref().is_some_and(|(target, title)| {
            (self.media.duration > 0.0 && (self.media.position - *target).abs() < 0.35)
                || self.t >= self.music_seek_quiet_until
                || &self.media.title != title
        });
        if seek_done {
            self.music_seek_ui = None;
        }
        if self.music_restart_at.is_some_and(|at| self.t >= at + 1.5) {
            self.music_restart_at = None;
        }
    }
    fn update_media(&mut self, env: &Env, ctx: &egui::Context) {
        let m = &env.media;
        if !self.settings.player.enabled
            || !(m.is_music() || self.settings.browser_audio && m.browser_audio())
        {
            self.music_seek_ui = None;
            self.music_restart_at = None;
            self.music_volume_ui = None;
            self.volume_reply = None;
            self.clear_volume_error();
            self.music_volume_quiet_until = 0.0;
            self.music_volume_open = false;
            if !self.media.source.is_empty() {self.mode_menu.reset();}
            self.media = NowPlaying::default();
            self.media_anchor = (String::new(), 0.0, 0.0, false);
            self.progress_tint = None;
            if self.music_artwork.take().is_some() { music_player::cover_texture::release(ctx); }
            self.hold_open = false;
            self.ly = LyricsState::default();
            return;
        }
        self.mode_menu.update(&self.media, m, self.t, ctx);
        if self.media.source != m.source {
            self.clear_volume_error();
        }
        self.check_volume_reply(m, ctx);
        // A player pause/resume supersedes an unacknowledged scrub. Do not
        // keep the old preview time over the new transport state.
        if self.media.playing != m.playing {
            self.music_seek_ui = None;
            self.music_seek_quiet_until = 0.0;
        }
        let a = &self.media_anchor;
        if a.0 != m.title || (a.1 - m.position).abs() > 0.01 || a.3 != m.playing {
            self.media_anchor = (m.title.clone(), m.position, env.t, m.playing);
        }
        let mut np = m.clone();
        if self.media.source != m.source || m.volume.is_none() {
            self.music_volume_open = false;
        }
        if self.media.source != m.source || self.t >= self.music_volume_quiet_until || m.volume.is_none() {
            self.music_volume_ui = m.volume;
        }
        if m.playing {
            let (_, pos, _, _) = &self.media_anchor;
            np.position = if let Some(sampled) = m.sampled_at {
                m.projected(sampled.elapsed().as_secs_f64())
            } else {
                *pos
            };
            if m.duration > 0.0 {
                np.position = np.position.min(m.duration);
            }
        }
        // 网易云的 song_id 只来自本机日志，SMTC 那一路没有；None 与 Some 之间来回不是换歌，不能每次都清空歌词重查。
        let other_song = matches!((self.media.song_id,np.song_id),(Some(old),Some(new)) if old!=new);
        let differs = |a: &str, b: &str| !a.trim().is_empty() && !b.trim().is_empty() && a != b;
        let changed = self.media.title != np.title
            || differs(&self.media.artist, &np.artist)
            || differs(&self.media.album, &np.album);
        if self.media.source != np.source || other_song || changed {
            self.music_signal.reset(self.media.source == np.source);
            self.ly = LyricsState::default();
            self.music_seek_ui = None;
            self.music_restart_at = None;
        }
        self.media = np;
        // 播放器版本比已适配的旧、歌词无法同步：岛下浮出一句提示（与网易云不支持跳转的提示同一样式），同一播放器版本只提醒一次。
        #[cfg(windows)]
        if let Some(message) = crate::smtc::music_compat::take_update_notice() {
            self.say(message);
            self.toast_below = true;
        }
        if let Some(image) = &self.media.artwork {
            if !self
                .music_artwork
                .as_ref()
                .is_some_and(|(old, _)| std::sync::Arc::ptr_eq(old, image))
            {
                if self.music_artwork.is_some() { music_player::cover_texture::release(ctx); }
                self.progress_tint = crate::fluid::ProgressTint::sample(image);
                self.music_artwork = Some((image.clone(), music_player::cover_texture::preview(ctx, image)));
            }
        } else if self.music_artwork.take().is_some() {
            self.progress_tint = None;
            music_player::cover_texture::release(ctx);
        }
    }

    fn poll_lyrics(&mut self) {
        if !self.media.is_music() {
            self.ly = LyricsState::default();
            return;
        }
        if !self.show_lyrics && !self.settings.island_lyrics && !self.full_player_open() {
            self.ly = LyricsState::default();
            return;
        }
        let np = &self.media;
        if np.title.is_empty() {
            self.ly = LyricsState::default();
            return;
        }
        let key = format!("{}|{}|{:.0}", np.title, np.artist, np.duration);
        let id_arrived = key == self.ly.key
            && !self.ly.loading
            && self.ly.song_id.is_none()
            && np.song_id.is_some()
            && (np.source.eq_ignore_ascii_case("bodian_pc.exe")
                || !self.ly.lyrics.as_ref().is_some_and(|lyrics| lyrics.synced));
        if key != self.ly.key {
            let change = self
                .ly
                .song
                .as_ref()
                .map_or(SongChange::Different, |song| song_change(song, np));
            let synced = self.ly.lyrics.as_ref().is_some_and(|lyrics| lyrics.synced);
            match change {
                // 时长、写法补全：已有同步歌词就沿用，不清空、不重查。
                SongChange::Same if synced => {
                    self.ly.key = key;
                    self.ly.song = Some(LyricSong::of(np));
                }
                // 换歌：立即切换显示状态，旧歌词和迟到的旧结果都不再显示。
                SongChange::Different => self.start_lyrics(key, None, false),
                // 同一首的补全：重新查询，期间继续显示已有歌词。
                _ => {
                    let keep = self.ly.lyrics.take();
                    self.start_lyrics(key, keep, false);
                }
            }
        } else if id_arrived || self.ly.retry_at.is_some_and(|at| self.t >= at) {
            self.start_lyrics(key, None, true);
        }
        self.spawn_lyrics_job();
        if let Some(rx) = &self.ly.native_rx {
            let mut found = None;
            while let Ok(result) = rx.try_recv() {
                if result.is_some() {
                    found = result;
                }
            }
            if let Some(lyrics) = found {
                self.ly.accents.take();
                self.ly.sync = Default::default();
                self.ly.lyrics = Some(lyrics);
                self.ly.loading = false;
                self.ly.error = None;
                // 本机歌词已到：排队中的在线查询不再需要，进行中的结果也丢弃。
                self.ly.retry_at = None;
                self.ly.rx = None;
                self.ly.native_rx = None;
                self.ly.pending = None;
            }
        }
        if let Some(rx) = &self.ly.rx {
            if let Ok(r) = rx.try_recv() {
                self.ly.loading = false;
                match r {
                    Ok((l, waiting_native)) => {
                        self.ly.error = None;
                        self.ly.retry_at = None;
                        if (waiting_native || lyrics::is_soda(&self.media.source) && !l.synced)
                            && self.ly.attempts < NATIVE_RETRIES
                        {
                            self.ly.retry_at = Some(self.t + 5.0);
                        }
                        self.ly.accents.take();
                        self.ly.sync = Default::default();
                        self.ly.lyrics = Some(l);
                    }
                    Err(error) => {
                        let np = &self.media;
                        let native = lyrics::is_soda(&np.source)
                            || error == lyrics::FetchError::NotFound
                                && lyrics::PlayerCache::for_song(&np.source, &np.artist, np.song_id)
                                    .is_some();
                        if native {
                            if self.ly.attempts < NATIVE_RETRIES {
                                self.ly.retry_at = Some(self.t + 5.0);
                            }
                        } else if matches!(
                            error,
                            lyrics::FetchError::Unavailable(_) | lyrics::FetchError::InvalidResponse(_)
                        ) && self.ly.attempts < NETWORK_RETRIES
                        {
                            self.ly.retry_at = Some(self.t + 30.0);
                        }
                        self.ly.error = Some(error);
                    }
                }
                self.ly.rx = None;
            }
        }
    }

    /// 为当前歌曲建立新的歌词状态：本机歌词轮询立即开始，在线查询交给 `spawn_lyrics_job`。
    /// `keep`：同一首歌信息补全时继续显示的歌词；`retry`：同一首歌的定时重试或补到歌曲 ID。
    fn start_lyrics(&mut self, key: String, keep: Option<lyrics::Lyrics>, retry: bool) {
        let np = &self.media;
        let cache = lyrics::PlayerCache::for_song(&np.source, &np.artist, np.song_id);
        let cached = if retry && cache.is_some() {
            self.ly.lyrics.take()
        } else {
            None
        };
        let native_only = cache.filter(|_| retry && self.ly.error == Some(lyrics::FetchError::NotFound));
        let attempts = if retry {
            self.ly.attempts.saturating_add(1)
        } else {
            0
        };
        let manual = self.ly.manual_retry;
        let shown = cached.clone().or(keep);
        self.ly = LyricsState {
            key,
            loading: shown.is_none() && native_only.is_none(),
            lyrics: shown,
            error: native_only.as_ref().map(|_| lyrics::FetchError::NotFound),
            song_id: np.song_id,
            attempts,
            song: Some(LyricSong::of(np)),
            ..Default::default()
        };
        let (source, title, artist, dur) = (
            np.source.clone(),
            np.title.clone(),
            np.artist.clone(),
            np.duration,
        );
        let song_id = np.song_id;
        if source.to_ascii_lowercase().contains("kugou") || lyrics::is_soda(&source) {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            self.ly.native_rx = Some(rx);
            let (source, title, artist) = (source.clone(), title.clone(), artist.clone());
            let native = crate::resources::NATIVE_LYRICS.spawn(move || {
                // 客户端通常在开播几秒内写好歌词：先密后疏（0.5s 起，最长 5s 一次），最多等 90 秒。
                // 汽水的缓存文件可达 32MB，修改时间和大小都没变时不重复整份读取，但每 15 秒仍完整核对一次。
                let started = std::time::Instant::now();
                let mut wait = std::time::Duration::from_millis(500);
                let mut last: Option<((std::time::SystemTime, u64), std::time::Instant)> = None;
                let mut miss = "未读取";
                loop {
                    let print = lyrics::native_fingerprint(&source);
                    let unchanged = print.is_some_and(|print| {
                        last.is_some_and(|(seen, at)| {
                            seen == print && at.elapsed() < std::time::Duration::from_secs(15)
                        })
                    });
                    let found = if unchanged {
                        None
                    } else {
                        if let Some(print) = print {
                            last = Some((print, std::time::Instant::now()));
                        }
                        lyrics::read_native_detail(&source, &title, &artist, dur)
                            .map_err(|reason| miss = reason)
                            .ok()
                    };
                    // 找到歌词时等界面取走再结束（换歌或关闭歌词后通道断开会立即返回），不因通道暂满丢掉结果。
                    if found.is_some() {
                        if tx.send(found).is_ok() {
                            lyrics::log_native(&source, &title, &artist, "命中", started.elapsed());
                        }
                        break;
                    }
                    if let Err(std::sync::mpsc::TrySendError::Disconnected(_)) = tx.try_send(None) {
                        break;
                    }
                    if started.elapsed() >= std::time::Duration::from_secs(90) {
                        lyrics::log_native(
                            &source,
                            &title,
                            &artist,
                            &format!("放弃:{miss}"),
                            started.elapsed(),
                        );
                        break;
                    }
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(std::time::Duration::from_secs(5));
                }
            });
            // 快速切歌时本机轮询线程已满：不留空通道，之后的定时重试会再次启动。
            if native.is_none() {
                self.ly.native_rx = None;
            }
        }
        self.ly.pending = Some(LyricsJob {
            source,
            title,
            artist,
            duration: dur,
            song_id,
            cached,
            native_only,
            manual,
        });
    }

    /// 旧请求结束后再发起排队的在线查询：歌曲信息抖动或快速切歌时不会叠加网络线程，
    /// 也只会查询最新的那首；旧请求的结果因通道已更换而直接丢弃。
    fn spawn_lyrics_job(&mut self) {
        if self.ly.pending.is_none()
            || self
                .ly_worker
                .as_ref()
                .is_some_and(|worker| !worker.is_finished())
        {
            return;
        }
        let Some(lease) = crate::resources::LYRICS.acquire() else {
            return;
        };
        let Some(job) = self.ly.pending.take() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.ly.rx = Some(rx);
        let token = if crate::smtc::apple_music::is_source(&job.source) {
            let owner = std::sync::Arc::new(());
            let token = std::sync::Arc::downgrade(&owner);
            self.ly.lookup_token = Some(owner);
            Some(token)
        } else {
            None
        };
        self.ly_worker = lease.spawn(move || {
            if let Some(token) = token {
                lyrics::fast::watch_track(token);
            }
            let LyricsJob {
                source,
                title,
                artist,
                duration,
                song_id,
                cached,
                native_only,
                manual,
            } = job;
            let result = if let Some(cache) = native_only {
                cache
                    .read(&title, &artist, duration)
                    .map(|lyrics| (lyrics, false))
                    .ok_or(lyrics::FetchError::NotFound)
            } else {
                lyrics::fetch_for_display_with(&source, &title, &artist, duration, song_id, cached, manual)
            };
            let _ = tx.send(result);
        });
        if self.ly_worker.is_none() {
            self.ly.rx = None;
            self.ly.loading = false;
            self.ly.key.clear();
        }
    }

    /// 外部直接提供歌词（录制演示用）。
    pub fn set_lyrics(&mut self, title: &str, artist: &str, duration: f64, l: lyrics::Lyrics) {
        self.ly = LyricsState {
            key: format!("{title}|{artist}|{duration:.0}"),
            lyrics: Some(l),
            ..Default::default()
        };
    }
}
