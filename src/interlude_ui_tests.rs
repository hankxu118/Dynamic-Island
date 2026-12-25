use super::*;

fn gap(h: &mut H, text: &str) {
    let mut l = crate::lyrics::parse_lrc("[00:14]起点\n[00:50]分段\n[01:00]回到歌词\n[01:20]终点");
    l.lines[1].text = text.into();
    h.app
        .set_lyrics(&h.media.title, &h.media.artist, h.media.duration, l);
}

#[test]
fn music_island_interlude_uses_one_live_meter_and_returns_to_synced_lyrics() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (multi, hide, label, name) in [
        (true, false, "", "interlude.png"),
        (false, false, "【间奏】", "interlude-single.png"),
        (true, true, "Instrumental", "interlude-no-cover.png"),
    ] {
        let mut h = player(410);
        h.app.settings.player.multiline = multi;
        h.app.settings.player.hide_cover = hide;
        h.app.settings.player.album_color = true;
        gap(&mut h, label);
        expand(&mut h);
        let panel = h.app.last_island;
        let play = button(&h, ("island-control", false, "play"));
        let middle = Rect::from_min_max(
            panel.min + egui::vec2(18., 43.),
            panel.right_top() + egui::vec2(-14., 104.),
        );
        let header = Rect::from_min_max(
            panel.min + egui::vec2(12., 19.),
            panel.right_top() + egui::vec2(-12., 40.),
        );
        let bars = |h: &H| {
            h.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if middle.contains(r.rect.center())
                            && (r.rect.width() - 4.52).abs() < 0.12 =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        output_frames(&mut h, true, 28);
        assert!(shape_text(&h, "间奏").is_none() && shape_text(&h, "Instrumental").is_none());
        assert_eq!(meter_rectangles(&h, header, 1.7), 0);
        let loud = bars(&h);
        assert_eq!(loud.len(), 23, "one set of level followers");
        assert!(loud.iter().any(|b| b.height() > 9.));
        assert!(loud.windows(2).all(|p| p[0].right() < p[1].left()));
        preview(&mut h, name);
        for _ in 0..12 {
            h.app.preview_route(h.t, Some(0.01));
            h.frame(vec![]);
        }
        let quiet = bars(&h);
        assert_eq!(quiet.len(), 23);
        assert!(loud
            .iter()
            .zip(&quiet)
            .any(|(a, b)| a.height() > b.height() + 2.));
        assert!(loud
            .iter()
            .zip(&quiet)
            .all(|(a, b)| a.center().distance(b.center()) < 0.25));
        output_frames(&mut h, false, 88);
        assert!(bars(&h).is_empty(), "no fabricated levels when routed away");
        assert_eq!(button(&h, ("island-control", false, "play")), play);
        output_frames(&mut h, true, 28);
        assert_eq!(bars(&h).len(), 23);
        h.media.position = 62.;
        output_frames(&mut h, true, 25);
        assert!(bars(&h).is_empty());
        assert!(shape_text(&h, "回到歌词").is_some());
        assert_eq!(meter_rectangles(&h, header, 1.7), 23);
        assert_eq!(h.app.last_island, panel);
        assert_eq!(button(&h, ("island-control", false, "play")), play);
    }
}

#[test]
fn music_island_interlude_replaces_title_in_taskbar_top_and_side_capsules() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use crate::model::Dock;
    for (dock, taskbar, name) in [
        (Dock::Bottom, true, "interlude-taskbar.png"),
        (Dock::Top, false, "interlude-top.png"),
        (Dock::Right, false, "interlude-side.png"),
        (Dock::Left, false, "interlude-left.png"),
    ] {
        let mut h = player(410);
        if !taskbar {
            h.app.set_taskbar_slot(None);
            h.app.update_taskbar_lane(None, 1.);
            h.app.settings.taskbar = false;
        }
        h.app.settings.dock = dock;
        h.app.settings.player.hide_cover = dock == Dock::Left;
        output_frames(&mut h, true, 90);
        let home = h.app.last_island;
        let count = |h: &H| {
            h.shapes
                .iter()
                .filter(|s| match &s.shape {
                    egui::Shape::Rect(r) if home.contains(r.rect.center()) => {
                        let across = if dock.is_side() {
                            r.rect.height()
                        } else {
                            r.rect.width()
                        };
                        (across - 3.12).abs() < 0.1
                    }
                    _ => false,
                })
                .count()
        };
        gap(&mut h, "【间奏】");
        output_frames(&mut h, true, 30);
        assert_eq!(home, h.app.last_island);
        assert!(h.app.island_interlude());
        assert_eq!(count(&h), 23, "{name}");
        assert!(shape_text(&h, "间奏").is_none() && shape_text(&h, "晚风经过的海岸").is_none());
        assert_eq!(meter_rectangles(&h, home, 2.2), 0, "no duplicate {name}");
        preview(&mut h, name);
        output_frames(&mut h, false, 90);
        assert_eq!(count(&h), 0);
        assert_eq!(home, h.app.last_island);
        output_frames(&mut h, true, 30);
        assert_eq!(count(&h), 23);
        h.media.position = 61.;
        output_frames(&mut h, true, 25);
        assert_eq!(count(&h), 0);
        assert_eq!(h.app.island_lyric().map(|l| l.1), Some("回到歌词"));
        assert_eq!(home, h.app.last_island);
    }
}

#[test]
fn music_island_interlude_only_matches_whole_cues() {
    for (value, gap) in [
        ("", true),
        (" （間奏） ", true),
        ("Interlude", true),
        ("[instrumental]", true),
        ("唱一段间奏", false),
        ("间奏之后", false),
        ("[间奏]仍有歌词", false),
        ("instrumental music", false),
    ] {
        let mut doc = crate::lyrics::parse_lrc("[00:01]第一句\n[00:09]下一句");
        doc.lines[0].text = value.to_owned();
        assert_eq!(doc.lines[0].interlude(), gap, "{value}");
    }
}
