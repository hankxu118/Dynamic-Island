//! Edge alignment and hit areas for music and the compact clock.
use crate::app::{App, BAR_H_MIN, PILL_GAP, PW};
use crate::model::{Dock, IslandShape};
use eframe::egui::{Pos2, Rect, Vec2};

/// 侧边停靠时的透明画布（窗口）大小，逻辑点。
pub const SIDE_W: f32 = 500.0;
pub const SIDE_H: f32 = 600.0;
/// 收起时竖向胶囊的厚度。
pub const SIDE_BAR_W: f32 = 36.0;
pub const SIDE_HALF_EXTENT: f32 = 150.0;
impl App {
    pub(crate) fn dock(&self) -> Dock {
        self.settings.dock
    }
    pub(crate) fn side(&self) -> bool {
        self.settings.dock.is_side()
    }

    pub(crate) fn side_gap(&self) -> f32 {
        if let Some(lane) = self.taskbar_lane {
            let resting = (lane.height - self.h.pos.min(lane.height)) / 2.0;
            return crate::anim::lerp(resting, lane.height + PILL_GAP, self.taskbar_lift.pos);
        }
        if self.settings.island_shape != IslandShape::Pill {
            return 0.0;
        }
        // 极简细线贴边，随岛体展开逐渐恢复胶囊间距，给窗口标题和标签页让出空间。
        let thickness = if self.side() { self.w.pos } else { self.h.pos };
        PILL_GAP * crate::anim::smoothstep(BAR_H_MIN, crate::app::BAR_H, thickness)
    }

    /// 宽 `w`、高 `h` 的岛体在画布 `win` 里的位置：上下停靠水平居中贴边，
    /// 左右停靠贴边、竖直居中。
    pub(crate) fn island_rect(&self, win: Rect, w: f32, h: f32) -> Rect {
        if self.floating() { return self.floating_rect(win,w,h); }
        let gap = self.side_gap();
        match self.dock() {
            Dock::Top => Rect::from_min_size(
                Pos2::new(win.center().x - w / 2.0, win.top() + gap),
                Vec2::new(w, h),
            ),
            Dock::Bottom => Rect::from_min_size(
                Pos2::new(win.center().x - w / 2.0, win.bottom() - gap - h),
                Vec2::new(w, h),
            ),
            Dock::Left => Rect::from_min_size(
                Pos2::new(win.left() + gap, win.center().y - h / 2.0),
                Vec2::new(w, h),
            ),
            Dock::Right => Rect::from_min_size(
                Pos2::new(win.right() - gap - w, win.center().y - h / 2.0),
                Vec2::new(w, h),
            ),
        }
    }

    /// 展开面板（页面内容）的左上角。
    pub(crate) fn content_origin(&self, win: Rect) -> Pos2 {
        let height = if self.dock() == Dock::Bottom {
            self.h.pos
        } else {
            self.page_height.pos
        };
        self.island_rect(win, self.page_width.pos, height).min
    }

    /// 侧边停靠的命中区域：收起时是胶囊外扩几点并一直延伸到屏幕边缘，展开时是整个面板。
    pub(crate) fn side_hit_rect(&self, win: Rect, p: f32, page_height: f32) -> Rect {
        let rect = if p > 0.04 || self.open {
            self.island_rect(win, self.panel_width(), page_height)
                .expand2(Vec2::new(4.0, 2.0))
        } else {
            let (w, h) = (self.w.pos, self.h.pos);
            self.island_rect(win, w, h).expand2(Vec2::new(4.0, 6.0))
        };
        // 光标推到屏幕最边上也要能唤出岛（胶囊离边缘有一小段空隙）。
        match self.dock() {
            Dock::Left => Rect::from_min_max(Pos2::new(win.left(), rect.top()), rect.max),
            Dock::Right => Rect::from_min_max(rect.min, Pos2::new(win.right(), rect.bottom())),
            Dock::Top | Dock::Bottom => rect,
        }
    }

    /// 毛玻璃取样点（画布坐标）：岛体外侧上下左右各取几处估计身后明暗。
    pub fn backdrop_points(&self, horizontal_width: f32) -> Vec<(f32, f32)> {
        // 展开成更宽的面板时，取样点退到面板外面。
        let wider = if self.open { self.panel_width() - PW } else { 0.0 };
        match self.dock() {
            Dock::Top | Dock::Bottom => {
                let reach = 270.0 + wider / 2.0;
                let cx = horizontal_width / 2.0;
                let bottom = self.canvas_height() - 6.0;
                let y = |v| {
                    if self.dock() == Dock::Bottom {
                        self.canvas_height() - v
                    } else {
                        v
                    }
                };
                vec![
                    (cx - reach, y(6.0)),
                    (cx - reach, y(26.0)),
                    (cx + reach, y(6.0)),
                    (cx + reach, y(26.0)),
                    (cx - 130.0, y(bottom)),
                    (cx, y(bottom)),
                    (cx + 130.0, y(bottom)),
                ]
            }
            dock => {
                let (width, height) = self.canvas(0.0).side;
                let reach = SIDE_W - 6.0 + wider;
                let (near, mid, far) = if dock == Dock::Left {
                    (6.0, 26.0, reach)
                } else {
                    (width - 6.0, width - 26.0, width - reach)
                };
                let cy = height / 2.0;
                vec![
                    (near, cy - 170.0),
                    (mid, cy - 170.0),
                    (near, cy + 170.0),
                    (mid, cy + 170.0),
                    (far, cy - 60.0),
                    (far, cy),
                    (far, cy + 60.0),
                ]
            }
        }
    }
}
