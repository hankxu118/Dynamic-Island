use crate::model::Settings;
use eframe::egui::{self, Color32, Rect, Vec2};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub path: String,
    pub name: String,
    pub title: String,
}

fn jianying_install_root(path: &str) -> Option<&str> {
    let (dir, exe) = path.rsplit_once(['\\', '/'])?;
    if !exe.eq_ignore_ascii_case("JianyingPro.exe") {
        return None;
    }

    // 剪映主程序在版本目录内，升级后旧版本的文件可能已不存在。
    if let Some((root, folder)) = dir.rsplit_once(['\\', '/']) {
        let mut parts = folder.split('.');
        if matches!(parts.clone().count(), 3 | 4)
            && parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(root);
        }
    }
    Some(dir)
}

pub(crate) fn same_app(a: &str, b: &str) -> bool {
    let (a, b) = match (jianying_install_root(a), jianying_install_root(b)) {
        (Some(root_a), Some(root_b)) => (root_a, root_b),
        _ => (a, b),
    };
    a.replace('/', "\\").to_lowercase() == b.replace('/', "\\").to_lowercase()
}
pub(crate) fn contains_app(apps: &[(String, String)], path: &str) -> bool {
    apps.iter().any(|(p, _)| same_app(p, path))
}

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) open: bool,
    pub(crate) entries: Vec<Candidate>,
    query: String,
    selected: Option<String>,
    rx: Option<Receiver<Result<Vec<Candidate>, String>>>,
    error: String,
    icons: crate::icons::Cache,
}
impl Picker {
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        self.open = true;
        self.query.clear();
        self.entries.clear();
        if !cfg!(test) {
            self.refresh(ctx);
        }
    }
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.error.clear();
        self.selected = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            #[cfg(windows)]
            let result = crate::system::avoidance_windows();
            #[cfg(not(windows))]
            let result =
                Err(crate::tr!("应用选择仅支持 Windows", "App selection is available on Windows").into());
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn icon(&mut self, ui: &egui::Ui, rect: Rect, path: &str, name: &str) {
        if let Some(texture) = self
            .icons
            .get(ui.ctx(), std::path::Path::new(path))
            .and_then(|p| p.image)
        {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .rect_filled(rect, 7.0, ui.visuals().widgets.inactive.bg_fill);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                name.chars().next().unwrap_or('▦'),
                crate::theme::font(17.0, crate::theme::W::Semibold),
                ui.visuals().text_color(),
            );
        }
    }
    pub(crate) fn dialog_for(
        &mut self,
        ctx: &egui::Context,
        settings: &mut Settings,
        music: Option<&mut crate::music_launcher::Launcher>,
    ) {
        if !self.open {
            return;
        }
        let Some(launcher) = music else {
            return;
        };
        let reason = |app: &Candidate, settings: &Settings| launcher.reason(settings, &app.path);
        let mut chosen = None;
        let mut browse = false;
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.rx = None;
                    match result {
                        Ok(entries) => self.entries = entries,
                        Err(error) => self.error = error,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.error = crate::tr!(
                        "无法读取应用列表，请刷新重试",
                        "Could not read the app list. Refresh to try again."
                    )
                    .into();
                }
                _ => {}
            }
        }
        let mut close = false;
        let response=egui::Modal::new(egui::Id::new("music-picker"))
            .frame(crate::extras::settings_modal_frame(ctx)).backdrop_color(Color32::from_black_alpha(110)).show(ctx,|ui|{
            ui.visuals_mut().override_text_color=Some(crate::settings_theme::color(ctx,Color32::from_gray(235),Color32::from_gray(30)));
            ui.set_width(410.0);
            let title=crate::tr!("添加音乐应用", "Add a music app");
            if crate::extras::settings_modal_title(ui,title){close=true;}
let hint=
                    crate::tr!("选择运行中的播放器，或点「浏览本机」选择 .exe 或无参数快捷方式。同一播放器优先使用手动选择的路径。","Choose a running player, its .exe or a shortcut without arguments. Your selection takes priority over automatic detection.")
;
                crate::extras::settings_hint(ui,hint);
            ui.add_space(12.0);
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(crate::tr!("搜索应用或窗口标题", "Search apps or window titles")).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            if !self.error.is_empty(){ui.colored_label(ui.visuals().error_fg_color,&self.error);}
            if self.rx.is_some(){ui.horizontal(|ui|{ui.spinner();ui.label(crate::tr!("正在读取应用…", "Loading apps…"));});}
            let query=self.query.trim().to_lowercase();
            let entries:Vec<_>=self.entries.iter().filter(|a|a.name.to_lowercase().contains(&query)||a.title.to_lowercase().contains(&query)).cloned().collect();
            let reserve=295.0+if self.error.is_empty(){0.0}else{35.0};
            egui::ScrollArea::vertical().id_salt("music-apps").max_height((ctx.screen_rect().height()-reserve).clamp(85.0,285.0)).show(ui,|ui|{
                if entries.is_empty() && self.rx.is_none(){ui.label(crate::tr!("未找到匹配的应用，请先打开应用后刷新。", "No matches. Open the app, then refresh."));}
                for app in &entries {
                    let reason=reason(app,settings);
                    let (rect,response)=ui.allocate_exact_size(egui::vec2(ui.available_width(),58.0),egui::Sense::click());
                    if self.selected.as_ref().is_some_and(|p|same_app(p,&app.path)) {
                        ui.painter().rect_filled(rect,7.0,ui.visuals().selection.bg_fill);
                    }else if reason.is_none() && response.hovered(){ui.painter().rect_filled(rect,7.0,ui.visuals().widgets.hovered.bg_fill);}
                    self.icon(ui,Rect::from_min_size(rect.min+egui::vec2(8.0,13.0),Vec2::splat(32.0)),&app.path,&app.name);
                    let c=crate::paint::Card::new(ui,rect.min,rect);
                    let ink=if reason.is_some(){ui.visuals().weak_text_color()}else{ui.visuals().text_color()};
                    let width=(rect.width()-56.0-if reason.is_some(){112.0}else{0.0}).max(40.0);
                    c.centered_text(50.0,19.0,&c.fit(&app.name,13.0,crate::theme::W::Regular,width),13.0,crate::theme::W::Regular,ink,crate::paint::H::Left);
                    c.centered_text(50.0,39.0,&c.fit(&app.title,11.0,crate::theme::W::Regular,width),11.0,crate::theme::W::Regular,ui.visuals().weak_text_color(),crate::paint::H::Left);
                    if let Some(reason)=reason{c.centered_text(rect.width()-8.0,29.0,reason,10.5,crate::theme::W::Regular,ui.visuals().weak_text_color(),crate::paint::H::Right);}
                    if response.clicked() && reason.is_none(){self.selected=Some(app.path.clone());self.error.clear();}
                    response.on_hover_text(format!("{}\n{}",app.title,app.path));
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui|{
                    if ui.add_enabled(self.rx.is_none(),egui::Button::new(crate::tr!("浏览本机…", "Browse…"))).clicked(){browse=true;}
                if ui.add_enabled(self.rx.is_none(),egui::Button::new(crate::tr!("刷新列表", "Refresh"))).clicked(){self.refresh(ctx);}
            });
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                let selected=entries.iter().find(|a|self.selected.as_ref().is_some_and(|p|same_app(p,&a.path)) && reason(a,settings).is_none());
                if ui.add_enabled(selected.is_some(),egui::Button::new(crate::tr!("添加", "Add")).min_size(egui::vec2(72.0,30.0))).clicked(){
                    let app=selected.unwrap();
chosen=Some(app.clone());}
                if ui.add_sized([72.0,30.0],egui::Button::new(crate::tr!("取消", "Cancel"))).clicked(){close=true;}
            });
        });
        if browse {
            match crate::music_launcher::browse() {
                Ok(Some(app)) => {
                    self.query = app.name.clone();
                    self.selected = Some(app.path.clone());
                    self.error = launcher.reason(settings, &app.path).unwrap_or_default().into();
                    self.entries.retain(|old| !same_app(&old.path, &app.path));
                    self.entries.insert(0, app);
                    ctx.request_repaint();
                }
                Ok(None) => {}
                Err(error) => {
                    self.error = error.into();
                    self.selected = None;
                }
            }
        }
        if let Some(app) = chosen {
            match launcher.add(settings, app) {
                Ok(()) => close = true,
                Err(error) => self.error = error.into(),
            }
        }
        if close || response.should_close() {
            self.open = false;
        }
    }
}
