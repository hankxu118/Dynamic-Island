//! Desktop lyric card. One- and three-line modes share the same sleeve and bottom row.
use super::*;
pub(super) const WIDTH:f32=512.0;
pub(super) const HEIGHT:f32=186.0;


// The 8 point inset keeps the 16 point album corners concentric with the 24 point shell.
const INSET:f32=8.0;
const EDGE:f32=HEIGHT-2.0*INSET;
const RADIUS:f32=16.0;

/// One reusable alpha ramp. Both the photo and its scrim use precisely the same
/// rounded rectangle, including when an edge transition is scaling the panel.
fn sleeve_scrim(ctx:&egui::Context)->egui::TextureHandle {
    let id=egui::Id::new("island-sleeve-scrim");
    if let Some(tex)=ctx.data(|d|d.get_temp::<egui::TextureHandle>(id)){return tex;}
    let mut image=egui::ColorImage::new([1,EDGE as usize],Color32::TRANSPARENT);
    for (i,px) in image.pixels.iter_mut().enumerate() {
        let y=INSET+i as f32+0.5;
        let a=if y<=98.0 {0.0}
            else if y<=128.0 {0.55*(y-98.0)/30.0}
            else if y<=150.0 {0.55+0.15*(y-128.0)/22.0}
            else {0.70+0.10*(y-150.0)/28.0};
        *px=Color32::from_black_alpha((a*255.0).round() as u8);
    }
    let tex=ctx.load_texture("sleeve-scrim",image,egui::TextureOptions::LINEAR);
    ctx.data_mut(|d|d.insert_temp(id,tex.clone()));
    tex
}

impl App {
    fn sleeve(&mut self,c:&Card,cmds:&mut Vec<Cmd>) {
        let ctx=c.ui.ctx();
        let mark=paint::chrome_mark(c);
        let corners=egui::CornerRadius::same((RADIUS*c.s).round() as u8);
        let square=c.rect(INSET,INSET,EDGE,EDGE);
        let title=c.fit(&crate::rtl_text::display(&self.media.title),15.0,W::Semibold,146.0);
        let artist=c.fit(&crate::rtl_text::display(&self.media.artist),12.0,W::Regular,146.0);
        let tw=c.text_w(&title,15.0,W::Semibold).min(146.0);
        let title_y=if artist.is_empty(){155.0}else{138.0};
        if let Some((image,texture))=&self.music_artwork {
            // A drag changes the drawn rectangle every frame. Reuse one
            // high-resolution sample until release instead of filtering at every step.
            let points=if self.card_resize.is_some(){EDGE*2.}else{EDGE*c.s};
            let (texture,uv)=cover_texture::sized(ctx,image,texture,points,true);
            c.painter.add(egui::epaint::RectShape::filled(square,corners,Color32::WHITE).with_texture(texture,uv));
        } else {
            c.painter.rect_filled(square,corners,Color32::from_rgb(41,42,64));
            paint::note(c,93.0,75.0,61.0,Color32::from_white_alpha(184));
        }
        c.painter.add(egui::epaint::RectShape::filled(square,corners,Color32::WHITE)
            .with_texture(sleeve_scrim(ctx).id(),Rect::from_min_max(Pos2::ZERO,Pos2::new(1.0,1.0))));
        c.centered_text(20.0,title_y,&title,15.0,W::Semibold,Color32::WHITE,H::Left);
        if !artist.is_empty(){c.centered_text(20.0,158.0,&artist,12.0,W::Regular,Color32::from_white_alpha(217),H::Left);}
        let title_box=self.track_title_enabled(c,tw).then(||c.rect(15.,title_y-14.,tw+10.,28.));
        self.cover_hold(c,0.0,0.0,HEIGHT,title_box);
        self.player_title_hit(c,20.0,title_y,tw,cmds);
        crate::skin_paint::tone_since(ctx,c.painter.layer_id(),mark,|color,_|color);
    }

    fn waveform(&self,c:&Card,left:f32,fraction:f32) {
        if fraction<=0.001 {return;}
        let c=c.faded(fraction).clipped(left-1.,0.,1.+92.*fraction,44.);
        // Fixed bars mirror around the same horizontal axis, even during attacks.
        let lively=self.media.playing && motion::enabled(c.ui.ctx());
        for i in 0..23 {
            let f=i as f32;
            let fade=(1.0-((f-11.0)/13.0).abs()).max(0.18);
            let amplitude=if lively {self.music_signal.bar(i,23)}else{0.};
            let h=2.0+12.0*amplitude;
            c.fill(left+f*4.0,(if self.settings.player.hide_cover{28.}else{33.5})-h*0.5,1.7,h,0.85,Color32::from_white_alpha((85.0+130.0*fade) as u8));
        }
    }

    // Both modes share the same sleeve, wave, timeline and controls. Keep all
    // three rows strictly inside the gap between the waveform and the scrubber.
    // True when transport is between lines and the lyric area is available
    // for the meter. Manual scrolling keeps the original rows and hit targets.
    fn context_lines(&mut self,c:&Card,left:f32,length:f32,active:Option<usize>,sync:bool,cmds:&mut Vec<Cmd>)->bool {
        let Some(lyrics)=self.ly.lyrics.as_ref() else{return false;};
        let ctx=c.ui.ctx();
        let zone=c.clipped(left-1.,42.,length+2.,67.);
        let key=egui::Id::new((&self.ly.key,&self.media.album,self.media.song_id,lyrics.lines.len(),sync));
        // Store one position per view. The track key invalidates a manual scroll on song change.
        let id=egui::Id::new("island-context-index");
        let slide=egui::Id::new("island-context-scroll");
        let limit=lyrics.lines.len().saturating_sub(1);
        let mut anchor=ctx.data(|m|m.get_temp::<(egui::Id,(usize,f64,f32))>(id))
            .filter(|(song,_)|*song==key).map(|(_,position)|position).unwrap_or((1.min(limit),0.,0.));
        let wheel=ctx.input(|input|if c.live && input.pointer.hover_pos().is_some_and(|p|zone.painter.clip_rect().contains(p)){
            input.raw_scroll_delta.y
        }else{0.});
        let mut manual=!sync || self.t<anchor.1;
        if !manual {anchor.0=active.unwrap_or_else(||lyrics.index_at(self.lyric_position()).unwrap_or(0));}
        if wheel.abs()>0.1 {
            // Fractional precision-touchpad deltas must not advance a whole
            // line each. Carry the remainder only within one wheel gesture.
            if self.t>anchor.1-2.36 {anchor.2=0.;}
            anchor.2+=(-wheel/24.).clamp(-6.,6.);
            let steps=anchor.2.round();
            anchor.2-=steps;
            anchor.0=anchor.0.saturating_add_signed(steps as isize).min(limit);
            anchor.1=self.t+2.6;
            manual=true;
        }
        ctx.data_mut(|m|m.insert_temp(id,(key,anchor)));
        if sync && active.is_none() && !manual {
            ctx.data_mut(|m|m.remove::<motion::Scroll>(slide));
            return true;
        }
        let target=anchor.0.min(limit);
        let mut glide=ctx.data(|m|m.get_temp::<motion::Scroll>(slide))
            .unwrap_or_else(||motion::Scroll::new(key.value(),target as f32,self.t));
        let len=lyrics.line_end(target,self.media.duration as f32)-lyrics.lines[target].t;
        if glide.update(key.value(),target as f32,self.t,motion::enabled(ctx) && (manual || self.media.playing && self.music_seek_ui.is_none()),manual,len){
            transition_frame(ctx,self.t);
        }
        ctx.data_mut(|m|m.insert_temp(slide,glide));
        let center=glide.center(self.t);
        let mut seek=None;
        for index in (center.floor() as usize).saturating_sub(1)..=(center.ceil() as usize+1).min(limit) {
            let line=&lyrics.lines[index];
            let distance=index as f32-center;
            let d=distance.abs();
            if d>=1.65 || line.text.trim().is_empty() || (sync && line.interlude()){continue;}
            let y=76.+distance*22.;
            let focus=(1.-d).clamp(0.,1.);
            // Bounded half-point sizes keep successive line transitions from
            // churning the glyph atlas. Only the active row gets a sweep.
            let size=(25.0+15.0*focus).round()*0.5;
            let fade=1.-smoothstep(1.,1.56,d);
            let mut hover=false;
            if c.live && sync && self.media.duration>0. && d<=1.20 {
                let hit=zone.hit(left,y-10.6,length,21.2,("neighbour-lyric",&self.media.source,key,index,line.t.to_bits())).on_hover_cursor(egui::CursorIcon::PointingHand);
                hover=hit.hovered();
                if hit.clicked() || self.touch_tap.is_some_and(|p|hit.interact_rect.contains(p)) {
                    seek=Some(line.t);
                }
            }
            if active==Some(index) && focus>0.01 {
                self.sung_text(&zone.faded(0.60+0.40*focus),index,left,y,length,size,true);
            } else {
                let w=self.lyric_weight();
                let text=zone.fit(&crate::rtl_text::display(&line.text),size,w,length);
                let base=self.lyric_rest_opacity(true);
                let ink=if hover{0.89}else{base+(1.-base)*focus};
                zone.faded(fade).centered_text(left,y,&text,size,w,Color32::from_white_alpha((ink*255.) as u8),H::Left);
            }
        }
        if let Some(at)=seek {
            ctx.data_mut(|m|m.remove::<(egui::Id,(usize,f64))>(id));
            self.seek_lyric(at,cmds);
        }
        false
    }

    pub(super) fn single_panel(&mut self,c:&Card,cmds:&mut Vec<Cmd>){
        let hidden=self.settings.player.hide_cover;
        let left=if hidden {20.} else {202.};
        let length=WIDTH-left-if hidden {20.}else{16.};
        let meter=self.meter_fraction(c);
        // Move the entire lyric canvas, including its hit targets, together.
        let lyric_card=c.shifted(0.,if hidden {0.}else{-10.*(1.-meter)});
        let gap=self.panel_words(&lyric_card,left,length,cmds);
        if hidden {
            // Retain the player shortcut even with the album tucked away.
            let title_x=if gap {left}else{left+108.*meter};
            let title=c.fit(&crate::rtl_text::display(&self.media.title),13.,W::Semibold,330.-title_x);
            let tw=c.text_w(&title,13.,W::Semibold);
            c.centered_text(title_x,28.,&title,13.,W::Semibold,theme::WHITE,H::Left);
            self.player_title_hit(c,title_x,28.,tw,cmds);
            if !self.media.artist.is_empty(){
                let artist=c.fit(&crate::rtl_text::display(&self.media.artist),12.,W::Regular,(WIDTH-title_x-40.-tw).max(8.));
                c.centered_text(title_x+12.+tw,28.,&artist,12.,W::Regular,theme::GRAY,H::Left);
            }
        } else {self.sleeve(c,cmds);}
        if gap {
            let width=(length*0.68).min(200.);
            self.interlude_meter(c,left+(length-width)*0.5,if hidden{76.}else{65.},width,42.,meter);
        }else{
            self.waveform(c,left,meter);
        }
        self.panel_transport(c,left,length,hidden,cmds);
    }

    fn panel_words(&mut self,c:&Card,left:f32,length:f32,cmds:&mut Vec<Cmd>)->bool {
        let lyrics=self.ly.lyrics.as_ref().filter(|l|!l.lines.is_empty() && lyric_key_matches(&self.ly.key,&self.media));
        let sync=lyrics.is_some_and(|l|l.synced) && !self.music_lyrics_limited();
        let active=lyrics.filter(|_|sync).and_then(|l|l.index_at(self.lyric_position())
            .and_then(|i|l.lines.get(i).filter(|line|!line.interlude()).map(|line|(i,line.t))));
        if self.settings.player.multiline && lyrics.is_some() {
            motion::clear_single(c.ui.ctx());
            return self.context_lines(c,left,length,active.map(|(i,_)|i),sync,cmds);
        }else if let Some((index,at))=active {
            self.moving_caption(c,left,76.0,length,false,Some(index));
            if self.media.duration>0.0 && c.live {
                let row=c.hit(left,56.0,length,40.0,("sung-line",&self.media.source,&self.ly.key,&self.media.album,self.media.song_id,index,at.to_bits())).on_hover_cursor(egui::CursorIcon::PointingHand);
                if row.clicked() || self.touch_tap.is_some_and(|p|row.interact_rect.contains(p)){self.seek_lyric(at,cmds);}
            }
        }else{
            motion::clear_single(c.ui.ctx());
            let center=left+length*0.5;
            let label=if self.ly.loading {crate::tr!("正在查找歌词…","Finding lyrics…")}
                else if sync {return true;}
                else if lyrics.is_some() {crate::tr!("查看完整歌词","Show full lyrics")}
                else {crate::tr!("暂无歌词","No lyrics")};
            c.centered_text(left,87.0,label,17.0,W::Semibold,Color32::from_white_alpha(198),H::Left);
            if lyrics.is_some() && !sync {
                if c.hit(left,66.0,length,43.0,"show-plain").on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                    self.settings.player.multiline=true;
                    self.settings.save();
                }
            }else if !self.ly.loading && !sync {
                let retry=c.hit(center+45.0,74.0,94.0,26.0,"lyrics-retry").on_hover_cursor(egui::CursorIcon::PointingHand);
                c.fill(center+45.0,74.0,94.0,26.0,13.0,Color32::from_white_alpha(if retry.hovered(){46}else{25}));
                c.centered_text(center+92.0,87.0,crate::tr!("重新查找","Retry"),12.0,W::Semibold,Color32::WHITE,H::Center);
                if retry.clicked(){self.ly.key.clear();self.ly.manual_retry=true;}
            }
        }
        false
    }

    fn panel_transport(&mut self,c:&Card,left:f32,length:f32,hidden:bool,cmds:&mut Vec<Cmd>) {
        let seconds=self.island_scrubber(c,left,120.0,length,false,cmds);
        let duration=if self.media.duration>0.0{crate::pages::mmss(self.media.duration)}else{"--:--".into()};
        self.island_controls(c,if hidden {WIDTH*0.5}else{352.0},154.0,false,true,cmds);
        let time=crate::pages::mmss(seconds);
        let crowded=!hidden && self.mode_menu.both_controls(&self.media.modes);
        let label=if crowded{time}else{format!("{} / {}",time,duration)};
        let size=if label.len()>14 {9.0}else{11.5};
        let max_width=if hidden {132.}else if crowded{48.}else{78.};
        let size=size*(max_width/c.text_w(&label,size,W::Regular).max(1.)).min(1.);
        let center=if hidden {left+48.}else if crowded{218.}else{231.};
        c.centered_text(center,154.0,&label,size,W::Regular,Color32::from_white_alpha(202),H::Center);
        self.island_volume(c,cmds);
    }
}
