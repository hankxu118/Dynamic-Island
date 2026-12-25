use super::*;
use crate::locale::Language::{Chinese, English};
use crate::music_launcher::Launcher;
use crate::settings_theme::SettingsTheme::{Dark, Light};

fn sources_ui(english: bool, dark: bool, size: [u32; 2]) -> SettingsSearchUi {
    let mut ui = SettingsSearchUi::at_size(
        if english { English } else { Chinese },
        if dark { Dark } else { Light },
        size,
    );
    ui.h.app.settings_tab = 1;
    ui.h.app.settings.player.enabled = true;
    ui.h.app.settings.music_apps.clear();
    ui.settle_prefs();
    ui
}

fn bottom(ui: &mut SettingsSearchUi) {
    let focus = egui::pos2(ui.size[0] as f32 * 0.67, ui.size[1] as f32 * 0.72);
    ui.frame(vec![
        egui::Event::PointerMoved(focus),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -1800.),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..50 {
        ui.frame(vec![]);
    }
}

fn open(ui: &mut SettingsSearchUi, english: bool) {
    let btn = if english {
        "Add App…"
    } else {
        "添加应用…"
    };
    ui.pref_scroll(btn);
    ui.click_at(ui.pref_label(btn).unwrap());
    ui.settle_prefs();
    assert!(ui.h.app.music_picker.open);
    for label in if english {
        ["Add a music app", "Browse…", "Refresh", "Done"]
    } else {
        ["添加音乐应用", "浏览本机…", "刷新列表", "完成"]
    } {
        assert!(ui.pref_label(label).is_some(), "missing or clipped {label}");
    }
    for name in [
        "TextEditor",
        "ChatClient",
        "planner",
        "搜索应用或窗口标题",
        "Search apps or window titles",
    ] {
        assert!(ui.pref_label(name).is_none());
    }
}

#[test]
fn music_island_player_picker_never_populates_manual_entries() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (english, dark, count, tag) in [
        (false, false, 0, "empty"),
        (false, true, 1, "one"),
        (false, false, 3, "three"),
        (true, false, 4, "four"),
        (true, true, 8, "many"),
    ] {
        let mut ui = sources_ui(english, dark, [600, 450]);
        ui.h.app.music_launcher = Launcher::sample(count);
        bottom(&mut ui);
        let hint = match (count, english) {
            (0, false) => "未识别到播放器",
            (_, false) => "已识别：网易云音乐",
            (_, true) => "Detected: 网易云音乐",
        };
        let rect = ui.pref_text_rect(hint);
        let btn = ui
            .pref_label(if english {
                "Add App…"
            } else {
                "添加应用…"
            })
            .unwrap();
        assert!(rect.right() < btn.x - 20.);
        if count > 3 {
            let suffix = format!("and {} more", count - 3);
            assert!(ui.h.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().ends_with(&suffix))
            ));
        }
        ui.capture(&format!("music-sources-{tag}.png"));
        open(&mut ui, english);
        if count > 0 {
            assert!(ui.pref_label("网易云音乐").is_some());
        }
        ui.capture(&format!("music-picker-{tag}.png"));
        ui.click_at(
            ui.pref_label(if english { "Refresh" } else { "刷新列表" })
                .unwrap(),
        );
        ui.click_at(
            ui.pref_label(if english { "Done" } else { "完成" })
                .unwrap(),
        );
        assert!(!ui.h.app.music_picker.open);
        assert!(ui.h.app.settings.music_apps.is_empty());
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_sources_show_loading_and_clear_on_disable() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut ui = sources_ui(false, false, [774, 590]);
    ui.h.app.music_launcher = Launcher::sample_pending();
    bottom(&mut ui);
    ui.pref_text_rect("正在识别播放器");
    ui.h.app.settings.player.enabled = false;
    ui.settle_prefs();
    assert!(ui.pref_label("正在识别播放器…").is_none());
    assert!(!ui.h.app.music_picker.open);
    ui.h.app.settings.player.enabled = true;
    ui.h.app.music_launcher = Launcher::sample(1);
    ui.h.app
        .settings
        .music_apps
        .push((r"D:\music\cloudmusic.exe".into(), "网易云音乐".into()));
    bottom(&mut ui);
    open(&mut ui, false);
    assert!(ui.pref_label("手动路径优先").is_some());
    assert_eq!(ui.h.app.settings.music_apps.len(), 1);
}

#[cfg(windows)]
#[test]
#[ignore = "Read-only local player discovery and offscreen rendering. No launches."]
fn installed_player_picker_preview() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (english, dark, size, tag) in [
        (false, false, [802, 580], "light"),
        (false, true, [774, 590], "dark"),
        (true, true, [600, 450], "compact"),
    ] {
        let mut ui = sources_ui(english, dark, size);
        ui.h.app.music_launcher = Launcher::sample_installed(&ui.h.ctx);
        let names = ui.h.app.music_launcher.detected_names(&ui.h.ctx).unwrap();
        println!("diagnostic {tag} music={names:?}");
        bottom(&mut ui);
        ui.capture(&format!("players-{tag}.png"));
        open(&mut ui, english);
        for name in names.iter().take(3) {
            assert!(ui.pref_label(name).is_some(), "{name}");
        }
        ui.capture(&format!("picker-{tag}.png"));
        assert!(ui.h.app.settings.music_apps.is_empty());
    }
    crate::locale::set(Chinese);
}
