//! Dummy queue and actual egui releases. These tests never send a command.
use super::*;
use crate::smtc::play_queue::{List, Stamp, Track};

pub(super) fn inject(app: &mut crate::app::App) {
    let rows = [
        ("岛上的第一班车", "西桥"),
        ("海湾的雾", "叶川"),
        ("晚风经过的海岸", "林屿"),
        ("窗外的微光", "北陆 / 南星"),
        ("一封穿过星光寄给十年之后自己的长信", "旅人合唱团"),
        ("流动的日光", "陈橙"),
        ("雨后花园", "山海社"),
        ("一切如初", "青野"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (title, artist))| Track {
        id: 100 + i as u64,
        title: title.into(),
        artist: artist.into(),
        seconds: 180 + (i as u32 * 14),
        enabled: i != 6,
    })
    .collect();
    let stamp = Stamp {
        pid: 1,
        modified: std::time::UNIX_EPOCH,
        bytes: 80,
    };
    app.mode_menu.queue.fixture(List { rows, stamp });
}

fn deck(lyrics: bool, modes: bool, scale: u32) -> H {
    let mut h = player(980);
    h.app.show_lyrics = lyrics;
    h.app.settings.player.taskbar_card_scale = scale as _;
    h.media.source = "cloudmusic.exe".into();
    h.media.song_id = Some(102);
    h.media.modes.can_shuffle = modes;
    h.media.modes.shuffle = modes.then_some(false);
    h.media.modes.can_repeat = modes;
    h.media.modes.repeat = modes.then_some(crate::smtc::Repeat::One);
    h.frame(vec![]);
    inject(&mut h.app);
    expand(&mut h);
    h.cmds.clear();
    h
}
fn queue(h: &mut H) -> Pos2 {
    let p = button(h, ("m-queue", h.app.mode_menu.epoch));
    h.click(p);
    h.hover(p, 0.2);
    assert!(h.app.mode_menu.panel() && shape_text(h, "播放队列").is_some());
    p
}
fn song(h: &H, n: usize) -> Pos2 {
    button(
        h,
        (
            "queue-track",
            h.app.mode_menu.epoch,
            1u64,
            102u64,
            n,
            100u64 + n as u64,
        ),
    )
}
#[test]
fn music_queue_real_mouse_resolves_one_row_and_waits_for_player() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = deck(true, false, 100);
    preview(&mut h, "queue-button.png");
    let epoch = h.app.mode_menu.epoch;
    assert!(h
        .ctx
        .read_response(egui::Id::new(("card", true, ("m-mode", epoch))))
        .is_none());
    queue(&mut h);
    assert!(shape_text(&h, "海湾的雾").is_some());
    let p = song(&h, 2);
    h.click(p);
    assert!(h.cmds.is_empty());
    h.hover(p, 0.2);
    preview(&mut h, "queue-list.png");
    let p = song(&h, 3);
    let request = h
        .app
        .mode_menu
        .queue
        .list
        .as_ref()
        .unwrap()
        .pick(102, 3)
        .unwrap();
    h.click(p);
    assert_eq!(h.cmds, [Cmd::PlayFromQueue(request)]);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    tx.send(true).unwrap();
    h.app.queue_reply(Some(rx));
    h.cmds.clear();
    h.click(song(&h, 1));
    assert!(h.cmds.is_empty());
    assert_eq!(h.app.media.song_id, Some(102));
    h.media.song_id = Some(103);
    h.media.title = "窗外的微光".into();
    h.hover(p, 0.3);
    assert!(shape_text(&h, "4 / 8").is_some());
    let close = button(&h, ("queue-nav", epoch, 2usize));
    h.click(close);
    assert!(!h.app.mode_menu.panel() && h.cmds.is_empty());
}
#[test]
fn music_queue_compact_uses_distinct_controls_and_guards_changed_track() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (lyrics, scale) in [(false, 100), (true, 150)] {
        let mut h = deck(lyrics, true, scale);
        let epoch = h.app.mode_menu.epoch;
        let at = |name| {
            h.ctx
                .read_response(egui::Id::new(("card", true, (name, epoch))))
                .unwrap()
                .interact_rect
        };
        let queue_btn = at("m-queue");
        let mode = at("m-mode");
        assert!(!queue_btn.intersects(mode) && h.app.last_island.contains_rect(queue_btn));
        preview(
            &mut h,
            if lyrics {
                "queue-both.png"
            } else {
                "queue-small-both.png"
            },
        );
        queue(&mut h);
        let more = button(&h, ("queue-nav", epoch, 1usize));
        h.click(more);
        h.hover(more, 0.14);
        assert!(h.app.mode_menu.queue.offset > 0);
        preview(
            &mut h,
            if lyrics {
                "queue-scaled.png"
            } else {
                "queue-compact.png"
            },
        );
        h.click(song(&h, 6));
        assert!(h.cmds.is_empty(), "disabled row");
        let p = song(&h, 5);
        let mouse = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.cursor = Some(p);
        h.frame(vec![egui::Event::PointerMoved(p), mouse(true)]);
        h.media.source = "Spotify.exe".into();
        h.media.song_id = None;
        h.frame(vec![mouse(false)]);
        assert!(h.cmds.is_empty() && !h.app.mode_menu.panel());
        assert!(!h.app.mode_menu.queue.available());
    }
}
#[test]
fn music_queue_failure_is_visible_without_faking_track_change() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = deck(true, false, 100);
    queue(&mut h);
    let p = song(&h, 1);
    h.click(p);
    h.app.queue_reply(None);
    h.hover(p, 0.2);
    assert!(shape_text(&h, "未切换").is_some());
    assert_eq!(h.app.media.song_id, Some(102));
    assert_eq!(h.cmds.len(), 1);
}
