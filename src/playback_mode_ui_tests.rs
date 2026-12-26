//! Synthetic music sessions with real egui input. Never change the user's queue.
use super::*;
use crate::locale::{self, Language};
use crate::smtc::{ModeChange, Repeat};
use std::sync::mpsc;

fn panel(shuffle: bool, repeat: bool, lyrics: bool, hidden: bool, scale: u32) -> H {
    let mut h = player(980);
    h.app.show_lyrics = lyrics;
    h.app.settings.player.hide_cover = hidden;
    h.app.settings.player.taskbar_card_scale = scale as _;
    h.media.modes.can_shuffle = shuffle;
    h.media.modes.can_repeat = repeat;
    h.media.modes.shuffle = shuffle.then_some(false);
    h.media.modes.repeat = repeat.then_some(Repeat::All);
    for _ in 0..12 {
        h.frame(vec![]);
    }
    expand(&mut h);
    h.cmds.clear();
    h
}
fn at(h: &H) -> Pos2 {
    button(h, ("m-mode", h.app.mode_menu.epoch))
}
fn row(h: &H, n: usize) -> Pos2 {
    button(h, ("m-mode-choice", h.app.mode_menu.epoch, n))
}
fn open(h: &mut H) {
    let p = at(h);
    h.click(p);
    assert!(h.app.mode_menu.panel());
    assert!(h.cmds.is_empty(), "{:?}", h.cmds);
    h.hover(p, 0.22);
}
fn answer(h: &mut H, accepted: bool) {
    let (tx, rx) = mpsc::channel();
    tx.send(accepted).unwrap();
    h.app.mode_reply(Some(rx));
    h.frame(vec![]);
}

fn key(h: &mut H, key: egui::Key) {
    for pressed in [true, false] {
        h.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }]);
    }
}

#[test]
fn playback_mode_both_controls_wait_for_actual_state_and_preserve_shuffle() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(true, true, true, false, 100);
    h.media.modes.shuffle = Some(true);
    h.frame(vec![]);
    preview(&mut h, "mode-lyrics.png");
    open(&mut h);
    for label in ["顺序播放", "随机播放", "不循环", "列表循环", "单曲循环"] {
        assert!(shape_text(&h, label).is_some(), "{label}");
    }
    preview(&mut h, "mode-both.png");
    let one = row(&h, 4);
    h.click(one);
    assert_eq!(
        h.cmds,
        [Cmd::Media(Transport::PlaybackMode(ModeChange::Repeat(
            Repeat::One
        )))]
    );
    answer(&mut h, true);
    assert!(h.app.mode_menu.panel());
    assert_eq!(h.media.modes.repeat, Some(Repeat::All));
    h.click(row(&h, 2));
    assert_eq!(
        h.cmds.len(),
        1,
        "no double submission or seek through the picker"
    );
    h.media.modes.repeat = Some(Repeat::One);
    h.frame(vec![]);
    assert!(!h.app.mode_menu.panel());
    assert_eq!(h.media.modes.shuffle, Some(true));
    h.hover(at(&h), 0.15);
    preview(&mut h, "mode-confirmed.png");
}

#[test]
fn playback_mode_repeat_only_and_scaled_english_controls_stay_inside() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (scale, hidden, lyrics) in [
        (80, false, true),
        (100, false, false),
        (125, true, false),
        (125, true, true),
    ] {
        let mut h = panel(false, true, lyrics, hidden, scale);
        if hidden {
            locale::set(Language::English);
        }
        h.media.duration = 37839.;
        h.media.position = 36359.;
        h.frame(vec![]);
        let card = h.app.last_island;
        let mode = at(&h);
        let transport = button(
            &h,
            (
                "island-control",
                false,
                if lyrics { "prev" } else { "next" },
            ),
        );
        assert!(mode.distance(transport) >= 29. * card.width() / if lyrics { 512. } else { 416. });
        if !lyrics {
            assert!(button(&h, "m-lyr").x - mode.x > 28. * card.width() / 416.);
        }
        if !hidden && !lyrics {
            preview(&mut h, "mode-compact.png");
        }
        open(&mut h);
        assert!(shape_text(&h, "随机播放").is_none() && shape_text(&h, "Shuffle").is_none());
        for (i, text) in if hidden {
            ["Play in Order", "Repeat All", "Repeat One"]
        } else {
            ["顺序播放", "列表循环", "单曲循环"]
        }
        .iter()
        .enumerate()
        {
            assert!(card.contains(row(&h, i)));
            let bounds = shape_text(&h, text).expect("mode text");
            assert!(card.contains_rect(bounds), "{card:?} {text} {bounds:?}");
        }
        if !lyrics {
            preview(
                &mut h,
                if hidden {
                    "mode-english.png"
                } else {
                    "mode-repeat.png"
                },
            );
        }
        let p = row(&h, 0);
        h.click(p);
        assert_eq!(
            h.cmds,
            [Cmd::Media(Transport::PlaybackMode(ModeChange::Repeat(
                Repeat::Off
            )))]
        );
        locale::set(Language::Chinese);
    }
}

#[test]
fn playback_mode_shuffle_only_is_one_click_and_unknown_is_not_guessed() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(true, false, false, false, 100);
    h.click(at(&h));
    assert!(!h.app.mode_menu.panel());
    assert_eq!(
        h.cmds,
        [Cmd::Media(Transport::PlaybackMode(ModeChange::Shuffle(
            true
        )))]
    );
    answer(&mut h, false);
    assert!(shape_text(&h, "未切换").is_some());
    h.cmds.clear();
    h.media.modes.shuffle = None;
    h.frame(vec![]);
    open(&mut h);
    assert!(shape_text(&h, "随机播放").is_some() && shape_text(&h, "循环").is_none());
    h.click(row(&h, 0));
    assert_eq!(
        h.cmds,
        [Cmd::Media(Transport::PlaybackMode(ModeChange::Shuffle(
            false
        )))]
    );
}

#[test]
fn playback_mode_unsupported_hides_even_for_known_players() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(false, false, true, false, 100);
    for source in ["cloudmusic.exe", "chrome.exe", "unknown.exe"] {
        h.media.source = source.into();
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(h
            .ctx
            .read_response(egui::Id::new((
                "card",
                true,
                ("m-mode", h.app.mode_menu.epoch)
            )))
            .is_none());
        assert!(h.cmds.is_empty() && !h.app.mode_menu.panel());
        if source == "cloudmusic.exe" {
            preview(&mut h, "mode-native.png");
        }
    }
}

#[test]
fn playback_mode_switch_cancels_open_press_and_delayed_failure() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(true, true, true, false, 100);
    open(&mut h);
    let p = row(&h, 1);
    h.click(p);
    let (tx, rx) = mpsc::channel();
    h.app.mode_reply(Some(rx));
    h.media.source = "Spotify.exe".into();
    h.frame(vec![]);
    assert!(!h.app.mode_menu.panel());
    assert!(tx.send(false).is_err());
    assert!(shape_text(&h, "未切换").is_none());
    h.cmds.clear();
    let p = at(&h);
    h.hover(p, 0.1);
    for pressed in [true, false] {
        if !pressed {
            h.media.modes.can_repeat = false;
        }
        h.frame(vec![egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }]);
    }
    assert!(h.cmds.is_empty());
    assert!(!h.app.mode_menu.panel());
}

#[test]
fn playback_mode_escape_outside_and_keyboard_never_activate_card_below() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(true, true, true, false, 100);
    open(&mut h);
    key(&mut h, egui::Key::Escape);
    assert!(h.app.open && !h.app.mode_menu.panel());
    open(&mut h);
    let cover = h.app.last_island.left_center() + egui::vec2(61., 0.);
    h.click(cover);
    assert!(!h.app.mode_menu.panel() && !h.app.hold_open && h.cmds.is_empty());
    open(&mut h);
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::Enter);
    assert_eq!(
        h.cmds,
        [Cmd::Media(Transport::PlaybackMode(ModeChange::Shuffle(
            true
        )))]
    );
}

#[test]
fn playback_mode_timeout_preserves_truth_and_allows_retry() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = panel(true, true, false, false, 100);
    open(&mut h);
    h.click(row(&h, 1));
    answer(&mut h, true);
    h.t += 2.1;
    h.frame(vec![]);
    assert!(shape_text(&h, "未切换").is_some() && h.app.mode_menu.panel());
    assert_eq!(h.media.modes.shuffle, Some(false));
    h.click(row(&h, 1));
    assert_eq!(h.cmds.len(), 2);
    answer(&mut h, false);
    assert!(shape_text(&h, "未切换").is_some());
}
