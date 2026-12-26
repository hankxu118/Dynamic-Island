//! Synthetic track and native egui input. No audio device or live player is touched.
use super::*;
use crate::{app::Cmd,display_layout::Bounds,smtc::{NowPlaying,Transport}};
use std::sync::Arc;
#[path="full_player_ui_tests.rs"]
mod full_player_ui;
#[path="interlude_ui_tests.rs"]
mod interlude_ui;
#[path="taskbar_motion_tests.rs"]
mod taskbar_motion;
#[path="playback_mode_ui_tests.rs"]
mod playback_mode_ui;
#[cfg(windows)]
#[path="queue_ui_tests.rs"]
mod queue_ui;

/// A deterministic, high-DPI test cover. No real media, user data or network
/// requests are used for either of the two preview viewports.
pub(super) fn sample_album() -> Arc<egui::ColorImage> {
    const N:usize=512;
    let mut pixels=Vec::with_capacity(N*N);
    for y in 0..N {
        for x in 0..N {
            let (u,v)=((x as f32+0.5)/N as f32,(y as f32+0.5)/N as f32);
            let radius=((u-0.67).powi(2)+(v-0.33).powi(2)).sqrt();
            let light=(-radius*radius*13.0).exp();
            let tint=|a:[f32;3],b:[f32;3],t:f32|{
                let t=t.clamp(0.0,1.0);
                std::array::from_fn::<_,3,_>(|i|a[i]+(b[i]-a[i])*t)
            };
            let mut rgb=tint([56.,52.,132.],[232.,116.,162.],v*1.9);
            rgb=tint(rgb,[255.,162.,119.],light*0.75);
            rgb=tint(rgb,[255.,230.,189.],(0.149-radius)*400.0);
            let distant=0.48+0.05*(u*5.4+0.7).cos()+0.083*(u*6.3-0.68).cos();
            let near=0.61+0.076*(u*5.7-0.3).sin()+0.022*(u*10.0).cos();
            rgb=tint(rgb,tint([99.,61.,141.],[205.,106.,150.],v*2.0-0.9),(v-distant)*350.);
            rgb=tint(rgb,tint([43.,34.,89.],[103.,62.,137.],u*0.74),(v-near)*350.);
            if v>0.655 {
                let shimmer=(((v*460.0).cos()*2.0+u*31.0).sin()*(v*780.0).sin()).max(0.0);
                let shine=(-((u-0.67)*(6.0+shimmer*16.0)).powi(2)).exp();
                let sea=tint([183.,106.,159.],[43.,45.,112.],(v-0.655)*4.0);
                rgb=tint(sea,[255.,203.,150.],shine*(0.18+shimmer)*(1.0-v)*3.0);
            }
            let coast=0.74+u*0.17-0.042*(u*5.5+0.75).cos();
            rgb=tint(rgb,tint([45.,33.,87.],[18.,20.,53.],(v-0.66)*3.0),(v-coast)*410.0);
            pixels.push(egui::Color32::from_rgb(rgb[0] as u8,rgb[1] as u8,rgb[2] as u8));
        }
    }
    Arc::new(egui::ColorImage{size:[N,N],pixels})
}

fn player(width:i32) -> H {
    let mut h=H::new();
    if std::env::var_os("ISLAND_PREVIEW_DIR").is_some() {
        h.music_preview=Some(crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize));
    }
    crate::locale::set(crate::locale::Language::Chinese);
    let slot=crate::taskbar_lane::Slot {
        window:1, bar:Bounds{left:0,top:1032,right:1920,bottom:1080}, left:12,right:12+width,
        anchor_right:false,light:false,split:960,
    };
    h.app.settings.dock=crate::model::Dock::Bottom;
    h.app.settings.taskbar=true;
    h.app.settings.taskbar_pill=true;
    h.app.set_taskbar_slot(Some(slot));
    h.app.update_taskbar_lane(Some(Bounds{left:0,top:0,right:1920,bottom:1080}),1.0);
    h.app.show_lyrics=true;
    h.app.settings.player.multiline=true;
    h.app.settings.island_lyrics=true;
    h.app.settings.lyric_delay_ms=-350;
    h.app.settings.expand_on_click=true;
    h.media=NowPlaying{source:"AppleMusic.exe".into(),title:"晚风经过的海岸".into(),artist:"林屿".into(),
        album:"海边".into(),position:54.0,duration:208.0,playing:true,volume:Some((68,false)),
        artwork:Some(sample_album()),..Default::default()};
    h.frame(vec![]);
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,
        crate::lyrics::parse_lrc("[00:15]窗外的云悄悄飘散\n[00:30]沿着海岸慢一点走\n[00:40]直到天空染上了蓝\n[00:50]晚风把夏天留在了这里\n[01:00]远处的船载着灯火\n[01:10]让浪声把时间放慢\n[01:20]在下一个路口相见"));
    for _ in 0..65 {h.frame(vec![]);}
    h
}

fn preview(h:&mut H,name:&str) {
    preview_rect(h,name,h.app.last_island,None);
}

fn preview_rect(h:&mut H,name:&str,bounds:Rect,bar_y:Option<f32>){
    let Some(dir)=std::env::var_os("ISLAND_PREVIEW_DIR") else {return;};
    let raster=h.music_preview.as_mut().unwrap();
    let ops=h.ctx.tessellate(h.shapes.clone(),1.0);
    raster.buf.fill([0.095,0.10,0.135,1.0]);
    if let Some(y)=bar_y {
        raster.buf.fill([0.22,0.215,0.285,1.0]);
        raster.buf[y as usize*raster.w..].fill([0.13,0.13,0.16,1.0]);
    }
    raster.draw(&ops,1.0);
    let mut rgba=Vec::new();
    raster.to_rgba8(&mut rgba);
    let image=image::RgbaImage::from_raw(raster.w as u32,raster.h as u32,rgba).unwrap();
    let rect=bounds.expand(14.0).intersect(Rect::from_min_size(Pos2::ZERO,egui::vec2(raster.w as f32,raster.h as f32)));
    let crop=image::imageops::crop_imm(&image,rect.left().ceil() as u32,rect.top().ceil() as u32,rect.width().floor() as u32,rect.height().floor() as u32);
    crop.to_image().save(std::path::Path::new(&dir).join(name)).unwrap();
}

fn shape_text(h:&H,needle:&str)->Option<Rect> {
    h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(t) if t.galley.text().contains(needle)=>Some(t.visual_bounding_rect()),
        _=>None,
    })
}
fn button(h:&H,id:impl std::hash::Hash)->Pos2 {
    h.ctx.read_response(egui::Id::new(("card",true,id))).expect("live button").interact_rect.center()
}
fn expand(h:&mut H) {
    let start=h.app.last_island;
    // Open without holding. On the taskbar a cover click is now an explicit
    // hold action, so tap the inset beside the picture. The text can seek.
    let at=if h.app.settings.in_taskbar() {
        Pos2::new(start.left()+0.75,start.center().y)
    } else if start.height()>start.width() {
        Pos2::new(start.center().x,start.top()+28.0)
    } else {Pos2::new(start.left()+16.0,start.center().y)};
    h.click(at);
    for _ in 0..12 {h.frame(vec![]);}
    h.hover(h.app.last_island.center(),0.9);
    assert!(h.app.open && !h.app.hold_open,"body click at {at:?}, start {start:?}, open={}, hold={}, bar={}, dock={:?}, lyrics={}",h.app.open,h.app.hold_open,h.app.settings.in_taskbar(),h.app.settings.dock,h.app.show_lyrics);
}

// Synthetic mixer observations only. Neither the player nor Windows audio
// settings are touched by this test.
fn output_frames(h:&mut H, local:bool, frames:usize) {
    for i in 0..frames {
        h.app.preview_route(h.t,local.then_some(if i%3==0 {0.12}else{0.56}));
        h.frame(vec![]);
    }
}

fn meter_rectangles(h:&H, area:Rect, width:f32)->usize {
    h.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Rect(r)
        if area.contains(r.rect.center()) && (r.rect.width()-width).abs()<0.10)).count()
}

#[test]
fn music_island_route_reclaims_space_without_moving_taskbar_or_seek_targets() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    output_frames(&mut h,true,25);
    let home=h.app.last_island;
    let end=Rect::from_min_max(egui::pos2(home.right()-34.,home.top()),home.max);
    assert_eq!(meter_rectangles(&h,end,2.2),5);
    output_frames(&mut h,false,85);
    assert_eq!(meter_rectangles(&h,end,2.2),0);
    assert_eq!(home,h.app.last_island);
    preview(&mut h,"meter-away-home.png");
    output_frames(&mut h,true,25);
    assert_eq!(meter_rectangles(&h,end,2.2),5);
    expand(&mut h);
    let panel=h.app.last_island;
    let region=Rect::from_min_max(panel.min+egui::vec2(196.,20.),panel.min+egui::vec2(300.,47.));
    assert_eq!(meter_rectangles(&h,region,1.7),23);
    let controls=button(&h,("island-control",false,"play"));
    let next=shape_text(&h,"远处的船").unwrap().center();
    let resident=h.secondary_hit.unwrap();
    output_frames(&mut h,false,85);
    assert_eq!(meter_rectangles(&h,region,1.7),0);
    assert_eq!(h.app.last_island,panel);
    assert_eq!(h.secondary_hit,Some(resident));
    assert_eq!(controls,button(&h,("island-control",false,"play")));
    let moved=shape_text(&h,"远处的船").unwrap().center();
    assert!((next.y-moved.y-10.).abs()<1.);
    preview(&mut h,"meter-away-expanded.png");
    output_frames(&mut h,true,25);
    assert_eq!(meter_rectangles(&h,region,1.7),23);
    assert!(shape_text(&h,"远处的船").unwrap().center().distance(next)<0.5);
    preview(&mut h,"meter-return-expanded.png");
    output_frames(&mut h,false,85);
    h.cmds.clear();
    h.click(moved);
    assert!(h.cmds.iter().any(|cmd|matches!(cmd,Cmd::Media(Transport::Seek(p)) if (*p-59.65).abs()<0.01)));
}

#[test]
fn music_island_route_unavailable_frees_the_caption_on_every_edge() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::Dock;
    for edge in [Dock::Top,Dock::Bottom,Dock::Left,Dock::Right] {
        let mut h=player(410);
        h.app.set_taskbar_slot(None);
        h.app.update_taskbar_lane(None,1.);
        h.app.settings.taskbar=false;
        h.app.settings.dock=edge;
        h.app.settings.expand_on_click=false;
        h.app.settings.player.progress=true;
        let doc=crate::lyrics::parse_lrc("[00:50]甲乙丙丁戊己庚辛壬癸甲乙丙丁戊己庚辛壬癸甲乙丙丁戊己庚辛壬癸\n[01:00]下一行");
        h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,doc);
        output_frames(&mut h,true,80);
        let initial=h.app.last_island;
        let vertical=initial.height()>initial.width();
        let length=|h:&H|{
            let area=h.app.compact_lyric_rect.unwrap();
            if vertical {area.height()}else{area.width()}
        };
        let old=length(&h);
        output_frames(&mut h,false,82);
        assert_eq!(h.app.last_island,initial);
        assert!(length(&h)>old+15.,"area was {old}, now {}",length(&h));
        if edge==Dock::Top {preview(&mut h,"meter-away-top.png");}
        if edge==Dock::Left {preview(&mut h,"meter-away-side.png");}
        let at=h.app.compact_lyric_rect.unwrap().center();
        h.cmds.clear();
        h.click(at);
        assert!(h.cmds.iter().any(|cmd|matches!(cmd,Cmd::Media(Transport::Seek(p)) if (*p-49.65).abs()<0.01)));
    }
}

#[test]
fn music_island_route_cover_hidden_and_reduced_motion_still_open_player() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.player.hide_cover=true;
    h.app.settings.player.multiline=false;
    h.ctx.style_mut(|style|style.animation_time=0.);
    expand(&mut h);
    let home=h.app.last_island;
    let title=shape_text(&h,"晚风经过").unwrap();
    output_frames(&mut h,false,75);
    let folded=shape_text(&h,"晚风经过").unwrap();
    assert!(title.left()-folded.left()>100.);
    assert!(home.contains_rect(folded));
    assert!(shape_text(&h,"晚风把").is_some());
    preview(&mut h,"meter-away-no-cover.png");
    h.cmds.clear();
    h.click(folded.center());
    assert!(h.cmds.iter().any(|cmd|matches!(cmd,Cmd::OpenMusicPlayer(_))));
    output_frames(&mut h,true,2);
    assert!(shape_text(&h,"晚风经过").unwrap().center().distance(title.center())<0.5);
}

#[test]
fn island_capsule_timing_and_hover_controls() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    preview(&mut h,"capsule.png");
    assert_eq!(h.app.island_lyric().unwrap().1,"晚风把夏天留在了这里");
    assert!(shape_text(&h,"晚风把").is_some());
    h.hover(h.app.last_island.center(),0.45);
    preview(&mut h,"capsule-hover.png");
    assert!(!h.app.open);
    let prev=button(&h,("island-control",true,"prev"));
    h.click(prev);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Prev))));
    assert!(!h.app.open);
    let play=button(&h,("island-control",true,"play"));
    h.click(play);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Toggle))));
    assert!(h.ctx.read_response(egui::Id::new(("card-drag",true,"capsule-seek"))).is_none());
    assert!(!h.app.open);
    h.media.playing=false;
    h.hover(Pos2::new(3.0,2.0),0.4);
    assert!(h.app.music_seek_ui.is_none(),"a new transport state must release an unconfirmed seek");
    preview(&mut h,"capsule-paused.png");
    assert!(shape_text(&h,"晚风经过").is_none() && shape_text(&h,"09:41").is_some());
    assert!(h.app.last_island.width()<=48.1 && h.app.last_island.height()<=22.1);
    assert!(h.app.music_artwork.is_some());
    h.media.playing=true;
    h.media.position=59.66;
    h.frame(vec![]);
    assert_eq!(h.app.island_lyric().unwrap().1,"远处的船载着灯火");
    h.app.settings.lyric_delay_ms=350;
    h.frame(vec![]);
    assert_eq!(h.app.island_lyric().unwrap().1,"晚风把夏天留在了这里");
}

#[test]
fn music_island_saves_idle_frames_without_throttling_open_playback() {
    use std::time::Duration;
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.player.album_color=false;
    assert_eq!(h.frame_at_refresh(vec![],60.),Duration::from_millis(50));
    h.media.playing=false;
    for _ in 0..120 {h.frame(vec![]);}
    assert_eq!(h.frame_at_refresh(vec![],60.),Duration::from_secs(5));
    assert_eq!(h.app.media_poll_interval(),crate::smtc::POLL_BACKGROUND);
    expand(&mut h);
    assert_eq!(h.app.media_poll_interval(),crate::smtc::POLL_LYRICS);
    h.media.playing=true;
    for _ in 0..35 {h.frame(vec![]);}
    assert_eq!(h.app.media_poll_interval(),crate::smtc::POLL_FAST);
    assert!(h.frame_at_refresh(vec![],60.)<=Duration::from_secs_f64(1./30.));
    if crate::bar_layout::animations_enabled() {
        assert!(h.frame_at_refresh(vec![],120.)<=Duration::from_millis(17));
        assert!(h.frame_at_refresh(vec![],144.)<=Duration::from_millis(17));
    }
}

#[test]
fn music_island_clock_is_minimal_local_and_reversible() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    h.app.settings.taskbar=false;
    let song=h.media.clone();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.media=NowPlaying::default();
    for dock in [crate::model::Dock::Left,crate::model::Dock::Right,crate::model::Dock::Bottom,crate::model::Dock::Top] {
        h.app.settings.dock=dock;
        for _ in 0..70 {h.frame_at_clock(vec![],60.,"11:59:59");}
        let rect=h.app.last_island;
        assert!((rect.size()-egui::vec2(48.,22.)).length()<0.2,"{dock:?} {rect:?}");
        assert!(rect.contains_rect(shape_text(&h,"11:59").unwrap()));
        for stamp in ["12:00:00","23:59:59","00:00:00","12:00:58"] {
            h.frame_at_clock(vec![],60.,stamp);
            let lines=h.shapes.iter().filter_map(|s|match &s.shape {
                egui::Shape::Text(t) if !t.galley.text().is_empty()=>Some(t.galley.text()),_=>None,
            }).collect::<Vec<_>>();
            assert_eq!(lines,[&stamp[..5]]);
            assert!(rect.contains_rect(shape_text(&h,&stamp[..5]).unwrap()));
            assert!(h.hit.width()<80. && h.hit.height()<60.);
        }
    }
    preview(&mut h,"clock.png");
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    for _ in 0..55 {h.frame_at_clock(vec![],60.,"12:00:00");}
    preview(&mut h,"clock-top.png");
    h.media=song;
    h.media.playing=false;
    for _ in 0..55 {h.frame(vec![]);}
    assert!(shape_text(&h,"09:41").is_some());
    expand(&mut h);
    assert!(shape_text(&h,"晚风经过").is_some());
    h.click(button(&h,("island-control",false,"play")));
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Toggle))));
    h.media.playing=true;
    h.hover(egui::pos2(1.,320.),1.5);
    assert!(!h.app.open && h.app.last_island.width()>200. && shape_text(&h,"09:41").is_none());
}

#[test]
fn music_volume_feedback_waits_for_the_last_position_and_real_player() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = player(980);
    let issue = |h: &mut H, command, reply: Option<bool>| {
        let mut cmds = Vec::new();
        h.app.change_music_volume(command, &mut cmds);
        assert_eq!(cmds.len(), 1);
        let rx = reply.map(|ok| {
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(ok).unwrap();
            rx
        });
        h.app.volume_reply(h.media.source.clone(), command, rx);
        h.frame(vec![]);
    };
    let settle = |h: &mut H| h.hover(Pos2::ZERO, 1.05);
    issue(&mut h, Transport::SetVolume(50), None);
    assert!(h.app.toast.is_none());
    issue(&mut h, Transport::SetVolume(37), Some(true));
    h.media.volume = Some((37, false));
    settle(&mut h);
    assert!(h.app.toast.is_none());
    issue(&mut h, Transport::SetVolume(71), Some(false));
    h.media.volume = Some((71, false));
    settle(&mut h);
    assert!(h.app.toast.is_none());
    issue(&mut h, Transport::SetVolume(19), Some(false));
    assert!(h.app.toast.is_none());
    settle(&mut h);
    assert!(h.app.toast.as_ref().is_some_and(|(text, _)| text.contains("音量")));
    assert_eq!(h.app.music_volume_ui, Some((71, false)));
    issue(&mut h, Transport::SetMute(true), Some(false));
    assert!(h.app.toast.is_none());
    h.media.volume = Some((71, true));
    settle(&mut h);
    assert!(h.app.toast.is_none());
    h.app.say("other");
    issue(&mut h, Transport::SetVolume(88), None);
    h.media.source = "cloudmusic.exe".into();
    settle(&mut h);
    assert_eq!(h.app.toast.as_ref().map(|(msg, _)| msg.as_str()), Some("other"));
}

#[test]
fn island_panel_layout_seeking_volume_and_pin() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    preview(&mut h,"expanded.png");
    let bounds=h.app.last_island;
    assert!((bounds.width()-512.0).abs()<2.0,"{bounds:?}");
    assert!((bounds.height()-186.0).abs()<2.0);
    let title=shape_text(&h,"晚风经过").unwrap();
    let next=shape_text(&h,"远处的船").unwrap();
    assert!(title.right()<next.left() && bounds.contains_rect(title) && bounds.contains_rect(next));
    for (id,x) in [("prev",316.),("play",352.),("next",388.)] {
        let hit=button(&h,("island-control",false,id));
        assert!((hit-bounds.min-egui::vec2(x,154.)).length()<0.2);
    }
    assert!((button(&h,"island-mute")-bounds.min-egui::vec2(423.,154.)).length()<0.2);
    assert!(shape_text(&h,"00:54 / 03:28").is_some());
    assert!(shape_text(&h,"沿着海岸").is_none() && shape_text(&h,"让浪声").is_none());
    for label in ["直到天空","晚风把","远处的船"] {
        assert!(bounds.contains_rect(shape_text(&h,label).unwrap()),"{label}");
    }
    h.click(next.center());
    assert!(h.cmds.iter().any(|c|matches!(c, Cmd::Media(Transport::Seek(p)) if (*p-59.65).abs()<0.05)));
    let slider=h.ctx.read_response(egui::Id::new(("card-drag",true,"m-volume-track"))).unwrap().interact_rect;
    h.click(slider.center());
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::MusicVolume(Transport::SetVolume(50),_))));
    let mute=button(&h,"island-mute");
    h.click(mute);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::MusicVolume(Transport::SetMute(true),s) if s=="AppleMusic.exe")));
    let pin=cover_area(&h).center();
    h.click(pin);
    h.hover(Pos2::new(1.0,2.0),1.3);
    assert!(h.app.hold_open && h.app.open);
    h.click(pin);
    h.hover(Pos2::new(1.0,2.0),1.4);
    assert!(!h.app.open);
}

#[test]
fn music_island_track_change_reuses_scroll_state_and_cancels_a_title_press() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    h.app.hold_open=true;
    let text=(1..=10).map(|i|format!("测试第 {i} 行")).collect::<Vec<_>>().join("\n");
    let lyrics=crate::lyrics::from_plain(&text);
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,lyrics.clone());
    let pointer=h.app.last_island.center()+Vec2::new(95.0,0.0);
    h.hover(pointer,0.4);
    h.frame(vec![egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:Vec2::new(0.0,-120.0),modifiers:Default::default()}]);
    h.hover(pointer,0.4);
    assert!(shape_text(&h,"测试第 7 行").is_some());
    let title=shape_text(&h,"晚风经过").unwrap().center();
    let press=|pressed|egui::Event::PointerButton{pos:title,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    h.hover(title,0.1);
    h.cmds.clear();
    h.frame(vec![press(true)]);
    let initial=h.ctx.data(|d|d.len());
    for i in 0..24 {
        h.media.title=format!("切歌测试 {i}");
        h.media.song_id=Some(i+1);
        h.frame(if i==0 {vec![press(false)]} else {vec![]});
        h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,lyrics.clone());
        h.frame(vec![]);
        assert!(shape_text(&h,"测试第 1 行").is_some());
        assert!(shape_text(&h,"测试第 7 行").is_none());
    }
    assert!(h.ctx.data(|d|d.len())<=initial+2,"persistent scroll slots grew with track count");
    assert!(!h.cmds.iter().any(|cmd|matches!(cmd,Cmd::OpenMusicPlayer(_))));
}

#[test]
fn island_switch_track_clears_artwork_lyrics_and_seek_even_for_same_title() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.music_seek_ui=Some((132.0,h.media.title.clone()));
    h.app.music_seek_quiet_until=h.t+2.5;
    h.media.album="另一个版本".into();
    h.media.artwork=None;
    h.frame(vec![]);
    assert!(h.app.music_artwork.is_none() && h.app.ly.lyrics.is_none() && h.app.music_seek_ui.is_none());
    h.media.artist="另一位歌手".into();
    h.media.title="新曲".into();
    h.frame(vec![]);
    assert!(shape_text(&h,"晚风").is_none());
    assert!(shape_text(&h,"新曲").is_some());
    h.media=NowPlaying::default();
    for _ in 0..40 {h.frame(vec![]);}
    preview(&mut h,"idle.png");
    assert!(shape_text(&h,"选择音乐应用").is_none() && shape_text(&h,"09:41").is_some());
    expand(&mut h);
    preview(&mut h,"launcher.png");
    h.app.music_launcher=crate::music_launcher::Launcher::sample(3);
    for _ in 0..25 {h.frame(vec![]);}
    preview(&mut h,"launcher-apps.png");
}

#[test]
fn island_constrained_taskbar_and_settings_migration() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(106);
    assert!(h.app.last_island.width()<=106.5);
    h.hover(h.app.last_island.center(),0.5);
    preview(&mut h,"narrow.png");
    assert!(h.app.last_island.width()<=106.5);
let old=crate::model::config_dir().join("settings.txt");
std::fs::create_dir_all(old.parent().unwrap()).unwrap();
std::fs::write(&old,"unknown_legacy_preference=untouched\n").unwrap();
    h.app.settings.player.bar_width=268;
    h.app.settings.player.enabled=false;
    h.app.settings.lyric_delay_ms=-150;
    h.app.settings.save();
assert!(std::fs::read_to_string(&old).unwrap().contains("unknown_legacy_preference=untouched"));
    let fresh=crate::model::Settings::load();
    assert!(!fresh.player.enabled && fresh.player.bar_width==268 && fresh.lyric_delay_ms==-150);
    h.app.settings.player.enabled=false;
    h.frame(vec![]);
    assert!(h.app.media.title.is_empty());
}

#[test]
fn island_lyrics_missing_and_alternate_skins() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    h.app.settings.player.album_color=false;
    h.app.settings.skin=crate::model::Skin::Cream;
    for _ in 0..24 {h.frame(vec![]);}
    preview(&mut h,"white.png");
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.ly.lyrics=None;
    h.app.ly.error=Some(crate::lyrics::FetchError::NotFound);
    for _ in 0..12 {h.frame(vec![]);}
    preview(&mut h,"no-lyrics.png");
    let retry=button(&h,"lyrics-retry");
    h.click(retry);
    assert!(h.app.ly.manual_retry);
    let pointer=h.app.last_island.center();
    h.app.show_lyrics=false;
    h.hover(pointer,1.0);
    assert!(h.app.open);
    preview(&mut h,"artwork-only.png");
    assert!((h.app.last_island.width()-PW).abs()<2.0);
    assert!(h.app.music_artwork.is_some());
}

#[test]
fn full_screen_game_guard_keeps_the_lyrics_visible_and_pauses_only_auto_open() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for taskbar in [false, true] {
        let mut h=player(410);
        if !taskbar {
            h.app.set_taskbar_slot(None);
            h.app.update_taskbar_lane(None,1.0);
            h.app.settings.dock=crate::model::Dock::Top;
            h.app.settings.taskbar=false;
        }
        h.app.settings.expand_on_click=false;
        h.app.settings.fullscreen_game_guard=true;
        h.app.settings.hide_fullscreen=false;
        h.fullscreen=true;
        h.fullscreen_game=true;
        for _ in 0..50 { h.frame(vec![]); }
        let pos=h.app.last_island.center();
        h.hover(pos,1.2);
        assert!(!h.app.fullscreen_hidden && !h.app.open && h.region.is_positive());
        assert!(h.app.show_lyrics && h.media.playing);
        h.app.settings.hide_fullscreen=true;
        h.frame(vec![]);
        assert!(h.app.fullscreen_hidden && !h.app.touch_revealed());
        h.app.settings.hide_fullscreen=false;
        h.hover(Pos2::ZERO,0.4);
        h.hover(pos,0.8);
        assert!(!h.app.fullscreen_hidden && !h.app.open);
        h.fullscreen=false;
        h.hover(pos,1.1);
        assert!(h.app.open, "leaving the game must restore hover, taskbar={taskbar}");
    }
}

#[test]
fn top_notch_preserves_existing_placement_and_hover() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    h.app.settings.expand_on_click=false;
    h.app.settings.save();
    let file=crate::model::config_dir().join("settings.txt");
    let old=std::fs::read_to_string(&file).unwrap();
    let legacy=old.lines().filter(|l|!l.starts_with("island_player=")).collect::<Vec<_>>().join("\n");
    std::fs::write(&file,legacy).unwrap();
    h.app.settings=crate::model::Settings::load();
    assert!(!h.app.settings.in_taskbar() && h.app.settings.dock==crate::model::Dock::Top);
    assert!(h.app.settings.island_shape==crate::model::IslandShape::Notch && !h.app.settings.expand_on_click);
    for _ in 0..70 {h.frame(vec![]);}
    preview(&mut h,"top-capsule.png");
    let pos=h.app.last_island.center();
    h.hover(pos,1.3);
    preview(&mut h,"top-expanded.png");
    assert!(h.app.open && h.app.last_island.top().abs()<1.0);
    assert!(h.app.last_island.contains_rect(shape_text(&h,"晚风把").unwrap()));
    for name in ["page-settings","hold-open"] {
        assert!(h.ctx.read_response(egui::Id::new(("card",true,name))).is_none());
    }
}

#[test]
fn music_island_right_click_belongs_to_the_island_only() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let right=|h:&mut H,pos:Pos2| {
        h.cmds.clear();
        h.cursor=Some(pos);
        for pressed in [true,false] {
            h.frame(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Secondary,pressed,modifiers:Default::default()
            }]);
        }
        h.cmds.iter().filter(|cmd|matches!(cmd,Cmd::IslandMenu(_))).count()
    };
    let inside=h.app.last_island.center();
    assert_eq!(right(&mut h,inside),1);
    assert!(!h.app.open);
    assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(_))));
    assert_eq!(right(&mut h,Pos2::new(2.0,2.0)),0);
    expand(&mut h);
    let inside=h.app.last_island.center();
    assert_eq!(right(&mut h,inside),1);
    h.app.settings.player.enabled=false;
    assert_eq!(right(&mut h,inside),0);
}

#[test]
fn music_island_line_motion_on_both_surfaces() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let animated=crate::bar_layout::animations_enabled() && h.ctx.style().animation_time>0.0;
    let base=shape_text(&h,"晚风把").unwrap().center().y;
    h.media.position=60.0;
    for _ in 0..4 {h.frame(vec![]);}
    if animated {
        // The two lines cross-fade at the same baseline in the small island.
        assert!((shape_text(&h,"晚风把").unwrap().center().y-base).abs()<2.);
        assert!((shape_text(&h,"远处的船").unwrap().center().y-base).abs()<2.);
    }
    for _ in 0..26 {h.frame(vec![]);}
    assert!(shape_text(&h,"晚风把").is_none());
    assert!((shape_text(&h,"远处的船").unwrap().center().y-base).abs()<2.0);
    expand(&mut h);
    let center=shape_text(&h,"远处的船").unwrap().center().y;
    let from=shape_text(&h,"让浪声").unwrap().center().y;
    h.media.position=70.0;
    for _ in 0..10 {h.frame(vec![]);}
    let during=shape_text(&h,"让浪声").unwrap().center().y;
    if animated {assert!(during<from-1.0 && during>center+1.0,"{from} {during} {center}");}
    for _ in 0..30 {h.frame(vec![]);}
    assert!((shape_text(&h,"让浪声").unwrap().center().y-center).abs()<2.0);
    h.ctx.style_mut(|style|style.animation_time=0.0);
    h.media.position=80.0;
    h.frame(vec![]);
    assert!((shape_text(&h,"在下一个").unwrap().center().y-center).abs()<2.0);
}

#[test]
#[ignore="仅使用合成数据录制设置演示素材"]
fn preview_caption_and_panel_motion() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let path=std::path::PathBuf::from(std::env::var_os("ISLAND_PREVIEW_DIR").unwrap());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    h.app.settings.expand_on_click=true;
    for _ in 0..70 {h.frame(vec![]);}
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,accent_sample());
    for surface in ["capsule","panel","single"] {
        h.media.position=51.0;
        for _ in 0..38 {h.frame(vec![]);}
        if surface=="panel" {expand(&mut h);}
        if surface=="single" {
            h.app.settings.player.multiline=false;
            for _ in 0..68 {h.frame(vec![]);}
        }
        if surface!="capsule" { h.hover(h.app.last_island.min+Vec2::new(346.,33.),0.35); }
        std::fs::create_dir_all(path.join(surface)).unwrap();
        for frame in 0..144 {
            h.media.position=51.26+frame as f64/30.0;
            h.frame_at_refresh(vec![],30.0);
            preview(&mut h,&format!("{surface}/{frame:03}.png"));
        }
    }
}

fn accent_sample()->crate::lyrics::Lyrics {
    let mut lyric=crate::lyrics::parse_lrc(
        "[00:38]窗外的云悄悄飘散
[00:42]沿着海岸慢一点走
[00:46]直到天空染上了蓝
[00:50]晚风把夏天留在了这里
[00:54]远处的船载着灯火
[00:58]让浪声把时间放慢
[01:02]在下一个路口相见");
    let marks=[54000,54300,54600,54900,56400,56800,57200,57600,58000];
    lyric.lines[4].spans=marks.windows(2).enumerate().map(|(i,m)|crate::lyrics::TimedSpan{
        from:3*i,to:3*i+3,start_ms:m[0],end_ms:m[1]
    }).collect();
    lyric
}

#[test]
#[ignore="按 30 帧输出离线演示，只输入左右声道测试电平，不读取播放器"]
fn preview_in_place_meter_and_timing(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let dir=std::path::PathBuf::from(std::env::var_os("ISLAND_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(dir.join("motion")).unwrap();
    let mut h=player(410);
    h.app.settings.player.album_color=true;
    h.app.settings.player.progress_album_color=true;
    h.app.settings.player.highlight=true;
    h.app.settings.lyric_delay_ms=0;
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,accent_sample());
    expand(&mut h);
    h.hover(h.app.last_island.min+Vec2::new(346.,33.),0.4);
    let bounds=h.app.last_island.union(h.secondary_hit.unwrap());
    let bar=h.window().bottom()-48.;
    // Synthetic meter peaks only, including silence and asymmetric channels.
    let levels=[0.,0.09,0.27,0.61,0.32,0.41,0.15,0.23,0.75,0.61,0.84,0.42,0.20,0.08,0.13,0.09,
        0.48,0.24,0.59,0.77,0.28,0.38,0.51,0.72,0.81,0.37,0.16,0.19,0.08,0.,0.,0.,0.12,0.32,
        0.64,0.34,0.18,0.51,0.22,0.46,0.74,0.43,0.21,0.55,0.35,0.12,0.06,0.,0.,0.];
    for frame in 0..120usize {
        let t=frame as f64/30.;
        h.media.position=54.+t;
        let i=frame*levels.len()/120;
        h.app.preview_stereo(t,levels[i],0.60*levels[i]+0.34*levels[i.saturating_sub(1)]);
        h.frame_at_refresh(vec![],30.);
        preview_rect(&mut h,&format!("motion/{frame:03}.png"),bounds,Some(bar));
    }
}

#[test]
fn music_island_held_syllable_changes_light_without_moving_baseline(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,accent_sample());
    h.app.settings.player.highlight=true;
    h.media.position=54.1;
    expand(&mut h);
    let sample=|h:&H|h.shapes.iter().find_map(|s|match &s.shape{
        egui::Shape::Text(t) if t.galley.text()=="远处的船载着灯火" =>
            // Compare all four original corners per glyph, not the extra
            // interpolated samples that track the sung edge.
            Some(t.galley.rows[0].visuals.mesh.vertices[..32].iter().map(|v|(v.pos,v.color.a())).unzip::<_,_,Vec<_>,Vec<_>>()),
        _=>None,
    }).unwrap();
    let (baseline,start)=sample(&h);
    assert_eq!(baseline.len(),32);
    h.media.position=55.0;
    h.frame(vec![]);
    let (held,middle)=sample(&h);
    assert_eq!(baseline,held);
    // A sustained syllable brightens in place. The end of the line waits.
    assert!(middle[..16].iter().zip(&start[..16]).any(|(a,b)|a>b));
    assert_eq!(&start[24..],&middle[24..]);
    h.media.position=56.1;
    h.frame(vec![]);
    let (end,light)=sample(&h);
    assert_eq!(baseline,end);
    assert!(light[12..16].iter().zip(&start[12..16]).any(|(a,b)|a>b));
    h.ctx.style_mut(|s|s.animation_time=0.0);
    h.frame(vec![]);
    assert_eq!(baseline,sample(&h).0);
}

#[test]
fn island_long_timed_words_plain_text_and_disabled_controls() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.player.controls=false;
    h.app.settings.player.progress=false;
    h.hover(h.app.last_island.center(),0.3);
    assert!(h.ctx.read_response(egui::Id::new(("card",true,("island-control",true,"play")))).is_none());
    assert!(h.ctx.read_response(egui::Id::new(("card-drag",true,"capsule-seek"))).is_none());
    let mut lyrics=crate::lyrics::parse_lrc("[00:43]昨天的雨已停\n[00:50]在城市最安静的转角，我们和晚风说起很久以前的事\n[01:05]遥远的灯光还在等待");
    lyrics.lines[1].spans=vec![crate::lyrics::TimedSpan {from:0,to:30,start_ms:50000,end_ms:54000},
        crate::lyrics::TimedSpan {from:30,to:lyrics.lines[1].text.len(),start_ms:54000,end_ms:64000}];
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,lyrics);
    expand(&mut h);
    preview(&mut h,"timed-expanded.png");
    let (_,cur,next)=(shape_text(&h,"昨天的雨").unwrap(),shape_text(&h,"在城市").unwrap(),shape_text(&h,"遥远的灯光").unwrap());
    assert!(cur.bottom()<next.top());
    let text=(1..=10).map(|i|format!("第 {i} 行纯文本歌词")).collect::<Vec<_>>().join("\n");
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,crate::lyrics::from_plain(&text));
    let pointer=h.app.last_island.center()+Vec2::new(95.0,0.0);
    h.hover(pointer,0.5);
    assert!(shape_text(&h,"第 1 行").is_some());
    h.frame(vec![egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:Vec2::new(0.0,-120.0),modifiers:Default::default()}]);
    h.hover(pointer,0.6);
    preview(&mut h,"plain.png");
    assert!(shape_text(&h,"第 7 行").is_some());
    assert!(h.app.open && h.app.page==0);
}

fn cover_area(h:&H)->Rect {
    let id=("island-art-hold",&h.media.source,&h.media.title,&h.media.album);
    h.ctx.read_response(egui::Id::new(("card",true,id))).expect("cover control").interact_rect
}

#[test]
fn music_island_full_cover_and_title_are_separate_controls(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.media.source=crate::smtc::apple_music::APP_ID.into();
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    h.app.settings.expand_on_click=false;
    for _ in 0..65 {h.frame(vec![]);}
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,
        crate::lyrics::parse_lrc("[00:15]窗外的云悄悄飘散\n[00:30]沿着海岸慢一点走\n[00:40]直到天空染上了蓝\n[00:50]晚风把夏天留在了这里\n[01:00]远处的船载着灯火\n[01:10]让浪声把时间慢下来"));
    h.hover(h.app.last_island.center(),1.2);
    let initial=cover_area(&h);
    let title=shape_text(&h,"晚风经过").unwrap().center();
    let lyric=shape_text(&h,"晚风把").unwrap().center();
    let old_play=button(&h,("island-control",false,"play"));
    h.cmds.clear();
    h.click(initial.center());
    assert!(h.app.hold_open);
    h.hover(initial.center(),0.52);
    let big=cover_area(&h);
    assert!(initial.min.distance(big.min)<0.01 && initial.max.distance(big.max)<0.01,"{initial:?} {big:?}");
    assert!(shape_text(&h,"晚风经过").is_some());
    assert!(shape_text(&h,"晚风把").unwrap().center().distance(lyric)<1.0);
    preview(&mut h,"cover-focus.png");
    h.click(initial.center());
    h.hover(initial.center(),0.52);
    assert!(!h.app.hold_open && (cover_area(&h).width()-initial.width()).abs()<0.3);
    assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(_)|Cmd::MusicVolume(..)|Cmd::OpenMusicPlayer(_))));
    assert!(shape_text(&h,"晚风经过").is_some());
    h.cmds.clear();
    h.click(title);
    assert_eq!(h.cmds,[Cmd::OpenMusicPlayer(h.media.source.clone())]);
    assert!(!h.app.hold_open);
    h.cmds.clear();
    touch_tap(&mut h,43,title);
    assert_eq!(h.cmds,[Cmd::OpenMusicPlayer(h.media.source.clone())]);
    assert!(!h.app.hold_open,"a title tap must not also toggle cover hold");
    h.cmds.clear();
    h.click(old_play);
    assert_eq!(h.cmds,[Cmd::Media(Transport::Toggle)]);
    h.cmds.clear();
    h.click(initial.center());
    h.hover(initial.center(),0.5);
    h.click(lyric);
    assert!(matches!(&h.cmds[..],[Cmd::Media(Transport::Seek(_))]));
    assert!(h.app.hold_open);
    h.media.album="全新专辑".into();
    h.media.artwork=None;
    h.frame(vec![]);
    assert!(h.app.hold_open);
    assert!(shape_text(&h,"晚风经过").is_some());
}

#[test]
fn music_island_without_lyrics_title_cover_touch_and_restore(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.show_lyrics=false;
    h.media.playing=false;
    expand(&mut h);
    let title=shape_text(&h,"晚风经过").unwrap().center();
    let small=cover_area(&h);
    h.cmds.clear();
    h.click(title);
    assert_eq!(h.cmds,[Cmd::OpenMusicPlayer(h.media.source.clone())]);
    h.cmds.clear();
    touch_tap(&mut h,31,small.center());
    assert!(h.app.hold_open);
    h.hover(h.app.last_island.center(),0.48);
    let big=cover_area(&h);
    assert_eq!(big,small);
    h.click(big.center());
    h.hover(h.app.last_island.center(),0.48);
    assert!(!h.app.hold_open);
    assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(_)|Cmd::MusicVolume(..)|Cmd::OpenMusicPlayer(_))));
    touch_tap(&mut h,32,title);
    assert_eq!(h.cmds,[Cmd::OpenMusicPlayer(h.media.source.clone())]);
}

#[test]
fn music_island_cover_holds_open_until_clicked_again(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    let at=cover_area(&h).center();
    for locked in [true,false] {
        h.app.settings.player.position_locked=locked;
        h.hover(at,0.12);
        assert_eq!(h.cursor_icon,egui::CursorIcon::PointingHand);
    }
    h.click(at);
    h.hover(at,0.85);
    assert!(shape_text(&h,"再点一次解除保持").is_none());
    assert!(shape_text(&h,"点按保持展开").is_none());
    preview(&mut h,"cover-focus-pill.png");
    assert!(h.app.hold_open);
    h.hover(egui::pos2(2.0,2.0),1.35);
    assert!(h.app.hold_open && h.app.open);
    h.click(at);
    h.hover(egui::pos2(2.0,2.0),1.35);
    assert!(!h.app.hold_open && !h.app.open);
    expand(&mut h);
    assert!((cover_area(&h).width()-186.0).abs()<2.0);
}

#[test]
#[ignore="仅渲染点封面保持展开和解除，不涉及真实播放器"]
fn preview_cover_motion(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let path=std::path::PathBuf::from(std::env::var_os("ISLAND_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(path.join("cover")).unwrap();
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    h.app.settings.player.multiline=false;
    for _ in 0..70 {h.frame(vec![]);}
    expand(&mut h);
    let point=cover_area(&h).center();
    for frame in 0..55 {
        if frame==6 || frame==35 {h.click(point);}
        h.frame_at_refresh(vec![],30.0);
        preview(&mut h,&format!("cover/{frame:03}.png"));
    }
    assert!(!h.app.hold_open);
}

#[test]
fn music_island_display_mode_survives_restart_dpi_and_display_changes(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let screen=|width,height,dpi|{
        let bounds=Bounds{left:0,top:0,right:width,bottom:height};
        crate::display_layout::Display{id:"main".into(),label:"Screen".into(),bounds,work:bounds,
            primary:true,auto_bottom:0,dpi,refresh_millihertz:60000}
    };
    h.app.settings.island_size_auto=true;
    for (width,height,dpi,percent) in [(1536,864,96,85),(1920,1080,96,100),(2560,1440,96,120),
        (3840,2160,96,150),(3840,2160,192,100),(3840,2160,144,120)]{
        h.app.update_displays(vec![screen(width,height,dpi)],&h.ctx);
        assert_eq!(h.app.settings.island_size,percent);
        assert!(h.app.settings.island_size_auto);
    }
    h.app.settings.save();
    h.app.settings=crate::model::Settings::load();
    assert!(h.app.settings.island_size_auto);
    h.app.update_displays(vec![],&h.ctx);
    assert_eq!(h.app.settings.island_size,120);
    h.app.settings.island_size=100;
    h.app.settings.island_size_auto=false;
    h.app.settings.save();
    h.app.settings=crate::model::Settings::load();
    h.app.update_displays(vec![screen(3840,2160,96)],&h.ctx);
    assert_eq!(h.app.settings.island_size,100);
    assert!(!h.app.settings.island_size_auto);
    let file=crate::model::config_dir().join("settings.txt");
    for (value,auto) in [(100,true),(125,false)]{
        std::fs::write(&file,format!("island_size={value}\n")).unwrap();
        let legacy=crate::model::Settings::load();
        assert_eq!(legacy.island_size_auto,auto);
        assert_eq!(legacy.island_size,value);
    }
    let palette=crate::skin_paint::SOLID_LIGHT;
    assert_eq!(palette.paper,[255,255,255]);
    assert!(palette.ink.iter().all(|v|*v<40));
}

#[test]
fn music_island_pending_seek_aligns_both_lyrics_and_releases_on_timeout() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    let next=shape_text(&h,"远处的船").unwrap().center();
    h.hover(next,0.25);
    preview(&mut h,"line-hover.png");
    h.cmds.clear();
    h.click(next);
    assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(_)))).count(),1);
    assert!((h.app.lyric_position()-60.0).abs()<0.01);
    assert_eq!(h.app.island_lyric().unwrap().1,"远处的船载着灯火");
    h.hover(next,0.58);
    assert!((shape_text(&h,"远处的船").unwrap().center().y-h.app.last_island.top()-76.0).abs()<3.0);
    h.hover(next,2.6);
    assert!(h.app.music_seek_ui.is_none());
    assert!((h.app.lyric_position()-54.35).abs()<0.01);
    h.cmds.clear();
    h.media.position=62.0;
    h.hover(next,0.55);
    let later=shape_text(&h,"让浪声").unwrap().center();
    touch_tap(&mut h,39,later);
    assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(p)) if (*p-69.65).abs()<0.05)).count(),1);
}

#[test]
fn music_island_three_lines_never_collide_during_glide() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,
        crate::lyrics::parse_lrc("[00:32]昨天的大雨已经停了\n[00:50]在城市最安静的转角，我们停下脚步看远处的船\n[01:00]风从这座海边小城吹过，窗边的灯就一盏盏亮起来\n[01:10]等到清晨的列车开来"));
    expand(&mut h);
    preview(&mut h,"wrapped.png");
    h.media.position=60.0;
    for frame in 0..37 {
        h.frame(vec![]);
        let now=shape_text(&h,"在城市").unwrap();
        let next=shape_text(&h,"风从这座").unwrap();
        assert!(next.top()-now.bottom()>=4.0,"line collision at {frame}: {now:?} {next:?}");
    }
}

#[test]
fn music_island_scrub_preview_never_seeks_on_hover() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    let seek=h.ctx.read_response(egui::Id::new(("card-drag",true,"m-seek"))).unwrap().interact_rect;
    let target=seek.center();
    h.cmds.clear();
    let time=h.app.lyric_position();
    h.hover(target,0.45);
    preview(&mut h,"scrub-preview.png");
    assert!(shape_text(&h,"01:44").is_some(),"hovering halfway previews the target time");
    assert!(shape_text(&h,"01:44 / 03:28").is_some(),"preview and duration should stay together");
    assert_eq!(h.app.lyric_position(),time);
    assert!(h.app.music_seek_ui.is_none() && h.cmds.is_empty());
    h.hover(cover_area(&h).center(),0.4);
    assert!(shape_text(&h,"00:54").is_some(),"leaving the timeline restores the player's time");
    assert!(!h.app.hold_open && h.cmds.is_empty());
    preview(&mut h,"album-hover.png");
    h.click(target);
    assert_eq!(h.cmds.iter().filter(|cmd|matches!(cmd,Cmd::Media(Transport::Seek(p)) if (*p-104.0).abs()<0.05)).count(),1);
}

#[test]
fn music_island_reduced_motion_keeps_art_still_and_control_hit_targets() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.ctx.style_mut(|s|s.animation_time=0.0);
    expand(&mut h);
    let rect=cover_area(&h);
    h.hover(rect.center(),0.25);
    assert_eq!(cover_area(&h),rect);
    h.media.playing=false;
    h.frame(vec![]);
    for id in ["prev","play","next"] {
        let hit=h.ctx.read_response(egui::Id::new(("card",true,("island-control",false,id)))).unwrap();
        assert!(hit.interact_rect.width()>=32.0 && hit.interact_rect.height()>=32.0);
    }
    preview(&mut h,"panel-paused.png");
    h.click(rect.center());
    for _ in 0..2 {h.frame(vec![]);}
    assert!(h.app.hold_open && cover_area(&h)==rect);
}

#[test]
fn music_island_sweeps_short_lrc_on_both_surfaces_and_respects_switch() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let vertices=|h:&H|{
        let text=h.shapes.iter().find_map(|shape|match &shape.shape{
            egui::Shape::Text(t) if t.galley.text().contains("晚风把")=>Some(t),
            _=>None,
        }).unwrap();
        text.galley.rows.iter().flat_map(|r|{
            let count=r.glyphs.iter().filter(|g|!g.uv_rect.is_nothing()).count()*4;
            r.visuals.mesh.vertices[..count].iter()
        }).map(|v|(v.color.a(),v.pos.y)).collect::<Vec<_>>()
    };
    for expanded in [false,true] {
        if expanded {expand(&mut h);}
        h.app.settings.player.highlight=true;
        h.media.position=51.0;
        for _ in 0..45 {h.frame(vec![]);}
        let start=vertices(&h);
        assert!(start.len()>=32);
        assert!(start[0].0>start.last().unwrap().0+70);
        h.media.position=54.0;
        h.frame(vec![]);
        let mid=vertices(&h);
        assert!(mid[16].0>start[16].0+60);
        assert!(start.iter().zip(&mid).all(|(a,b)|a.1==b.1),"ordinary lines stay on their baseline");
        assert!(mid.last().unwrap().0<180);
        for _ in 0..6 {h.frame(vec![]);}
        assert_eq!(mid,vertices(&h),"unchanged audio position must not drift");
        h.ctx.style_mut(|s|s.animation_time=0.0);
        h.frame(vec![]);
        let fixed=vertices(&h);
        h.media.position=52.0;h.frame(vec![]);
        assert!(fixed.iter().zip(vertices(&h)).all(|(a,b)|a.1==b.1));
        h.ctx.style_mut(|s|s.animation_time=0.15);
        h.app.settings.player.highlight=false;
        h.frame(vec![]);
        let off=vertices(&h);
        assert!(off.iter().all(|v|v.0==off[0].0));
        h.app.settings.player.highlight=true;
    }
}

#[test]
fn music_island_square_panel_matches_cover_lyrics_controls_and_switch() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let defaults=crate::model::IslandMusic::default();
    assert!(!defaults.multiline);
    let old:crate::model::IslandMusic=serde_json::from_str(r#"{"bar_width":300}"#).unwrap();
    assert!(!old.multiline && old.bar_width==300);
    h.app.settings.player.multiline=false;
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Notch;
    for _ in 0..70 {h.frame(vec![]);}
    expand(&mut h);
    preview(&mut h,"single.png");
    let bounds=h.app.last_island;
    assert!((bounds.width()-512.0).abs()<2.0 && (bounds.height()-186.0).abs()<2.0,"{bounds:?}");
    let title=shape_text(&h,"晚风经过").unwrap().center();
    let row=shape_text(&h,"晚风把").unwrap().center();
    assert!(title.x<bounds.left()+186.0 && row.x>bounds.left()+206.0);
    assert!(shape_text(&h,"远处的船").is_none());
    let cover=cover_area(&h);
    let visual=Rect::from_min_size(bounds.min+Vec2::splat(8.),Vec2::splat(170.));
    let layers=h.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Rect(r)
        if r.rect.min.distance(visual.min)<1. && r.rect.max.distance(visual.max)<1.
            && r.corner_radius==egui::CornerRadius::same(16) && r.brush.is_some())).count();
    assert_eq!(layers,2,"photo and scrim share the inset and all four corners");
    assert!(visual.contains(title) && cover.contains_rect(visual));
    h.cmds.clear();
    h.click(cover.center());
    h.hover(cover.center(),0.52);
    assert!(h.app.hold_open && shape_text(&h,"晚风经过").is_some());
    assert!(!h.cmds.iter().any(|c| matches!(c,Cmd::OpenMusicPlayer(_))));
    preview(&mut h,"single-focus.png");
    h.click(cover.center());
    h.hover(cover.center(),0.50);
    assert!(!h.app.hold_open && shape_text(&h,"晚风经过").is_some());
    h.click(title);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::OpenMusicPlayer(_))));
    h.click(row);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(p)) if (*p-49.65).abs()<0.05)));
    let seek=h.ctx.read_response(egui::Id::new(("card-drag",true,"m-seek"))).unwrap().interact_rect;
    assert!(row.y<seek.top() && seek.left()>bounds.left()+186.0);
    h.click(seek.center());
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(p)) if (*p-104.0).abs()<1.0)));
    h.click(button(&h,"island-mute"));
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::MusicVolume(Transport::SetMute(true),_))));
    let play=button(&h,("island-control",false,"play"));
    let mute=button(&h,"island-mute");
    h.app.settings.player.multiline=true;
    h.hover(bounds.center(),1.0);
    assert!(h.app.settings.player.multiline);
    assert_eq!(h.app.last_island,bounds);
    assert_eq!(cover_area(&h),cover);
    assert_eq!(button(&h,("island-control",false,"play")),play);
    assert_eq!(button(&h,"island-mute"),mute);
    assert_eq!(seek,h.ctx.read_response(egui::Id::new(("card-drag",true,"m-seek"))).unwrap().interact_rect);
    h.app.settings.save();
    assert!(crate::model::Settings::load().player.multiline);
    h.app.settings.player.multiline=false;
    h.hover(bounds.center(),1.0);
    assert!(!h.app.settings.player.multiline);
    h.app.settings.player.album_color=false;
    h.app.settings.skin=crate::model::Skin::Cream;
    h.media.playing=false;
    for _ in 0..35 {h.frame(vec![]);}
    preview(&mut h,"single-white.png");
    assert!(shape_text(&h,"晚风经过").is_some());
}

#[test]
fn music_island_menu_render_in_both_themes(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::app::island_menu::{SIZE,preview as menu};
    let h=H::new();
    crate::locale::set(crate::locale::Language::Chinese);
    let mut raster=crate::preview_raster::Raster::new(SIZE.x as usize,SIZE.y as usize);
    for (dark,locked) in [(true,true),(true,false),(false,true),(false,false)] {
        for multiline in [false,true] {
            for _ in 0..2 {
                let raw=egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,SIZE)),..Default::default()};
                let out=h.ctx.run(raw,|ctx|{egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|menu(ui,dark,locked,multiline));});
                raster.update_textures(&out.textures_delta);
                assert!(out.shapes.len()>20);
                let labels:Vec<_>=out.shapes.iter().filter_map(|s|match &s.shape {
                    egui::Shape::Text(t)=>Some(t.galley.text()),_=>None,
                }).collect();
                assert!(!labels.contains(&"展开播放器"));
                assert!(!labels.contains(&"逐字高亮"));
                for label in ["收起封面","跟随封面","黑","白"] {assert_eq!(labels.iter().filter(|&&t|t==label).count(),1);}
                assert!(!labels.contains(&"单句歌词") && !labels.contains(&"多行歌词"));
                assert_eq!(labels.iter().filter(|s|s.contains("歌词")).count(),1);
                assert!(labels.contains(&if multiline {"关闭多行歌词"}else{"开启多行歌词"}));
                assert!(labels.contains(&if locked {"取消固定"}else{"固定位置"}));
                assert!(labels.contains(&if locked {"位置已锁定"}else{"可自由拖动"}));
                let ops=h.ctx.tessellate(out.shapes,1.0);
                raster.buf.fill([0.1,0.12,0.16,1.0]);
                raster.draw(&ops,1.0);
                raster.free_textures(&out.textures_delta);
            }
            if let Some(path)=std::env::var_os("ISLAND_PREVIEW_DIR"){
                let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);
                image::RgbaImage::from_raw(SIZE.x as u32,SIZE.y as u32,rgba).unwrap()
                    .save(std::path::Path::new(&path).join(format!("menu{}{}-{}.png",if locked{""}else{"-free"},if multiline{"-multi"}else{""},if dark{"dark"}else{"light"}))).unwrap();
            }
        }
    }
}

#[test]
fn music_island_drag_lock_four_edges_and_restart(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::Dock;
    for (bounds,scale) in [(Bounds{left:0,top:0,right:1920,bottom:1080},1.0),
        (Bounds{left:-1440,top:0,right:0,bottom:2560},1.5)] {
        let mut h=player(410);
        h.app.set_taskbar_slot(None);
        h.app.update_taskbar_lane(None,1.0);
        h.app.settings.taskbar=false;
        h.app.settings.dock=Dock::Top;
        h.app.settings.island_offset=0;
        h.app.settings.player.position_locked=true;
        h.app.settings.player.multiline=false;
        let w=(bounds.right-bounds.left) as f32/scale;
        let y=(bounds.bottom-bounds.top) as f32/scale;
        for (locked,dock,dest) in [
            (true,Dock::Top,egui::pos2(9.0,y*0.6)),
            (false,Dock::Left,egui::pos2(9.0,y*0.6)),
            (false,Dock::Right,egui::pos2(w-9.0,y*0.47)),
            (false,Dock::Bottom,egui::pos2(w*0.38,y-8.0)),
            (false,Dock::Top,egui::pos2(w*0.59,8.0)),
        ] {
            h.app.settings.player.position_locked=locked;
            for _ in 0..70 {island_drag_frame(&mut h,bounds,scale,None,None);}
            let screen=island_drag_frame(&mut h,bounds,scale,None,None);
            let before=h.app.last_island;
            let grip=before.center()-screen.min.to_vec2();
            island_drag_frame(&mut h,bounds,scale,Some(grip),Some(true));
            island_drag_frame(&mut h,bounds,scale,Some(grip+Vec2::new(3.,0.)),None);
            assert!(!h.app.dragging_position());
            island_drag_frame(&mut h,bounds,scale,Some(dest),None);
            assert_eq!(h.app.dragging_position(),!locked,"drag from {before:?} to {dest:?}");
            if !locked {assert_eq!(h.cursor_icon,egui::CursorIcon::PointingHand);}
            // Stop at the edge before releasing: a high-speed pass now stays free.
            for _ in 0..7 {island_drag_frame(&mut h,bounds,scale,Some(dest),None);}
            island_drag_frame(&mut h,bounds,scale,Some(dest),Some(false));
            assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(_)))),"drag must not seek");
            assert_eq!(h.app.settings.dock,dock);
            if !locked {
                let loaded=crate::model::Settings::load();
                assert_eq!(loaded.dock,dock);
                assert!(!loaded.player.position_locked);
                assert_eq!(loaded.island_offset,h.app.settings.island_offset);
            }
        }
    }
}

#[test]
fn music_island_side_caption_latin_chinese_and_sizing(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::Dock;
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.taskbar=false;
    h.app.settings.dock=Dock::Left;
    h.app.settings.player.multiline=false;
    for _ in 0..90{h.frame(vec![]);}
    assert!((h.app.last_island.width()-56.).abs()<1.5 && (h.app.last_island.height()-240.).abs()<1.5,"{:?}",h.app.last_island);
    assert!(h.app.island_lyric().is_some());
    let square=|h:&H|h.shapes.iter().find_map(|s|match &s.shape{
        egui::Shape::Rect(r) if r.brush.is_some() && (r.rect.width()-42.).abs()<0.5 &&
            (r.rect.height()-42.).abs()<0.5 && r.corner_radius.nw<12 =>Some((r.rect,r.brush.as_ref().unwrap().fill_texture_id)),
        _=>None
    }).expect("static rounded square on the side");
    let first=square(&h);
    preview(&mut h,"side.png");
    h.media.position+=1.5;
    for _ in 0..30{h.frame(vec![]);}
    assert_eq!(square(&h),first);
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,crate::lyrics::parse_lrc("[00:50]Night 100 晚风\n[01:00]After rain"));
    h.app.settings.dock=Dock::Right;
    for _ in 0..50 {h.frame(vec![]);}
    preview(&mut h,"side-mixed.png");
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Night") && t.angle>1.5)));
    h.cmds.clear();
    let caption=h.app.compact_lyric_rect.unwrap().center();
    assert!(!square(&h).0.contains(caption));
    h.click(caption);
    assert!(!h.app.open);
    assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(p)) if (*p-49.65).abs()<0.01)).count(),1);
    h.cmds.clear();
    assert!(square(&h).0.contains(Pos2::new(h.app.last_island.center().x,h.app.last_island.top()+28.0)));
    expand(&mut h);
    assert!(h.app.open && !h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(_)))));
    preview(&mut h,"side-open.png");
    assert!(h.app.last_island.contains_rect(shape_text(&h,"Night").unwrap()));
}

#[test]
fn music_island_unlock_from_menu_drag_into_and_out_of_taskbar(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::{Dock,Settings,TaskbarSpot};
    use crate::display_layout::Display;
    let mut h=player(410);
    let bounds=Bounds{left:0,top:0,right:1920,bottom:1200};
    let work=Bounds{bottom:1140,..bounds};
    h.app.displays=vec![Display{id:"main".into(),label:String::new(),bounds,work,auto_bottom:0,primary:true,dpi:96,refresh_millihertz:60_000}];
    h.app.settings.dock=Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.taskbar_spot=TaskbarSpot::Auto;
    h.app.settings.player.position_locked=true;
    h.ctx.set_embed_viewports(false);
    let menu_click=|h:&mut H,pos:Pos2|{
        for down in [None,Some(true),Some(false)] {
            h.t+=1./60.;
            let t=h.t;
            egui::Context::set_immediate_viewport_renderer(move|ctx,mut viewport|{
                let id=viewport.ids.this;
                let mut events=vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed)=down{
                    events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()});
                }
                let raw=egui::RawInput{time:Some(t),viewport_id:id,events,
                    screen_rect:Some(Rect::from_min_size(Pos2::ZERO,crate::app::island_menu::SIZE)),
                    viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(1.),focused:Some(true),..Default::default()})).collect(),
                    ..Default::default()};
                let _=ctx.run(raw,|child|(viewport.viewport_ui_cb)(child));
            });
            let _=h.ctx.run(egui::RawInput{time:Some(t),..Default::default()},|ctx|{
                assert!(h.app.music_menu_frame(ctx,false).is_none());
            });
        }
    };
    h.app.open_music_menu(&h.ctx,Some((960,15)));
    let initially_open=h.app.open;
    menu_click(&mut h,Pos2::new(248.,86.));
    assert!(!h.app.settings.player.position_locked && !Settings::load().player.position_locked);
    assert_eq!(h.app.open,initially_open,"the right side toggles position only");
    menu_click(&mut h,Pos2::new(162.,86.));
    assert!(h.app.settings.player.position_locked && Settings::load().player.position_locked);
    menu_click(&mut h,Pos2::new(82.,86.));
    assert!(!h.app.settings.player.position_locked && !Settings::load().player.position_locked);
    assert!(!Settings::default().player.multiline);
    assert!(h.app.settings.player.multiline);
    for (x,expected) in [(35.,false),(279.,true),(90.,false)] {
        menu_click(&mut h,Pos2::new(x,34.));
        assert_eq!(h.app.settings.player.multiline,expected);
        assert_eq!(Settings::load().player.multiline,expected);
        assert!(!h.app.settings.player.position_locked);
    }
    let progress=h.app.settings.player.progress_album_color;
    let highlight=h.app.settings.player.highlight;
    for hidden in [true,false] {
        menu_click(&mut h,Pos2::new(96.,110.));
        assert_eq!(h.app.settings.player.hide_cover,hidden);
        assert_eq!(Settings::load().player.hide_cover,hidden);
    }
    for (x,album,paper) in [(166.,false,false),(273.,false,true),(75.,true,false)] {
        menu_click(&mut h,Pos2::new(x,139.));
        let saved=Settings::load();
        assert_eq!(saved.player.album_color,album);
        assert_eq!(saved.skin==crate::model::Skin::Cream,paper);
        assert_eq!(saved.player.progress_album_color,progress);
        assert_eq!(saved.player.highlight,highlight);
    }
    // Navigate by the visible Settings entry, independently of the current
    // menu row heights. The bottom row is now the distinct Quit action.
    let place=std::sync::Arc::new(std::sync::Mutex::new(None));
    let capture=place.clone();
    h.t+=1./60.;
    let timestamp=h.t;
    egui::Context::set_immediate_viewport_renderer(move|ctx,mut viewport|{
        let id=viewport.ids.this;
        let raw=egui::RawInput{viewport_id:id,time:Some(timestamp),
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,crate::app::island_menu::SIZE)),
            viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(1.),focused:Some(true),..Default::default()})).collect(),
            ..Default::default()};
        let output=ctx.run(raw,|child|(viewport.viewport_ui_cb)(child));
        *capture.lock().unwrap()=output.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Text(t) if t.galley.text()==crate::tr!("设置","Settings")=>Some(t.visual_bounding_rect().center()),
            _=>None
        });
    });
    let _=h.ctx.run(egui::RawInput{time:Some(h.t),..Default::default()},|ctx|{
        assert!(h.app.music_menu_frame(ctx,false).is_none());
    });
    let settings=place.lock().unwrap().expect("menu must include Settings");
    menu_click(&mut h,settings);
    assert!(h.app.settings_open);
    h.app.settings_open=false;
    let frame=|h:&mut H,p:Option<Pos2>,button:Option<bool>|{
        let on=h.app.settings.in_taskbar();
        let slot=taskbar_test_slot(15,620,false);
        h.app.set_taskbar_drop(Some(slot));
        h.app.set_taskbar_slot(on.then_some(slot));
        h.app.update_taskbar_lane(Some(bounds),1.);
        let area=if on || h.app.settings.dock!=Dock::Bottom {bounds}else{work};
        island_drag_frame(h,area,1.,p,button)
    };
    for (dest,in_bar) in [(Pos2::new(220.,1170.),true),(Pos2::new(960.,4.),false)]{
        for _ in 0..80 {frame(&mut h,None,None);}
        let screen=frame(&mut h,None,None);
        let grip=h.app.last_island.center()-screen.min.to_vec2();
        frame(&mut h,Some(grip),Some(true));
        frame(&mut h,Some(grip+Vec2::new(10.,0.)),None);
        assert!(h.app.dragging_position(),"drag from {grip:?}, destination {dest:?}");
        for _ in 0..20 {frame(&mut h,Some(dest),None);}
        assert_eq!(h.app.taskbar_lane.is_some(),in_bar);
        frame(&mut h,Some(dest),Some(false));
        let saved=Settings::load();
        assert_eq!(saved.in_taskbar(),in_bar);
        assert_eq!(saved.dock,if in_bar{Dock::Bottom}else{Dock::Top});
        assert!(!h.app.hold_open && !h.app.dragging_position());
    }
}

#[test]
fn music_island_pill_has_dark_continuous_edges(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.taskbar=false;
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    for _ in 0..80 {h.frame(vec![]);}
    preview(&mut h,"floating.png");
    for scale in [1.,1.5,2.] {
        let bounds=Bounds{left:0,top:0,right:2560,bottom:1600};
        for _ in 0..24{island_drag_frame(&mut h,bounds,scale,None,None);}
        let r=h.app.last_island;
        let mesh=h.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Mesh(m) if m.calc_bounds().width()>r.width()-2. &&
                m.calc_bounds().center().distance(r.center())<2. =>Some(m),
            _=>None,
        }).expect("antialiased capsule mesh");
        let mut top=false;
        let mut left=false;
        for v in &mesh.vertices {
            if v.color.a()==0 {
                assert_eq!(v.color,egui::Color32::TRANSPARENT);
                continue;
            }
            assert!(v.color.r().max(v.color.g()).max(v.color.b())<150,"no white hairline");
            if (v.pos.y-r.top()).abs()<1.6 && v.pos.x<r.center().x {top=true;}
            if (v.pos.x-r.left()).abs()<1.6 && v.pos.y<=r.center().y+0.1 {left=true;}
        }
        assert!(top && left,"continuous arc at {scale}x {r:?}");
    }
}


/// Compare equally timed samples. Variant geometry exists only in this test.
#[test]
#[ignore="本机生成同比例胶囊对照"]
fn preview_capsule_spacing() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let dir=std::path::PathBuf::from(std::env::var_os("ISLAND_PREVIEW_DIR").unwrap());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.0);
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.player.album_color=true;
    h.app.settings.player.bar_width=300;
    h.app.settings.player.progress=true;
    for _ in 0..60 {h.frame(vec![]);}
    let canvas=Rect::from_min_size(Pos2::ZERO,Vec2::new(364.,54.));
    for (tag,width,radius,metrics) in [
        ("current",300.,8.1,[5.,21.,34.,19.]),
        ("round",320.,15.,[10.,20.,38.,22.]),
        ("wide",340.,15.,[12.,20.,42.,24.]),
    ] {
        let rect=Rect::from_center_size(canvas.center(),Vec2::new(width,30.));
        let mut raw=egui::RawInput{screen_rect:Some(canvas),time:Some(h.t),..Default::default()};
        raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(2.);
        let output=h.ctx.run(raw,|ctx|{
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx,|ui|{
                h.app.capsule_study(ui,rect,radius,metrics);
            });
        });
        let raster=h.music_preview.as_mut().unwrap();
        raster.update_textures(&output.textures_delta);
        assert_eq!(output.pixels_per_point,2.);
        raster.w=728;
        raster.h=108;
        raster.buf.resize(raster.w*raster.h,[0.;4]);
        raster.buf.fill([0.;4]);
        raster.draw(&h.ctx.tessellate(output.shapes,2.0),2.0);
        let crop=image::RgbaImage::from_fn(728,108,|x,y|{
            let p=raster.buf[y as usize*raster.w+x as usize];
            let a=p[3].clamp(0.0,1.0);
            let unpremul=|c:f32| (255.0*c/a.max(0.0001)).round() as u8;
            image::Rgba([unpremul(p[0]),unpremul(p[1]),unpremul(p[2]),(255.0*a).round() as u8])
        });
        crop.save(dir.join(format!("shape-{tag}.png"))).unwrap();
    }
}


#[test]
fn music_island_taskbar_has_independent_live_card_and_resident() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (width,right,pill,ppp) in [(402,false,true,1.),(405,true,false,1.25),(114,true,true,1.5)]{
        let mut h=player(width);
        let slot=crate::taskbar_lane::Slot {
            window:1,bar:Bounds{left:0,top:1080-(48.*ppp) as i32,right:1920,bottom:1080},
            left:if right {1908-width}else{12},right:if right {1908}else{12+width},
            anchor_right:right,light:!pill,split:960,
        };
        h.app.settings.taskbar_pill=pill;
        h.app.settings.player.bar_width=300;
        h.app.settings.player.multiline=false;
        h.app.set_taskbar_slot(Some(slot));
        h.app.update_taskbar_lane(Some(Bounds{left:0,top:0,right:1920,bottom:1080}),ppp);
        h.app.settings.expand_on_click=false;
        for _ in 0..66 {h.frame(vec![]);}
        let home=h.app.last_island;
        let center=home.center();
        let bar_y=h.window().bottom()-48.;
        assert!(home.width()<=width as f32/ppp+0.1);
        h.hover(center,1.0);
        assert!(h.app.open);
        let panel=h.app.last_island;
        assert!((panel.bottom()-bar_y+8.).abs()<0.5,"{panel:?}");
        assert!((panel.width()-512.).abs()<0.1 && h.region.contains_rect(home));
        assert_eq!(h.secondary_hit,Some(home));
        assert!(h.hit.contains(panel.center()) && !h.hit.intersects(home));
        let bridge=egui::pos2(center.x,bar_y-3.);
        h.hover(bridge,0.72);
        assert!(h.app.open && !h.hit.contains(bridge) && !h.secondary_hit.unwrap().contains(bridge));
        h.hover(panel.center(),0.65);
        assert_eq!(h.secondary_hit,Some(home));
        if !right {
            let both=panel.union(home);
            preview_rect(&mut h,"taskbar-dual.png",both,Some(bar_y));
            let texts=h.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Text(t)
                if t.galley.text().contains("晚风把"))).count();
            assert!(texts>=2,"current lyric must appear on both surfaces");
            h.hover(center,0.3);
            let mini=button(&h,("island-control",true,"play"));
            assert!(home.contains(mini));
            h.cmds.clear();h.click(mini);
            assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Toggle))).count(),1);
            assert!(h.app.open && !h.app.hold_open);
            let cover=cover_area(&h).center();
            h.click(cover);
            h.hover(egui::pos2(2.,2.),1.);
            assert!(h.app.open && h.app.hold_open && h.secondary_hit==Some(home));
            h.click(cover);
            h.hover(center,0.3);
            h.cmds.clear();
            for pressed in [true,false] {
                h.frame(vec![egui::Event::PointerButton{pos:center,button:egui::PointerButton::Secondary,
                    pressed,modifiers:Default::default()}]);
            }
            assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::IslandMenu(_))).count(),1);
        }
        h.hover(egui::pos2(2.,2.),1.4);
        assert!(!h.app.open && h.secondary_hit.is_none());
        assert_eq!(h.app.last_island,home);
    }
}


#[test]
fn music_island_shape_selection_changes_only_the_closed_capsule(){
    use crate::model::{Dock,IslandShape};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    h.app.settings.taskbar=false;
    h.app.settings.island_shape=IslandShape::Pill;
    h.app.settings.player.bar_width=300;
    h.app.settings.dock=Dock::Top;
    for (round,w,inset,side) in [(false,300.,5.,21.),(true,320.,10.,20.)] {
        h.app.settings.island_shape=if round {IslandShape::Pill}else{IslandShape::Notch};
        h.hover(egui::pos2(1.,320.),1.3);
        let base=h.app.last_island;
        assert!((base.width()-w).abs()<0.5 && (base.height()-30.).abs()<0.5);
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Rect(r)
            if r.brush.is_some() && (r.rect.width()-side).abs()<0.2 && (r.rect.height()-side).abs()<0.2
            && (r.rect.left()-base.left()-inset).abs()<0.2 && r.corner_radius.nw<=5)));
        preview(&mut h,if round{"bar-b.png"}else{"bar-a.png"});
        expand(&mut h);
        // The opening spring can still be settling below a physical pixel.
        let panel=h.app.last_island;
        assert!((panel.size()-egui::vec2(512.,186.)).length()<0.1);
        assert!((cover_area(&h).size()-egui::Vec2::splat(186.)).length()<0.1);
        assert!((cover_area(&h).min-panel.min).length()<0.1);
        let play=button(&h,("island-control",false,"play"));
        assert!(panel.contains(play) && !cover_area(&h).contains(play));
    }
}

#[test]
fn music_island_progress_is_independent_and_resets_without_color() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let old:crate::model::IslandMusic=serde_json::from_str(r#"{"album_color":false,"progress":false}"#).unwrap();
    assert!(!old.album_color && !old.progress && old.progress_album_color && old.bold_lyrics);
    let mut h=player(410);
    h.app.settings.player.album_color=false;
    h.app.settings.player.progress_album_color=true;
    h.app.settings.skin=crate::model::Skin::Classic;
    expand(&mut h);
    preview(&mut h,"graphite-album.png");
    let art=|color|std::sync::Arc::new(egui::ColorImage::new([8,8],color));
    h.media.artwork=Some(art(egui::Color32::RED));
    h.frame(vec![]);
    let red=h.app.music_progress_color();
    assert!(red.r()>red.b()+50);
    preview(&mut h,"progress-red.png");
    h.media.artwork=Some(art(egui::Color32::BLUE));
    h.frame(vec![]);
    let blue=h.app.music_progress_color();
    assert!(blue.b()>blue.r()+50);
    h.app.settings.skin=crate::model::Skin::Cream;
    h.frame(vec![]);
    let navy=h.app.music_progress_color();
    assert!(navy.b()>navy.r()+50 && navy!=blue);
    preview(&mut h,"progress-blue-light.png");
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.player.album_color=true;
    h.app.settings.player.progress_album_color=false;
    h.frame(vec![]);
    assert_eq!(h.app.music_progress_color(),crate::theme::control_accent(true));
    h.app.settings.player.progress_album_color=true;
    h.frame(vec![]);
    let ice=h.app.music_progress_color();
    assert!(ice.b()>ice.r()+48 && ice.r()>blue.r());
    h.media.artwork=None;
    h.media.artist="Someone else".into();
    h.frame(vec![]);
    assert_eq!(h.app.music_progress_color(),crate::theme::control_accent(true));
    for color in [egui::Color32::WHITE,egui::Color32::BLACK,egui::Color32::TRANSPARENT] {
        h.media.artwork=Some(art(color));
        h.frame(vec![]);
        assert_eq!(h.app.music_progress_color(),crate::theme::control_accent(true));
    }
}

#[test]
fn music_island_compact_lyric_seek_all_edges_and_taskbar() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::Dock;
    for dock in [None,Some(Dock::Top),Some(Dock::Bottom),Some(Dock::Left),Some(Dock::Right)] {
        let mut h=player(410);
        if let Some(edge)=dock {
            h.app.set_taskbar_slot(None);
            h.app.update_taskbar_lane(None,1.);
            h.app.settings.taskbar=false;
            h.app.settings.dock=edge;
            h.app.settings.expand_on_click=false;
        }
        h.app.settings.player.position_locked=false;
        h.app.settings.expand_speed=crate::model::ExpandSpeed::Fast;
        for _ in 0..70 { h.frame(vec![]); }
        let p=h.app.compact_lyric_rect.expect("lyrics are visible").center();
        h.cmds.clear();
        h.hover(p,0.21);
        assert!(!h.app.open && h.cmds.is_empty());
        h.click(p);
        let targets=h.cmds.iter().filter_map(|c|if let Cmd::Media(Transport::Seek(t))=c {Some(*t)}else{None}).collect::<Vec<_>>();
        assert_eq!(targets,vec![49.65],"at {:?} in {:?}",p,h.app.last_island);
        assert!(!h.app.open && !h.app.hold_open);
        assert!((h.app.lyric_position()-50.0).abs()<0.01);
        h.hover(egui::pos2(2.,2.),0.5);
        h.app.settings.lyric_delay_ms=350;
        h.media.position=57.;
        h.hover(egui::pos2(2.,2.),2.6);
        h.cmds.clear();
        let point=h.app.compact_lyric_rect.unwrap().center();
        touch_tap(&mut h,88,point);
        assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(p)) if (*p-50.35).abs()<0.01)).count(),1);
        assert!(!h.app.open && !h.app.hold_open);
    }
}

#[test]
fn music_island_compact_lyric_does_not_seek_after_change_or_on_title() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let p=h.app.compact_lyric_rect.unwrap().center();
    h.hover(p,0.13);
    h.cmds.clear();
    let press=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    h.frame(vec![press(true)]);
    h.media.album="Different sleeve".into();
    h.frame(vec![]);
    h.frame(vec![press(false)]);
    assert!(h.app.compact_lyric_rect.is_none());
    h.click(p);
    assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(_)))));
    assert!(h.app.open,"ordinary title can still expand");
}

#[test]
fn music_island_compact_lyric_respects_scrubbing_and_plain_text() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    h.app.settings.taskbar=false;
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.player.album_color=false;
    h.app.settings.player.progress=true;
    for _ in 0..65 { h.frame(vec![]); }
    preview(&mut h,"graphite-compact.png");
    let area=h.app.compact_lyric_rect.unwrap();
    h.hover(area.center(),0.1);
    let seek=h.ctx.read_response(egui::Id::new(("card-drag",true,"capsule-seek"))).unwrap().interact_rect;
    assert!(area.bottom()<seek.top());
    h.cmds.clear();
    h.click(seek.center());
    assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(t)) if (*t-104.0).abs()<1.0)).count(),1);
    assert!(!h.app.open);
    h.media.duration=0.;
    h.frame(vec![]);
    assert!(h.app.compact_lyric_rect.is_none());
    h.media.duration=208.;
    h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,crate::lyrics::from_plain("没有时间轴的歌词"));
    h.frame(vec![]);
    assert!(h.app.compact_lyric_rect.is_none());
}

#[test]
fn music_island_lyric_weight_compare_same_timestamp_and_controls() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    h.app.settings.taskbar=false;
    h.app.settings.dock=crate::model::Dock::Top;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.player.album_color=false;
    h.app.settings.player.bar_width=300;
    h.app.settings.player.highlight=true;
    h.app.settings.lyric_delay_ms=-150;
    h.media.position=52.9;
    for _ in 0..65 { h.frame(vec![]); }
    for expanded in [false,true] {
        if expanded {
            expand(&mut h);
            let cover=cover_area(&h).center();
            h.hover(cover,0.5);
        }
        let layout=h.app.last_island;
        for (bold,weight) in [(false,"regular"),(true,"bold")] {
            h.app.settings.player.bold_lyrics=bold;
            h.frame(vec![]);
            let text=h.shapes.iter().find_map(|s|match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("晚风把")=>Some(t),
                _=>None
            }).unwrap();
            let font=&text.galley.job.sections[0].format.font_id;
            let expected=crate::theme::lyric_weight(bold);
            assert_eq!(font.family,crate::theme::font(font.size,expected).family);
            let colors=&text.galley.rows[0].visuals.mesh.vertices;
            let lo=colors.iter().map(|v|v.color.a()).min().unwrap();
            let hi=colors.iter().map(|v|v.color.a()).max().unwrap();
            assert!(hi>=250 && lo<=110,"rest={lo}, sung={hi}");
            assert!(h.app.last_island.center().distance(layout.center())<0.2);
            let view=if expanded {"expanded"} else {"compact"};
            preview(&mut h,&format!("lyrics-{weight}-{view}.png"));
        }
    }
    let p=shape_text(&h,"远处的船").unwrap().center();
    h.cmds.clear();
    h.click(p);
    assert_eq!(h.cmds.iter().filter(|c|matches!(c,Cmd::Media(Transport::Seek(t)) if (*t-59.85).abs()<0.01)).count(),1);
}

#[test]
fn music_island_auto_alignment_preserves_manual_and_seek_round_trip() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    h.app.settings.lyric_delay_ms=-50;
    assert!(h.app.settings.player.auto_lyric_sync);
    h.app.ly.sync.correction=Some(180);
    h.frame(vec![]);
    assert!((h.app.lyric_position()-53.87).abs()<0.001);
    let point=shape_text(&h,"远处的船").unwrap().center();
    h.cmds.clear();
    h.click(point);
    assert!(h.cmds.iter().any(|cmd|matches!(cmd,Cmd::Media(Transport::Seek(at)) if (at-60.13).abs()<0.001)));
    assert!((h.app.lyric_position()-60.).abs()<0.001);
    h.app.settings.player.auto_lyric_sync=false;
    assert_eq!(h.app.lyric_sync_adjustment_ms(),None);
    assert_eq!(h.app.settings.lyric_delay_ms,-50);
    h.app.update_lyric_sync(true);
    h.app.settings.player.auto_lyric_sync=true;
    assert_eq!(h.app.lyric_sync_adjustment_ms(),None);
    h.app.ly.sync.correction=Some(-160);
    h.media.song_id=Some(33);
    h.media.title="测试换曲".into();
    h.frame(vec![]);
    assert_eq!(h.app.lyric_sync_adjustment_ms(),None);
    assert_eq!(h.app.settings.lyric_delay_ms,-50);
}

#[test]
fn music_island_album_has_contrast_and_live_meter_preview() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.player.album_color=true;
    h.app.settings.player.progress_album_color=true;
    h.app.settings.skin=crate::model::Skin::Classic;
    expand(&mut h);
    h.app.preview_meter(&[0.28,0.41,0.08,0.60,0.84,0.46,0.52,0.35,0.17,0.14,0.83,0.51,0.94,0.45,0.26,0.31,0.47,0.15,0.76,0.45,0.17,0.20,0.42]);
    h.frame(vec![]);
    preview(&mut h,"album-live-levels.png");
    let convert=|ink:egui::Color32| [ink.r(),ink.g(),ink.b()].map(|v|f32::from(v)/255.);
    // The thin line needs contrast between the two actual segments,
    // independently of the wash on the rest of the player.
    for rgb in [[255,0,0],[0,255,0],[0,0,255],[46,40,11],[255,210,45],[40,105,168],[69,185,201],[196,72,221]] {
        let [r,g,b]=rgb;
        h.media.artwork=Some(Arc::new(egui::ColorImage::new([8,8],egui::Color32::from_rgb(r,g,b))));
        h.frame(vec![]);
        let ink=h.app.music_progress_color();
        let rail=crate::fluid::ProgressTint::rail(ink,true,true);
        let ratio=crate::glass::contrast(convert(ink),convert(rail));
        assert!(ratio>=4.5,"{rgb:?} {ink:?} {ratio}");
    }
}

#[test]
fn music_island_unconfirmed_seek_releases_both_progress_and_lyrics() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    expand(&mut h);
    let next=shape_text(&h,"远处的船").unwrap().center();
    h.click(next);
    assert!(h.app.music_seek_ui.is_some());
    h.app.seek_failed("进度未确认");
    assert!(h.app.music_seek_ui.is_none() && h.app.toast_below);
    assert!((h.app.lyric_position()-54.35).abs()<0.001);
}

#[test]
fn music_island_progress_pair_stays_soft_on_bright_covers() {
    use crate::fluid::ProgressTint;
    let rgb=|c:egui::Color32| [c.r(),c.g(),c.b()].map(|n|f32::from(n)/255.);
    let swatches=[0,32,64,88,119,156,180,210,242,255];
    let mut checked=0;
    let mut worst=21.0_f32;
    let mut peak=0.0_f32;
    for r in swatches {for g in swatches {for b in swatches {
        let art=egui::ColorImage::new([1,1],egui::Color32::from_rgb(r,g,b));
        let Some(pair)=ProgressTint::sample(&art) else {continue;};
        for (ink,dark,album) in [(pair.on_album,true,true),(pair.dark,true,false),(pair.light,false,false)] {
            let rail=ProgressTint::rail(ink,dark,album);
            let ratio=crate::glass::contrast(rgb(ink),rgb(rail));
            assert!(ratio>=4.5,"{r} {g} {b}, {ink:?} vs {rail:?}: {ratio}");
            if album {
                let luma=crate::glass::rel_luminance(rgb(ink));
                assert!((0.32..=0.37).contains(&luma));
                peak=peak.max(luma);
            }
            worst=worst.min(ratio);
            checked+=1;
        }
    }}}
    println!("paired colors checked={checked}, minimum contrast={worst:.2}, maximum album luminance={peak:.3}");
    assert!(checked>2700);
}

#[test]
fn music_island_progress_reference_capsule_at_120_percent() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (tag,cover,position,hover) in [
        ("warm",[247u8,135,37],0.76,false), ("olive",[177,175,124],0.83,true)
    ] {
        let mut h=player(410);
        h.app.set_taskbar_slot(None);
        h.app.update_taskbar_lane(None,1.);
        h.app.settings.taskbar=false;
        h.app.settings.dock=crate::model::Dock::Top;
        h.app.settings.island_shape=crate::model::IslandShape::Pill;
        h.app.settings.island_size_auto=false;
        h.app.settings.island_size=120;
        h.ctx.set_zoom_factor(h.app.settings.island_scale());
        h.app.settings.player.album_color=true;
        h.app.settings.player.progress_album_color=true;
        h.app.settings.player.controls=true;
        h.app.settings.player.progress=true;
        h.app.settings.player.bar_width=300;
        let [r,g,b]=cover;
        let mut art=(*sample_album()).clone();
        // A local test illustration and a representative cover hue only.
        for p in &mut art.pixels {
            let value=f32::from(p.r().max(p.b()))/255.;
            let k=0.28+0.84*value;
            let [rr,gg,bb]=[r,g,b].map(|v|(f32::from(v)*k).round().clamp(0.,255.) as u8);
            *p=egui::Color32::from_rgb(rr,gg,bb);
        }
        h.media.artwork=Some(Arc::new(art));
        h.media.duration=200.;
        h.media.position=h.media.duration*position;
        h.app.set_lyrics(&h.media.title,&h.media.artist,h.media.duration,
            crate::lyrics::parse_lrc("[02:30]晚风把夏天留在了这里\n[02:40]沿着海岸慢一点走\n[02:50]窗外的云悄悄飘散"));
        for _ in 0..90 {h.frame(vec![]);}
        let pointer=if hover {h.app.last_island.center()}else{egui::pos2(2.,2.)};
        h.hover(pointer,0.5);
        h.app.preview_meter(&[0.22,0.31,0.83,0.46,0.36,0.43,0.70,0.77,0.32,0.15]);
        h.frame(vec![]);
        assert!(!h.app.open);
        let bounds=h.app.last_island;
        let ppp=h.ctx.pixels_per_point();
        assert!((bounds.width()*ppp-384.).abs()<1.0 && (bounds.height()*ppp-36.).abs()<1.0,"{bounds:?}, scale={ppp}");
        let ink=h.app.music_progress_color();
        let rail=crate::fluid::ProgressTint::rail(ink,true,true);
        println!("{tag}: {bounds:?} {ink:?} {rail:?}");
        if let Some(dir)=std::env::var_os("ISLAND_PREVIEW_DIR") {
            let painter=h.music_preview.as_mut().unwrap();
            painter.w=(WIN_W*ppp).round() as usize;
            painter.h=(WIN_H*ppp).round() as usize;
            painter.buf.resize(painter.w*painter.h,[0.;4]);
            painter.buf.fill([0.96,0.96,0.97,1.0]);
            painter.draw(&h.ctx.tessellate(h.shapes.clone(),ppp),ppp);
            let mut rgba=Vec::new();
            painter.to_rgba8(&mut rgba);
            let img=image::RgbaImage::from_raw(painter.w as u32,painter.h as u32,rgba).unwrap();
            let x=(bounds.left()*ppp).round() as u32;
            let y=(bounds.top()*ppp).round() as u32;
            let crop=image::imageops::crop_imm(&img,x-14,y-6,412,50).to_image();
            let played=crop.get_pixel(120,33).0;
            let remaining=crop.get_pixel(if hover {279}else{348},33).0;
            let rgb=|color:[u8;4]| [color[0],color[1],color[2]].map(|v|f32::from(v)/255.);
            let ratio=crate::glass::contrast(rgb(played),rgb(remaining));
            println!("pixels {tag} {played:?} {remaining:?} ratio={ratio:.2}");
            crop.save(std::path::Path::new(&dir).join(format!("timeline-{tag}.png"))).unwrap();
            assert!(ratio>=4.5,"{tag} ratio={ratio}");
        }
    }
}

#[test]
fn music_island_taskbar_mini_cover_toggles_the_same_hold_and_survives_hover(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (width,pill,locked) in [(100,true,true),(395,false,false),(406,true,false)] {
        let mut h=player(width);
        h.app.settings.taskbar_pill=pill;
        h.app.settings.player.position_locked=locked;
        h.app.settings.expand_on_click=false;
        for _ in 0..60 {h.frame(vec![]);}
        let home=h.app.last_island;
        let mini=egui::pos2(home.left()+if pill{20.}else{15.},home.center().y);
        h.hover(mini,0.65);
        assert!(h.app.open && !h.app.hold_open);
        h.cmds.clear();
        h.click(mini);
        h.hover(egui::pos2(1.,1.),0.95);
        assert!(h.app.open && h.app.hold_open && !h.app.dragging_position(),"width {width}");
        assert!(!h.cmds.iter().any(|c|matches!(c,Cmd::Media(_)|Cmd::OpenMusicPlayer(_))));
        let art=cover_area(&h).center();
        h.click(art);
        assert!(!h.app.hold_open);
        h.hover(mini,0.35);
        h.click(mini);
        assert!(h.app.hold_open);
        h.click(mini);
        assert!(!h.app.hold_open);
    }
}

#[test]
fn music_island_taskbar_drag_keeps_pointer_offset_and_only_leaves_on_long_pull(){
    use crate::model::{Dock,Settings,TaskbarSpot};
    use crate::display_layout::Display;
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(800);
    let bounds=Bounds{left:0,top:0,right:1920,bottom:1200};
    h.app.displays=vec![Display{id:"one".into(),label:"Main".into(),bounds,work:Bounds{bottom:1140,..bounds},auto_bottom:0,primary:true,dpi:96,refresh_millihertz:60000}];
    h.app.settings.player.position_locked=false;
    h.app.settings.taskbar_spot=TaskbarSpot::Left;
    let frame=|h:&mut H,p:Option<Pos2>,button:Option<bool>|{
        let slot=taskbar_test_slot(15,920,false);
        h.app.set_taskbar_drop(Some(slot));
        h.app.set_taskbar_slot(h.app.settings.in_taskbar().then_some(slot));
        h.app.update_taskbar_lane(Some(bounds),1.);
        island_drag_frame(h,bounds,1.,p,button)
    };
    for _ in 0..45 {frame(&mut h,None,None);}
    let screen=frame(&mut h,None,None);
    let start=h.app.last_island.left_center()-screen.min.to_vec2()+egui::vec2(20.,0.);
    let dest=start+egui::vec2(318.,-50.);
    frame(&mut h,Some(start),Some(true));
    frame(&mut h,Some(start+egui::vec2(12.,0.)),None);
    for _ in 0..12 {frame(&mut h,Some(dest),None);}
    assert!(h.app.settings.in_taskbar() && h.app.dragging_position());
    let screen=frame(&mut h,Some(dest),Some(false));
    let parked=h.app.last_island.left_center()-screen.min.to_vec2()+egui::vec2(20.,0.);
    assert!((parked.x-dest.x).abs()<=2.,"grip {parked:?} wanted {dest:?}");
    let saved=Settings::load();
    assert!(saved.taskbar_spot.fraction().is_some() && saved.in_taskbar());
    assert!(!h.app.hold_open && !h.app.dragging_position());
    for _ in 0..32 {frame(&mut h,None,None);}
    frame(&mut h,Some(parked),Some(true));
    frame(&mut h,Some(parked-egui::vec2(0.,15.)),None);
    let above=parked-egui::vec2(0.,151.);
    for _ in 0..10 {frame(&mut h,Some(above),None);}
    frame(&mut h,Some(above),Some(false));
    assert!(!h.app.settings.in_taskbar() && h.app.floating());
    assert!(!Settings::load().in_taskbar());
    // Outside the taskbar, a deliberate stop just above it still docks at the bottom.
    for _ in 0..32 {frame(&mut h,None,None);}
    let s=frame(&mut h,None,None);
    let pickup=h.app.last_island.center()-s.min.to_vec2();
    frame(&mut h,Some(pickup),Some(true));
    let bottom=Pos2::new(pickup.x,1120.);
    for _ in 0..10 {frame(&mut h,Some(bottom),None);}
    frame(&mut h,Some(bottom),Some(false));
    assert!(!h.app.floating() && h.app.settings.dock==Dock::Bottom);
    assert_eq!(Settings::load().dock,Dock::Bottom);
}

#[test]
fn music_island_cover_toggle_reclaims_space_on_all_surfaces(){
    use crate::model::Dock;
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(400);
    let original=h.app.compact_lyric_rect.unwrap();
    h.app.settings.player.hide_cover=true;
    for _ in 0..22 {h.frame(vec![]);}
    assert!(h.app.compact_lyric_rect.unwrap().left()<original.left()-18.);
    preview(&mut h,"taskbar-cover-off.png");
    h.app.settings.expand_on_click=false;
    h.hover(h.app.last_island.center(),0.92);
    let panel=h.app.last_island;
    assert!(h.app.open && h.secondary_hit.is_some());
    let title=shape_text(&h,"晚风经过").unwrap();
    assert!(panel.contains_rect(title));
    assert!(shape_text(&h,"晚风把").unwrap().left()<panel.left()+26.);
    let id=("island-art-hold",&h.media.source,&h.media.title,&h.media.album);
    assert!(h.ctx.read_response(egui::Id::new(("card",true,id))).is_none());
    let both=panel.union(h.secondary_hit.unwrap());let bar=h.window().bottom()-48.;
    preview_rect(&mut h,"taskbar-both-off.png",both,Some(bar));
    h.cmds.clear();
    h.click(title.center());
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::OpenMusicPlayer(_))));
    h.app.settings.player.multiline=false;
    h.hover(panel.center(),0.6);
    preview(&mut h,"cover-off-single.png");
    h.app.show_lyrics=false;
    h.hover(panel.center(),0.6);
    preview(&mut h,"cover-off-no-lyrics.png");
    h.app.show_lyrics=true;
    h.app.settings.expand_on_click=true;
    h.app.settings.taskbar=false;
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    for (dock,file) in [(Dock::Left,"cover-off-side.png"),(Dock::Top,"cover-off-top.png")] {
        h.app.settings.dock=dock;
        h.hover(egui::pos2(1.,350.),1.4);
        assert!(!h.app.open && h.app.compact_lyric_rect.is_some());
        preview(&mut h,file);
    }
}

#[test]
fn music_island_unplug_rebinds_to_laptop_without_overwriting_the_external_display(){
    use crate::display_layout::{Display,selected};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let screen=|id:&str,primary:bool,bounds:Bounds,dpi:u32|Display{
        id:id.into(),label:id.into(),bounds,primary,work:Bounds{bottom:bounds.bottom-60,..bounds},
        auto_bottom:0,dpi,refresh_millihertz:60000};
    let laptop=screen("internal",true,Bounds{left:0,top:0,right:2560,bottom:1600},144);
    let external=screen("external",false,Bounds{left:-2560,top:-140,right:0,bottom:1300},96);
    h.app.settings.display_id=external.id.clone();
    h.app.settings.island_size_auto=true;
    h.app.settings.player.hide_cover=true;
    h.app.settings.save();
    for (screens,id) in [(vec![laptop.clone(),external.clone()],"external"),
                         (vec![laptop.clone()],"internal"),
                         (vec![laptop.clone(),external.clone()],"external")] {
        h.app.settings=crate::model::Settings::load();
        h.app.update_displays(screens,&h.ctx);
        let display=selected(&h.app.displays,h.app.island_display_id()).unwrap();
        assert_eq!(display.id,id);
        if id=="internal"{assert!(h.app.settings.island_size<=100 && display.bounds.left==0);}
        else{assert_eq!(h.app.settings.island_size,120);}
        assert!(h.app.settings.player.hide_cover);
        assert_eq!(h.app.settings.display_id,"external");
        h.app.settings.save();
    }
}

#[test]
fn taskbar_card_resizes_independently_at_both_ends_of_the_taskbar(){
    use crate::model::{Settings,TaskbarSpot};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let bounds=Bounds{left:0,top:0,right:1920,bottom:1200};
    for (dpi,right) in [(1.,false),(1.5,true)] {
        let mut h=player(700);
        h.app.settings.player.taskbar_card_scale=100;
        h.app.settings.player.position_locked=right;
        h.app.settings.taskbar_spot=if right{TaskbarSpot::Tray}else{TaskbarSpot::Left};
        expand(&mut h);
        h.app.hold_open=true;
        h.cmds.clear();
        h.app.settings.save();
        let frame=|h:&mut H,p:Option<Pos2>,button:Option<bool>|{
            let slot=if right{taskbar_test_slot(956,1880,true)}else{taskbar_test_slot(15,920,false)};
            h.app.set_taskbar_slot(Some(slot));
            h.app.update_taskbar_lane(Some(bounds),dpi);
            let screen=island_drag_frame(h,bounds,dpi,p,button);
            let resident=h.secondary_hit.expect("resident capsule").translate(-screen.min.to_vec2());
            (h.app.last_island.translate(-screen.min.to_vec2()),resident)
        };
        for _ in 0..6 {frame(&mut h,None,None);}
        let (mut panel,initial)=frame(&mut h,None,None);
        assert!((panel.width()-512.).abs()<1.);
        let point=|r:Rect|if right{r.left_top()+egui::vec2(12.,12.)}else{r.right_top()+egui::vec2(-12.,12.)};
        for (dy,target) in [(-93.,150),(-230.,200),(350.,80)] {
            let start=point(panel);
            frame(&mut h,Some(start),None);
            assert!(matches!(h.cursor_icon,egui::CursorIcon::ResizeNwSe|egui::CursorIcon::ResizeNeSw));
            let old=h.app.settings.player.taskbar_card_scale;
            frame(&mut h,Some(start),Some(true));
            let end=start+egui::vec2(0.,dy);
            for _ in 0..4 {frame(&mut h,Some(end),None);}
            assert_eq!(Settings::load().player.taskbar_card_scale,old,"no write during drag");
            frame(&mut h,Some(end),Some(false));
            let (next,resident)=frame(&mut h,Some(end),None);
            let (still,_)=frame(&mut h,None,None);
            assert!(still.left()>=0. && still.right()<=1920./dpi && still.top()>0.,"{still:?}");
            assert!((next.width()-still.width()).abs()<0.05);
            assert!((next.width()/next.height()-512./186.).abs()<0.01);
            assert!((next.width()-512.*target as f32/100.).abs()<1.,"{next:?} {target}");
            assert!((next.bottom()-panel.bottom()).abs()<1.);
            assert!(resident.min.distance(initial.min)*dpi<1.1 && resident.max.distance(initial.max)*dpi<1.1,
                "resident moved from {initial:?} to {resident:?}");
            if dpi==1. && target==150 && h.music_preview.is_some() {
                let w=(h.app.requested_horizontal_width()/64.).ceil()*64.;
                let canvas=h.app.canvas(w);
                let raster=h.music_preview.as_mut().unwrap();
                raster.w=canvas.width.ceil() as usize;
                raster.h=canvas.height.ceil() as usize;
                raster.buf.resize(raster.w*raster.h,[0.;4]);
                let combined=h.app.last_island.union(h.secondary_hit.unwrap());
                preview_rect(&mut h,"taskbar-150.png",combined,Some(canvas.height-48.));
            }
            assert_eq!(Settings::load().player.taskbar_card_scale,target);
            assert!(!h.app.dragging_position() && h.app.hold_open && h.cmds.is_empty());
            panel=next;
        }
    }
}

#[test]
fn taskbar_card_shrinks_with_all_click_targets_and_keeps_capsule_unscaled(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    let home=h.app.last_island;
    h.app.settings.player.taskbar_card_scale=80;
    expand(&mut h);
    let panel=h.app.last_island;
    assert_eq!(h.secondary_hit,Some(home));
    assert!((panel.width()-409.6).abs()<0.1);
    assert!((cover_area(&h).width()-148.8).abs()<0.1);
    let bar=h.window().bottom()-48.;
    preview_rect(&mut h,"taskbar-80.png",panel.union(home),Some(bar));
    h.cmds.clear();
    let skip=shape_text(&h,"远处的船").unwrap().center();
    h.click(skip);
    assert!(h.cmds.iter().any(|c|matches!(c,Cmd::Media(Transport::Seek(_)))));
    h.app.settings.taskbar=false;
    h.app.set_taskbar_slot(None);
    h.app.update_taskbar_lane(None,1.);
    h.app.hold_open=true;
    for _ in 0..64 {h.frame(vec![]);}
    assert!((h.app.last_island.width()-512.).abs()<0.5);
}

#[test]
fn taskbar_card_escape_during_edge_drag_restores_the_previous_size() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=player(410);
    h.app.settings.player.taskbar_card_scale=100;
    h.app.settings.player.position_locked=false;
    expand(&mut h);
    h.app.hold_open=true;
    h.cmds.clear();
    h.app.settings.save();
    let panel=h.app.last_island;
    let start=panel.center_top()+egui::vec2(0.,3.);
    h.hover(start,0.10);
    assert_eq!(h.cursor_icon,egui::CursorIcon::ResizeVertical);
    let button=|pos,pressed|egui::Event::PointerButton {
        pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()
    };
    h.frame(vec![button(start,true)]);
    let end=start+egui::vec2(0.,28.);
    h.cursor=Some(end);
    h.frame(vec![egui::Event::PointerMoved(end)]);
    // last_island is the input hit-test area from the previous paint.
    h.frame(vec![]);
    assert!(h.app.last_island.width()<panel.width()-40. && h.app.needs_drag_input(),
        "edge drag {panel:?} -> {:?}, active={}", h.app.last_island,h.app.needs_drag_input());
    h.frame(vec![egui::Event::Key { key:egui::Key::Escape,physical_key:None,pressed:true,
        repeat:false,modifiers:Default::default() }]);
    h.frame(vec![button(end,false)]);
    assert!(!h.app.needs_drag_input() && !h.app.full_player_open());
    assert!((h.app.last_island.width()-panel.width()).abs()<1.);
    assert_eq!(crate::model::Settings::load().player.taskbar_card_scale,100);
    assert!(h.cmds.is_empty());
}
