#[path = "island_settings.rs"]
mod island_settings;
use crate::app::{App, Cmd};
use crate::settings_theme::color as settings_color;
use crate::theme::{self, W};
use eframe::egui::{self, Color32, Rect};

pub(crate) fn settings_hint(ui: &mut egui::Ui, text: &str) {
    let ctx = &ui.ctx().clone();
    ui.add(
        egui::Label::new(egui::RichText::new(text).size(11.5).color(settings_color(
            ctx,
            Color32::from_gray(170),
            Color32::from_gray(92),
        )))
        .wrap(),
    );
}

impl App {
    pub fn settings_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("daozai-settings")
    }

    pub fn settings_ui(&mut self, ctx: &egui::Context, autostart: impl Into<crate::model::AutostartState>) {
        let autostart = autostart.into();
        if !self.settings_open {
            self.settings_search.clear();
            self.window_layout().close();
            self.music_picker.open = false;
        }
        if !self.settings_open {
            return;
        }
        let id = Self::settings_viewport_id();
        let focus_requested = std::mem::take(&mut self.settings_focus_requested);
        let opening = self.window_layout().open();
        ctx.show_viewport_immediate(
            id,
            egui::ViewportBuilder::default()
                .with_title(crate::tr!("Dynamic Island 设置", "Dynamic Island Settings"))
                .with_inner_size([774.0, 590.0])
                .with_decorations(true)
                .with_resizable(true)
                .with_min_inner_size([600.0, 450.0])
                .with_visible(false)
                .with_active(false)
                .with_window_level(egui::WindowLevel::Normal),
            |ctx, _| {
                let restored = opening && self.window_layout().restore(ctx);
                if !restored {
                    self.window_layout().observe(ctx);
                }
                let dark = self
                    .settings
                    .settings_theme
                    .dark(crate::settings_theme::system_dark(ctx));
                let original_style = ctx.style();
                let mut style = (*original_style).clone();
                style.visuals = if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                // 侧栏与正文之间的竖线、弹窗里的分隔线都用这条淡线；浅色模式不再是一条深灰粗线。
                // 侧栏边框已去掉，这里是唯一的一条：浅色模式一条淡线，深色模式不画线，靠两块底色区分。
                style.visuals.widgets.noninteractive.bg_stroke = if dark {
                    egui::Stroke::NONE
                } else {
                    egui::Stroke::new(1.0_f32, Color32::from_rgb(226, 229, 234))
                };
                ctx.set_style(style);
                self.window_layout().apply_theme(ctx, dark);
                if self.settings.settings_theme == crate::settings_theme::SettingsTheme::System {
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                }
                if focus_requested {
                    // Glow 在首帧交换缓冲后执行窗口命令，避免先显示白色空窗口。
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                if ctx.input(|i| i.viewport().close_requested()) {
                    self.settings_open = false;
                }
                let before = format!("{:?}", self.settings);
                self.island_settings(ctx, autostart);
                if before != format!("{:?}", self.settings) {
                    self.settings.save();
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                    ctx.request_repaint();
                }
                ctx.set_style(original_style);
            },
        );
    }
}
pub(crate) fn settings_modal_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::new()
        .fill(settings_color(ctx, Color32::from_rgb(36, 36, 40), Color32::WHITE))
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(20))
        .stroke(egui::Stroke::new(
            1.0_f32,
            settings_color(
                ctx,
                Color32::from_rgb(58, 58, 64),
                Color32::from_rgb(222, 225, 231),
            ),
        ))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(90),
        })
}
/// 弹窗标题栏：标题在左、关闭在右，下面一条分隔线。返回是否点了关闭。
pub(crate) fn settings_modal_title(ui: &mut egui::Ui, title: &str) -> bool {
    let ctx = &ui.ctx().clone();
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(16.0)
                .strong()
                .color(settings_color(ctx, Color32::WHITE, Color32::from_rgb(30, 34, 41))),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = ui
                .add(egui::Button::new(egui::RichText::new("×").size(18.0)).frame(false))
                .on_hover_text(crate::tr!("关闭", "Close"))
                .clicked();
        });
    });
    ui.add_space(4.0);
    settings_separator(ui);
    ui.add_space(6.0);
    close
}
pub(crate) const SETTINGS_TAB_APPEARANCE: usize = 13;
pub(crate) const SETTINGS_TAB_POSITION: usize = 14;
fn settings_separator(ui: &mut egui::Ui) {
    ui.separator();
}
