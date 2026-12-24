//! Dynamic Island's context menu has its own transparent viewport. The root
//! window keeps its existing Win32 region and pass-through behavior.
use super::*;
use crate::display_layout::Bounds;
use crate::model::AutostartState;
use egui::{pos2, vec2, Align2, Id, Painter, Stroke, StrokeKind, Ui, ViewportCommand as Window};

fn menu_id() -> Id { Id::new("music-island-context-menu") }

#[derive(Clone, Copy)]
struct Menu {
    point: Pos2, // Signed physical desktop coordinates, including secondary displays.
    work: Option<Bounds>,
    scale: f32,
    child_scale: f32,
    startup: AutostartState,
    seen_focus: bool,
    recheck_startup: bool,
}

fn placement(point: Pos2, work: Option<Bounds>, scale: f32) -> Pos2 {
    let gap = (5.0 * scale).round();
    let Some(b) = work else { return point + Vec2::splat(gap) };
    let axis = |at: f32, length: f32, min: i32, max: i32| {
        let extent = (length * scale).ceil();
        let last = (max as f32 - extent).max(min as f32);
        let preferred = if at + gap <= last { at + gap } else { at - gap - extent };
        preferred.round().clamp(min as f32, last)
    };
    pos2(axis(point.x, SIZE.x, b.left, b.right), axis(point.y, SIZE.y, b.top, b.bottom))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Action {
    Multiline, Lock, Highlight, Color, Startup, About, Settings, Quit,
}

#[derive(Clone, Copy)]
struct MenuOptions {
    accent: Color32,
    dark: bool,
    multiline: bool,
    locked: bool,
    highlight: bool,
    color: bool,
    startup: AutostartState,
}

impl App {
    pub fn open_music_menu(&mut self, ctx: &egui::Context, point: Option<(i32, i32)>) {
        let cursor = point.map(|(x, y)| pos2(x as f32, y as f32)).or_else(|| {
            let scale = ctx.pixels_per_point();
            ctx.input(|i| Some((i.viewport().inner_rect?.min + i.pointer.interact_pos()?.to_vec2()) * scale))
        });
        let display = cursor.and_then(|p| self.displays.iter().find(|d| {
            let b = d.bounds;
            (b.left..b.right).contains(&(p.x as i32)) && (b.top..b.bottom).contains(&(p.y as i32))
        })).or_else(|| crate::display_layout::selected(&self.displays, self.island_display_id()));
        let work = display.map(|d| d.work);
        let point = cursor.unwrap_or_else(|| work.map_or(Pos2::ZERO, |b| {
            pos2((b.left as f32 + b.right as f32) * 0.5, b.top as f32)
        }));
        let scale = display.map_or_else(|| ctx.pixels_per_point(), |d| d.scale(ctx.zoom_factor())).max(0.1);
        #[cfg(windows)]
        let startup = crate::tray::autostart_status();
        #[cfg(not(windows))]
        let startup = AutostartState::Off;
        ctx.data_mut(|d| d.insert_temp(menu_id(), Menu {
            point, work, scale, child_scale: 0.0, startup, seen_focus: false, recheck_startup: false,
        }));
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub fn music_menu_frame(&mut self, ctx: &egui::Context, blocked: bool) -> Option<Cmd> {
        let mut menu = ctx.data(|d| d.get_temp::<Menu>(menu_id()))?;
        let opening = menu.child_scale == 0.0;
        // The main island can receive a press without activating its window.
        let cancel = blocked || !self.settings.player.enabled ||
            ctx.input(|i| i.key_pressed(egui::Key::Escape) || (!opening && i.pointer.any_pressed()));
        if cancel {
            ctx.data_mut(|d| d.remove::<Menu>(menu_id()));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            return None;
        }
        let player = &self.settings.player;
        #[cfg(windows)]
        if menu.recheck_startup {
            menu.startup = crate::tray::autostart_status();
            menu.recheck_startup = false;
        }
        let dark = crate::settings_theme::system_dark(ctx);
        let options = MenuOptions {
            dark, accent: accent(dark),
            multiline: player.multiline, locked: player.position_locked,
            highlight: player.highlight, color: player.album_color, startup: menu.startup,
        };
        let id = egui::ViewportId::from_hash_of(menu_id());
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::tr!("Dynamic Island 菜单", "Dynamic Island Menu"))
            .with_decorations(false).with_resizable(false).with_taskbar(false)
            .with_transparent(true).with_mouse_passthrough(false).with_always_on_top()
            .with_inner_size(SIZE).with_position(placement(menu.point, menu.work, menu.scale) / menu.scale)
            .with_visible(false).with_active(false);
        let mut close = false;
        let action = ctx.show_viewport_immediate(id, builder, |child, class| {
            if class == egui::ViewportClass::Embedded {
                // No independent viewport in this backend. Never hide or move the root.
                close = true;
                return None;
            }
            let scale = child.pixels_per_point();
            if scale != menu.child_scale {
                let first = menu.child_scale == 0.0;
                menu.child_scale = scale;
                child.send_viewport_cmd(Window::OuterPosition(placement(menu.point, menu.work, scale) / scale));
                child.send_viewport_cmd(Window::InnerSize(SIZE));
                if first {
                    child.send_viewport_cmd(Window::Visible(true));
                    child.send_viewport_cmd(Window::Focus);
                }
            }
            child.input(|i| {
                let v = i.viewport();
                close |= v.close_requested() || i.key_pressed(egui::Key::Escape)
                    || (menu.seen_focus && v.focused == Some(false))
                    || (!opening && i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
                menu.seen_focus |= v.focused == Some(true);
            });
            let chosen = egui::CentralPanel::default().frame(egui::Frame::NONE)
                .show(child, |ui| draw(ui, options)).inner;
            if close || chosen.is_some_and(Action::dismiss) {
                child.send_viewport_cmd(Window::Visible(false));
            }
            chosen
        });
        if !close && action.is_none() {
            ctx.data_mut(|d| d.insert_temp(menu_id(), menu));
            return None;
        }
        if close || action.is_some_and(Action::dismiss) {
            ctx.data_mut(|d| d.remove::<Menu>(menu_id()));
        } else {
            menu.recheck_startup = action == Some(Action::Startup);
            ctx.data_mut(|d| d.insert_temp(menu_id(), menu));
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        if close { return None; }
        match action? {
            Action::Multiline => self.settings.player.multiline = !options.multiline,
            Action::Lock => self.settings.player.position_locked = !options.locked,
            Action::Highlight => self.settings.player.highlight = !options.highlight,
            Action::Color => {
                self.settings.player.album_color = !options.color;
                if !options.color { self.settings.skin = model::Skin::Classic; }
            }
            Action::Startup => return Some(Cmd::SetAutostart(menu.startup != AutostartState::On)),
            Action::Settings => { self.open_settings(); return None; }
            Action::About => { self.open_settings_category(0); return None; }
            Action::Quit => return Some(Cmd::QuitIsland),
        }
        self.settings.save();
        if self.settings_open { ctx.request_repaint_of(App::settings_viewport_id()); }
        None
    }
}

pub(crate) const SIZE: Vec2 = Vec2::new(326.0, 276.0);

fn rgb(c: u32) -> Color32 { Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) }

// The same teal as the settings window. It only ever means on or focused.
fn accent(dark: bool) -> Color32 { rgb(if dark { 0x5CCFC4 } else { 0x0B6E69 }) }

impl Action {
    const ALL: [Self; 8] = [
        Self::Multiline, Self::Lock, Self::Highlight,
        Self::Color, Self::Startup, Self::About, Self::Settings, Self::Quit,
    ];
    fn dismiss(self) -> bool {
        matches!(self, Self::About | Self::Settings | Self::Quit)
    }
    fn title(self, o: MenuOptions) -> &'static str {
        match self {
            Self::Multiline if o.multiline => crate::tr!("关闭多行歌词","Disable multi-line lyrics"),
            Self::Multiline => crate::tr!("开启多行歌词","Enable multi-line lyrics"),
            Self::Lock if o.locked => crate::tr!("取消固定","Unlock"),
            Self::Lock => crate::tr!("固定位置","Lock position"),
            Self::Highlight => crate::tr!("逐字高亮","Highlight"),
            Self::Color => crate::tr!("跟随封面","Cover color"),
            Self::Startup => crate::tr!("开机启动","At startup"),
            Self::About => crate::tr!("关于","About"),
            Self::Settings => crate::tr!("设置","Settings"),
            Self::Quit => crate::tr!("退出 Dynamic Island","Quit Dynamic Island"),
        }
    }
    fn selected(self, o: MenuOptions) -> Option<bool> {
        Some(match self {
            Self::Lock => o.locked,
            Self::Highlight => o.highlight,
            Self::Color => o.color,
            Self::Startup => o.startup == AutostartState::On,
            _ => return None,
        })
    }
}

fn card_at(origin: Pos2, n: usize) -> Rect {
    // One list. Gaps stay above zero because touching rectangles intersect.
    let (top, height) = match n {
        0 => (12., 44.),
        1 => (64., 31.),
        _ => (97. + (n - 2) as f32 * 28., 27.),
    };
    Rect::from_min_size(origin + vec2(12., top), vec2(SIZE.x - 24., height))
}

fn keyboard(ui: &Ui) {
    // egui runs directional focus navigation at the end of the pass. Supply
    // only the starting point, otherwise a single key can skip two rows.
    let keys = [egui::Key::ArrowLeft, egui::Key::ArrowRight, egui::Key::ArrowUp, egui::Key::ArrowDown];
    if ui.input(|i| keys.into_iter().any(|key| i.key_pressed(key))) {
        let start = ui.id().with(Action::Multiline);
        ui.memory_mut(|m| if m.focused().is_none() {m.request_focus(start)});
        ui.ctx().request_repaint();
    }
}

fn draw(ui: &mut Ui, o: MenuOptions) -> Option<Action> {
    let (panel, _) = ui.allocate_exact_size(SIZE, egui::Sense::hover());
    keyboard(ui);
    let hits: [egui::Response; 8] = std::array::from_fn(|n| {
        let a = Action::ALL[n];
        let hit = ui.interact(card_at(panel.min,n), ui.id().with(a), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        hit.widget_info(|| match a.selected(o) {
            Some(v) => egui::WidgetInfo::selected(egui::WidgetType::Checkbox,true,v,a.title(o)),
            None => egui::WidgetInfo::labeled(egui::WidgetType::Button,true,a.title(o)),
        });
        hit
    });
    // Only one bright island at a time: the pointer wins, then the keyboard.
    let active = hits.iter().position(|h| h.hovered())
        .or_else(|| hits.iter().position(|h| h.has_focus()));

    let c = |dark, light| rgb(if o.dark {dark} else {light});
    let line = c(0x2A2B2D,0xDADCDF);
    let p = ui.painter();
    p.rect_filled(panel,18_f32,c(0x0E0F11,0xF5F6F7));
    p.rect_stroke(panel,18_f32,Stroke::new(1_f32,line),StrokeKind::Inside);

    for (n, a) in Action::ALL.into_iter().enumerate() {
        let r = card_at(panel.min,n);
        let hit = &hits[n];
        let lit = active == Some(n);
        if lit {
            let fill = if hit.is_pointer_button_down_on() {c(0xDDDFE2,0x2C2E32)}
                else {c(0xF5F6F7,0x111214)};
            p.rect_filled(r,10_f32,fill);
        } else if a == Action::Multiline {
            p.rect_filled(r,10_f32,c(0x212224,0xE3E4E5));
        }
        if hit.has_focus() && !lit {
            p.rect_stroke(r,10_f32,Stroke::new(2_f32,o.accent),StrokeKind::Inside);
        }
        // Hairlines separate appearance, startup and app actions, and Quit.
        if matches!(a, Action::Startup | Action::About | Action::Quit)
            && !lit && active != Some(n-1) {
            p.hline(r.left()+38.0..=r.right()-12.0,r.top()-0.5,Stroke::new(1_f32,line));
        }

        // Content on the bright island uses the opposite theme's colors.
        let dark = o.dark != lit;
        let ink = rgb(if dark {0xF5F6F7} else {0x111214});
        let dim = rgb(if dark {0xA4A8AE} else {0x5A5F66});
        let teal = if lit {accent(dark)} else {o.accent};
        let on = a.selected(o) == Some(true);
        let mark = if on {teal} else if lit || a == Action::Multiline {ink} else {dim};
        icon(p,r.left_center()+vec2(19.,0.),a,mark,o.locked);
        p.text(r.left_center()+vec2(38.,0.),Align2::LEFT_CENTER,a.title(o),theme::font(13.,W::Regular),ink);

        let note: String = match a {
            Action::Lock if o.locked => crate::tr!("位置已锁定","Position locked").into(),
            Action::Lock => crate::tr!("可自由拖动","Drag to move").into(),
            Action::About => format!("v{}",crate::APP_VERSION),
            _ if a.selected(o) == Some(false) => crate::tr!("未开启","Off").into(),
            _ => String::new(),
        };
        if !note.is_empty() {
            p.text(r.right_center()-vec2(12.,0.),Align2::RIGHT_CENTER,note,theme::font(12.,W::Regular),dim);
        } else if on {
            tick(p,r.right_center()-vec2(18.,0.),teal);
        }
    }
    hits.iter().position(|h| h.clicked()).map(|n| Action::ALL[n])
}

#[cfg(test)]
pub(crate) fn preview(ui: &mut Ui, dark: bool, locked:bool, multiline:bool) {
    let _ = draw(ui, MenuOptions {
        dark, accent: accent(dark), multiline,
        locked, highlight: true, color: false, startup: AutostartState::On,
    });
}

fn tick(p: &Painter, at: Pos2, color: Color32) {
    let points = [(-5.,0.2),(-1.6,3.6),(5.,-3.6)].map(|(x,y)| at+vec2(x,y));
    for end in [points[0],points[2]] { p.circle_filled(end,0.9,color); }
    p.add(egui::Shape::line(points.to_vec(),Stroke::new(1.8_f32,color)));
}

// One family: a 20-point grid, 1.5-point strokes, round ends, a single color.
fn icon(p: &Painter, center: Pos2, a: Action, ink: Color32, locked: bool) {
    let stroke = Stroke::new(1.5_f32,ink);
    let xy = |x: f32,y: f32| center+vec2(x,y);
    let path = |pts: &[(f32,f32)]| {
        p.add(egui::Shape::line(pts.iter().map(|&(x,y)|xy(x,y)).collect(),stroke));
        for &(x,y) in [pts.first().unwrap(),pts.last().unwrap()] { p.circle_filled(xy(x,y),0.75,ink); }
    };
    // Angles run clockwise from twelve o'clock.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| -> Vec<(f32,f32)> {
        (0..=28).map(|n| {
            let t = from + (to-from) * n as f32 / 28.0;
            (x+r*t.sin(),y-r*t.cos())
        }).collect()
    };
    let half = std::f32::consts::FRAC_PI_2;
    match a {
        Action::Lock => {
            // The open shackle keeps its left leg in the body and lifts the right one.
            let lift: f32 = if locked {0.0} else {-1.6};
            let mut shackle = vec![(-3.4,-1.)];
            shackle.extend(arc(0.,-3.4+lift,3.4,-half,half));
            shackle.push((3.4,if locked {-1.} else {-4.2}));
            path(&shackle);
            p.rect_stroke(Rect::from_min_max(xy(-5.6,-1.),xy(5.6,7.)),2.5_f32,stroke,StrokeKind::Middle);
            p.circle_filled(xy(0.,3.),1.1,ink);
        }
        Action::Highlight => {
            path(&[(-5.,3.5),(0.,-7.5),(5.,3.5)]);
            path(&[(-3.2,-0.4),(3.2,-0.4)]);
            path(&[(-6.5,7.2),(1.5,7.2)]);
            p.circle_filled(xy(6.,7.2),1.1,ink);
        }
        Action::Color => {
            let mut drop = vec![(0.,-8.)];
            drop.extend(arc(0.,2.,5.5,0.99,std::f32::consts::TAU-0.99));
            p.add(egui::Shape::closed_line(drop.into_iter().map(|(x,y)|xy(x,y)).collect(),stroke));
            path(&arc(0.,2.,2.6,3.4,4.6));
        }
        Action::Startup => {
            path(&arc(0.,0.7,6.6,0.64,std::f32::consts::TAU-0.64));
            path(&[(0.,-7.6),(0.,-0.5)]);
        }
        Action::About => {
            p.circle_stroke(center,7.2,stroke);
            p.circle_filled(xy(0.,-3.2),1.0,ink);
            path(&[(0.,0.),(0.,3.6)]);
        }
        Action::Settings => {
            let wheel = (0..32).map(|n| {
                let angle = std::f32::consts::TAU * (n as f32-0.5)/32.0;
                let r = if n%4 < 2 {7.8} else {5.9};
                xy(r*angle.cos(),r*angle.sin())
            }).collect();
            p.add(egui::Shape::closed_line(wheel,stroke));
            p.circle_stroke(center,2.4,stroke);
        }
        Action::Quit => {
            path(&[(0.5,-4.),(0.5,-7.),(-7.,-7.),(-7.,7.),(0.5,7.),(0.5,4.)]);
            path(&[(-2.5,0.),(7.5,0.)]);
            path(&[(4.2,-3.3),(7.5,0.),(4.2,3.3)]);
        }
        Action::Multiline => {
            path(&[(-7.,-5.),(7.,-5.)]);
            path(&[(-7.,0.),(7.,0.)]);
            path(&[(-7.,5.),(1.5,5.)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_menu_places_on_signed_work_area_at_multiple_scales() {
        let work = Bounds {left:-2560,top:-1400,right:0,bottom:-40};
        for scale in [1.0,1.5,2.0] {
            for point in [pos2(-2559.,-1399.),pos2(-1.,-1399.),pos2(-2559.,-1.),pos2(-1.,-1.)] {
                let start = placement(point,Some(work),scale);
                let end = start + SIZE*scale;
                assert!(start.x >= -2560. && start.y >= -1400.);
                assert!(end.x <= 0. && end.y <= -40.);
            }
        }
        assert_eq!(placement(pos2(-100.,-100.),Some(work),2.0),pos2(-762.,-662.));
    }

    #[test]
    fn music_menu_handles_small_work_area_and_missing_monitor() {
        let tiny = Bounds {left:32, top:48, right:112, bottom:70};
        assert_eq!(placement(pos2(90.,60.),Some(tiny),2.),pos2(32.,48.));
        assert_eq!(placement(pos2(90.,60.),None,1.),pos2(95.,65.));
    }

    #[test]
    fn music_menu_hit_areas_are_separated_and_switches_stay_open() {
        let bounds = Rect::from_min_size(Pos2::ZERO,SIZE).shrink(12.0);
        for (n,a) in Action::ALL.into_iter().enumerate() {
            let r = card_at(Pos2::ZERO,n);
            assert!(bounds.contains_rect(r));
            for m in 0..n {assert!(!r.intersects(card_at(Pos2::ZERO,m)));}
            assert_eq!(a.dismiss(),matches!(n,5..=7));
            if matches!(a, Action::Lock | Action::Multiline) {
                assert_eq!(r.width(),bounds.width());
                assert!(r.contains(pos2(244.,if a==Action::Lock {86.}else{34.})));
            }
        }
    }
}
