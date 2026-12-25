use crate::model::Settings;
use eframe::egui::{self, Color32, Rect, Vec2};

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub path: String,
    pub name: String,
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
    selected: Option<Candidate>,
    error: String,
    icons: crate::icons::Cache,
}

impl Picker {
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        self.open = true;
        self.selected = None;
        self.error.clear();
        ctx.request_repaint();
    }

    fn row(
        ui: &mut egui::Ui,
        name: &str,
        icon: Option<egui::TextureId>,
        status: &str,
        manual: bool,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), egui::Sense::hover());
        let bg = crate::settings_theme::color(
            ui.ctx(),
            Color32::from_rgb(47, 47, 51),
            Color32::from_rgb(245, 246, 248),
        );
        let accent = crate::settings_theme::color(
            ui.ctx(),
            Color32::from_rgb(100, 177, 255),
            Color32::from_rgb(0, 95, 196),
        );
        ui.painter().rect_filled(
            rect,
            9.,
            if manual {
                accent.gamma_multiply(0.10)
            } else {
                bg
            },
        );
        let image = Rect::from_center_size(
            egui::pos2(rect.left() + 25., rect.center().y),
            Vec2::splat(28.),
        );
        if let Some(texture) = icon {
            ui.painter().image(
                texture,
                image,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .rect_filled(image, 7., accent.gamma_multiply(0.14));
            ui.painter().text(
                image.center(),
                egui::Align2::CENTER_CENTER,
                name.chars().next().unwrap_or('♪'),
                crate::theme::font(14., crate::theme::W::Semibold),
                accent,
            );
        }
        let c = crate::paint::Card::new(ui, rect.min, rect);
        use crate::{paint::H, theme::W};
        let width = (rect.width() - 196.).max(70.);
        c.centered_text(
            50.,
            24.,
            &c.fit(name, 13., W::Semibold, width),
            13.,
            W::Semibold,
            ui.visuals().text_color(),
            H::Left,
        );
        let x = rect.width() - 13.;
        let ink = if manual {
            accent
        } else {
            crate::settings_theme::color(ui.ctx(), Color32::from_gray(190), Color32::from_gray(94))
        };
        c.centered_text(x, 24., status, 11.5, W::Regular, ink, H::Right);
    }

    pub(crate) fn dialog_for(
        &mut self,
        ctx: &egui::Context,
        settings: &mut Settings,
        music: Option<&mut crate::music_launcher::Launcher>,
    ) {
        if !self.open || !settings.player.enabled {
            return;
        }
        let Some(launcher) = music else { return };
        // Same async cache as Playback Sources and the empty island. Never copy
        // auto-discovered paths into the user's manual overrides.
        let _ = launcher.detected_names(ctx);
        let loading = launcher.detecting();
        let mut close = false;
        let mut browse = false;
        let mut add = false;
        let mut refresh = false;
        let reason = self
            .selected
            .as_ref()
            .and_then(|app| launcher.reason(settings, &app.path));
        let response=egui::Modal::new(egui::Id::new("music-picker"))
            .frame(crate::extras::settings_modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx,|ui|{
            ui.visuals_mut().override_text_color=Some(crate::settings_theme::color(ctx,Color32::from_gray(235),Color32::from_gray(30)));
            ui.set_width(410.);
            if crate::extras::settings_modal_title(ui,crate::tr!("添加音乐应用","Add a music app")) {close=true}
            crate::extras::settings_hint(ui,crate::tr!(
                "已识别的播放器可直接使用。如需补充或更换路径，请选择本机 .exe 或无参数快捷方式。",
                "Detected players are ready to use. To add a player or override its location, choose a local .exe or a shortcut without arguments."));
            ui.add_space(11.);
            ui.horizontal(|ui|{
                ui.strong(crate::tr!("本机播放器","Players on this PC"));
                if loading {ui.add(egui::Spinner::new().size(13.));}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.add_enabled(!loading,egui::Button::new(crate::tr!("刷新列表","Refresh")).frame(false)).clicked(){refresh=true;}
                });
            });
            ui.add_space(4.);
            let reserve=if self.error.is_empty(){226.}else{265.};
            egui::ScrollArea::vertical().id_salt("music-apps").max_height((ctx.screen_rect().height()-reserve).clamp(95.,262.)).show(ui,|ui|{
                ui.spacing_mut().item_spacing.y=5.;
                if let Some(app)=&self.selected {
                    let icon=self.icons.get(ctx,std::path::Path::new(&app.path)).and_then(|i|i.image).map(|i|i.id());
                    Self::row(ui,&app.name,icon,reason.unwrap_or(crate::tr!("待添加","Ready to add")),true);
                }
                let mut any=false;
                for (index,icon) in launcher.detected_rows() {
                    any=true;
                    let name=crate::music_launcher::PLAYERS[index];
                    let status=if launcher.manual_override(settings,index) {
                        crate::tr!("手动路径优先","Manual path preferred")
                    }else{crate::tr!("已自动识别","Detected")};
                    Self::row(ui,name,icon,status,false);
                }
                if !any && self.selected.is_none() {
                    ui.add_space(8.);
                    crate::extras::settings_hint(ui,if loading{
                        crate::tr!("正在识别播放器…","Looking for players…")
                    }else{
                        crate::tr!("未识别到播放器。可浏览本机添加，或打开播放器后刷新。","No players detected. Browse to add one or open a player and refresh.")
                    });
                    ui.add_space(8.);
                }
            });
            if !self.error.is_empty(){ui.colored_label(ui.visuals().error_fg_color,&self.error);}
            ui.add_space(14.);
            ui.horizontal(|ui|{
                if ui.add_sized([110.,30.],egui::Button::new(crate::tr!("浏览本机…","Browse…")).corner_radius(7.)).clicked(){browse=true;}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    let ready=self.selected.is_some()&&reason.is_none();
                    let action=if ready{crate::tr!("添加","Add")}else{crate::tr!("完成","Done")};
                    let primary=egui::Button::new(egui::RichText::new(action).color(Color32::WHITE)).fill(Color32::from_rgb(0,104,210)).corner_radius(7.);
                    if ui.add_sized([82.,30.],primary).clicked(){if ready{add=true;}else{close=true;}}
                    if ready && ui.add_sized([72.,30.],egui::Button::new(crate::tr!("取消","Cancel")).corner_radius(7.)).clicked(){close=true;}
                });
            });
        });
        if refresh {
            launcher.refresh_players(ctx);
            ctx.request_repaint();
        }
        if browse {
            match crate::music_launcher::browse() {
                Ok(Some(app)) => {
                    self.error.clear();
                    self.selected = Some(app);
                    ctx.request_repaint();
                }
                Ok(None) => {}
                Err(error) => {
                    self.error = error.into();
                    self.selected = None;
                }
            }
        }
        if add {
            if let Some(app) = self.selected.clone() {
                match launcher.add(settings, app) {
                    Ok(()) => close = true,
                    Err(error) => self.error = error.into(),
                }
            }
        }
        if close || response.should_close() {
            self.open = false;
            self.selected = None;
        }
    }
}
