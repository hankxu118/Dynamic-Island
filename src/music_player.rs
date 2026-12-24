//! Native music view. One snapshot drives the capsule, the panel and lyric seeking.
use super::*;
#[path="island_lyric_motion.rs"] mod motion;
#[path="lyric_performance.rs"] mod performance;
#[path="single_lyric_panel.rs"] mod single;
#[path="cover_texture.rs"] pub(super) mod cover_texture;
#[path="side_music_capsule.rs"] mod side_music;
pub(super) const SINGLE_W:f32=single::WIDTH;
pub(super) const SINGLE_H:f32=single::HEIGHT;

fn transition_frame(ctx:&egui::Context,now:f64) {
    ctx.data_mut(|m|m.insert_temp(egui::Id::new("music-text-transition"),now));
}

pub(super) fn transitioning(ctx:&egui::Context,now:f64)->bool {
    ctx.data(|m|m.get_temp::<f64>(egui::Id::new("music-text-transition")))==Some(now)
}

/// A small, optically centred transport glyph. The corners are rounded in
/// local coordinates so the compact and expanded icons stay in proportion.
fn island_wedge(c:&Card,x:f32,y:f32,width:f32,height:f32,ink:Color32) {
    let points=[
        (-0.50,-0.36),(-0.48,-0.46),(-0.40,-0.50),(-0.30,-0.475),
        ( 0.43,-0.10),( 0.50,-0.05),( 0.51, 0.00),( 0.50, 0.05),
        ( 0.43, 0.10),(-0.30, 0.475),(-0.40, 0.50),(-0.48, 0.46),(-0.50,0.36)
    ];
    let mut shape=points.map(|(dx,dy)|(x+dx*width,y+dy*height));
    if width<0.0 {shape.reverse();}
    c.poly(&shape,ink);
}

fn island_transport(c:&Card,x:f32,y:f32,direction:i32,playing:f32,compact:bool) {
    let size=if compact {11.5}else{13.5};
    let ink=if !compact && direction==0 {Color32::from_rgb(17,18,20)}else{theme::WHITE};
    if direction!=0 {
        let step=if compact {6.2}else{7.7};
        for dx in [-0.5,0.5] {
            island_wedge(c,x+dx*step,y,step*1.04*direction as f32,step*1.32,ink);
        }
    } else if playing>=0.999 {
        for dx in [-0.29,0.29] {
            c.fill(x+(dx-0.15)*size,y-0.5*size,0.30*size,size,0.085*size,ink);
        }
    } else if playing<=0.001 {
        island_wedge(c,x+0.07*size,y,size*0.90,size,ink);
    } else {
        paint::play_pause(c,x,y,size,playing,ink);
    }
}

impl App {
    pub(super) fn music_rounded_surface(&self,p:&egui::Painter,rect:Rect,radius:f32)->egui::layers::ShapeIdx {
        let ctx=p.ctx();
        let hover=ctx.input(|i|i.pointer.hover_pos().is_some_and(|point|rect.contains(point))) && !self.open;
        let t=ctx.animate_bool_with_time(egui::Id::new("floating-island-rollover"),hover,if motion::enabled(ctx){0.16}else{0.0});
        let fill=self.glass_fill();
        let tint=self.music_surface_color();
        let color=|pos:Pos2| {
            if self.settings.player.album_color {
                let x=(pos.x-rect.left())/rect.width().max(1.);
                let y=(pos.y-rect.top())/rect.height().max(1.);
                paint::mix(self.sleeve_ground(tint,x,y),Color32::WHITE,0.04*t)
            } else if self.effective_skin()==model::Skin::Cream {
                paint::mix(fill,Color32::BLACK,0.03*t)
            } else {paint::mix(fill,Color32::WHITE,0.04*t)}
        };
        // Reuse egui's rounded geometry. Preserve coverage on *all* four edges
        // by multiplying the actual fill, including its premultiplied RGB.
        let shape=egui::epaint::ClippedShape{clip_rect:p.clip_rect(),shape:egui::Shape::rect_filled(rect,radius,Color32::WHITE)};
        for prim in ctx.tessellate(vec![shape],ctx.pixels_per_point()){
            if let egui::epaint::Primitive::Mesh(mut mesh)=prim.primitive {
                for v in &mut mesh.vertices {v.color=paint::alpha(color(v.pos),v.color.a() as f32/255.);}
                return p.add(egui::Shape::mesh(mesh));
            }
        }
        p.rect_filled(rect,radius,color(rect.center()))
    }

    // Carry the cover hue into the expanded desktop card, reducing it beneath the lyrics.
    pub(super) fn sleeve_ground(&self,base:Color32,x:f32,y:f32)->Color32 {
        if !self.open || !self.show_lyrics || !self.media.is_music() || !self.settings.player.album_color {
            return base;
        }
        let strength=0.09+0.22*(1.-x.clamp(0.,1.))+0.035*(1.-y.clamp(0.,1.));
        paint::mix(Color32::from_rgb(28,28,30),self.fluid.tint_color(0.07),strength)
    }

    // Tint the shell only. Clamp both brightness and chroma for bright covers.
    pub(super) fn music_surface_color(&self)->Color32 {
        if self.music_clock() && !self.open {return Color32::BLACK;}
        let neutral=Color32::from_rgb(14,15,17);
        if self.music_artwork.is_none(){return neutral;}
        let [r,g,b,_]=self.fluid.tint_color(0.07).to_array();
        let hi=r.max(g).max(b) as f32;
        let lo=r.min(g).min(b) as f32;
        if hi-lo < 6. {return Color32::from_rgb(24,25,29);}
        let level=32.+hi*0.05;
        let v=|c:u8|(level*(1.-0.35*(hi-c as f32)/(hi-lo))).round() as u8;
        Color32::from_rgb(v(r),v(g),v(b))
    }

    fn island_meter(&self,c:&Card,x:f32,y:f32,scale:f32) {
        let live=self.media.playing && motion::enabled(c.ui.ctx());
        for (i,peak) in [7.,12.,9.,14.,7.].into_iter().enumerate(){
            let f=i as f32;
            let phase=self.t as f32*(4.5+f*0.4)+f*1.9;
            let h=if !self.media.playing {2.2}else if !live{peak}else{3.+(peak-3.)*(0.5+0.5*phase.sin())};
            c.fill(x+((f-2.)*4.4-1.1)*scale,y-h*0.5*scale,2.2*scale,h*scale,1.1*scale,
                if self.media.playing{Color32::from_rgb(92,207,196)}else{Color32::from_white_alpha(158)});
        }
    }

    fn island_cover(&self, c:&Card, x:f32, y:f32, size:f32) {
        let radius=(size*0.18).round().clamp(3.0,12.0);
        if let Some((image,texture))=&self.music_artwork {
            let (texture,uv)=cover_texture::sized(c.ui.ctx(),image,texture,size*c.s,false);
            c.painter.add(egui::epaint::RectShape::filled(c.rect(x,y,size,size),radius*c.s,Color32::WHITE)
                .with_texture(texture,uv));
        } else {
            c.fill(x,y,size,size,radius,Color32::from_white_alpha(27));
            paint::note(c,x+size*0.5,y+size*0.5,size*0.53,theme::WHITE);
        }
    }

    fn island_seek(&mut self, seconds:f64, cmds:&mut Vec<Cmd>) {
        if !seconds.is_finite() || self.media.duration<=0.0 {return;}
        let seconds=seconds.clamp(0.0,self.media.duration);
        self.music_seek_ui=Some((seconds,self.media.title.clone()));
        self.music_seek_quiet_until=self.t+2.5;
        self.music_restart_at=None;
        cmds.push(Cmd::Media(Transport::Seek(seconds)));
    }

    fn island_scrubber(&mut self,c:&Card,x:f32,y:f32,w:f32,compact:bool,cmds:&mut Vec<Cmd>)->f64 {
        let duration=self.media.duration;
        let mut pos=self.music_seek_ui.as_ref().map_or(self.media.position, |(p,_)| *p);
        let mut hover=0.0;
        let mut preview=None;
        if duration.is_finite() && duration>0.0 && w>2.0 {
            let h=if compact {9.0}else{20.0};
            let id=if compact {"capsule-seek"}else{"m-seek"};
            let r=c.hit_drag(x,y-h*0.5,w,h,id).on_hover_cursor(egui::CursorIcon::PointingHand);
            if c.live && compact {self.lyric_control_rects.push((self.dock(),r.interact_rect));}
            hover=c.hover_t(&r).0;
            // Desktop preview never changes the player position, lyric clock or
            // the compact capsule. Only a committed click/drag issues a seek.
            if c.live && !compact && r.hovered() && !r.is_pointer_button_down_on() && !r.clicked() && !r.drag_stopped() {
                if let Some(pointer)=r.hover_pos() {
                    preview=Some(((c.to_local(pointer).x-x)/w).clamp(0.0,1.0));
                }
            }
            if r.is_pointer_button_down_on() || r.clicked() || r.drag_stopped() {
                if let Some(pointer)=r.interact_pointer_pos() {
                    pos=(((c.to_local(pointer).x-x)/w).clamp(0.0,1.0) as f64)*duration;
                    if r.clicked() || r.drag_stopped() {self.island_seek(pos,cmds);}
                }
            }
        }
        let progress=if duration>0.0 {(pos/duration).clamp(0.0,1.0) as f32}else{0.0};
        let desktop=!compact && self.show_lyrics;
        let track=if compact {2.0+hover}else if desktop {3.0+2.0*hover}else{4.0+2.0*hover};
        let ink=if !desktop {Color32::from_rgb(92,207,196)}
            else if self.settings.player.album_color {self.fluid.tint_color(0.77)}else{theme::WHITE};
        c.fill(x,y-track*0.5,w,track,track*0.5,Color32::from_white_alpha(58));
        if progress>0.0 {c.fill(x,y-track*0.5,w*progress,track,track*0.5,ink);}
        if let Some(fraction)=preview {
            let delta=(fraction-progress).abs();
            if delta*w>1.0 {
                c.fill(x+progress.min(fraction)*w,y-track*0.5,w*delta,track,track*0.5,Color32::from_white_alpha(74));
            }
            c.circle(x+w*fraction,y,if desktop{3.5+hover}else{4.5+1.5*hover},theme::WHITE);
            // Discard sub-millisecond error from local-to-screen roundtrips.
            return (duration*fraction as f64*1000.0).round()/1000.0;
        }
        if hover>0.01 {c.circle(x+w*progress,y,(if compact{3.0}else{4.5})*hover,ink);}
        pos
    }

    fn island_controls(&mut self,c:&Card,cx:f32,y:f32,compact:bool,full:bool,cmds:&mut Vec<Cmd>) {
        let playing=c.ui.ctx().animate_bool_with_time(egui::Id::new("np-playing"),self.media.playing,
            if motion::enabled(c.ui.ctx()){0.18}else{0.0});
        let desktop=!compact && self.show_lyrics;
        let gap=if compact && self.taskbar_lane.is_some(){28.0}else if compact {25.0}else if desktop{36.0}else{40.0};
        let hit_size=if compact && self.taskbar_lane.is_some(){28.0}else if compact {24.0}else{36.0};
        for (i,action,id,label) in [
            (-1,Transport::Prev,"prev",crate::tr!("上一首","Previous")),
            (0,Transport::Toggle,"play",if self.media.playing {crate::tr!("暂停","Pause")}else{crate::tr!("播放","Play")}),
            (1,Transport::Next,"next",crate::tr!("下一首","Next")),
        ] {
            if !full && i!=0 {continue;}
            let x=cx+i as f32*gap;
            let width=if !compact && !desktop && i==0 {44.0}else{hit_size};
            let hit=c.hit(x-width*0.5,y-hit_size*0.5,width,hit_size,("island-control",compact,id))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if compact && c.live {self.lyric_control_rects.push((self.dock(),hit.interact_rect));}
            let (hover,press)=if motion::enabled(c.ui.ctx()){c.hover_t(&hit)}
                else{(u8::from(hit.hovered()) as f32,0.0)};
            let dc=c.scaled(x,y,1.0-0.085*press);
            let primary=!compact && i==0;
            if primary && desktop {
                dc.circle(x,y,15.5,Color32::from_white_alpha((24.+25.*hover) as u8));
            }else if primary {
                dc.fill(x-22.,y-14.,44.,28.,14.,Color32::from_gray((242.+13.*hover) as u8));
            }else if hover>0.0 {
                dc.circle(x,y,hit_size*0.43,Color32::from_white_alpha((hover*26.) as u8));
            }
            island_transport(&dc,x,y,i,playing,compact || desktop);
            hit.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,label));
            if hit.on_hover_text(label).clicked() {
                if i!=0 {self.music_restart_at=Some(self.t);self.music_seek_ui=None;}
                cmds.push(Cmd::Media(action));
            }
        }
    }

    pub(super) fn music_taskbar_resident(&mut self,ui:&egui::Ui,rect:Rect,env:&Env,cmds:&mut Vec<Cmd>){
        let c=Card::new(ui,rect.min,rect);
        let embedded=!self.settings.taskbar_pill;
        if embedded {
            c.painter.rect_filled(rect,5.0,Color32::from_black_alpha(3));
            if env.cursor.is_some_and(|point|rect.contains(point)) {
                c.painter.rect_filled(rect,5.0,Color32::from_white_alpha(14));
            }
        } else {
            self.music_rounded_surface(&c.painter,rect,self.music_closed_radius(rect.height()));
        }
        let ctx=ui.ctx();
        let layer=c.painter.layer_id();
        let start=crate::skin_paint::shape_count(ctx,layer);
        self.music_capsule(&c,rect,0.,env,cmds);
        let palette=if embedded {
            Some(if self.taskbar_slot.is_some_and(|slot|slot.light){crate::skin_paint::TASKBAR_LIGHT}else{crate::skin_paint::GLASS_DARK})
        }else{self.skin_palette()};
        if let Some(palette)=palette {
            let end=crate::skin_paint::shape_count(ctx,layer);
            crate::skin_paint::recolor_layer(ctx,layer,&[(start,end)],&palette);
        }
    }

    pub(super) fn music_capsule(&mut self,base:&Card,panel:Rect,p:f32,env:&Env,cmds:&mut Vec<Cmd>) {
        let fade=1.0-smoothstep(0.0,0.30,p);
        if fade<0.004 {return;}
        let c=base.shifted(panel.left()-base.origin.x,panel.top()-base.origin.y).faded(fade);
        let c=if self.open && self.taskbar_lane.is_none() || fade<0.9 {c.ghost()} else {c};
        let w=panel.width();
        let cy=panel.height()*0.5;
        let inside=env.cursor.is_some_and(|pos|panel.contains(pos));
        if c.live && inside {c.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
        if self.music_clock() {
            // The shell supplies local HH:mm:ss. Keep the colon steady and the
            // outer bounds fixed even as the hour changes from 11 to 12.
            if let Some(time)=env.clock.get(..5) {
                let size=(13.0*((w-6.)/39.).min(panel.height()/22.).min(1.)).max(1.);
                c.centered_text(w*0.5,cy,time,size,W::Semibold,theme::WHITE,H::Center);
            }
            return;
        }
        if self.side(){self.side_music_capsule(&c,w,panel.height());return;}
        if self.taskbar_lane.is_some() && !self.media.title.is_empty() && w>=54.0 {
            self.taskbar_music(&c,w,cy,inside,cmds);return;
        }
        if w<56.0 {
            if w>=24.0 {self.island_cover(&c,w*0.5-10.0,cy-10.0,20.0);}
            return;
        }
        let layout=if self.rounded_music_capsule(){[10.,20.,38.,22.]}else{[5.,21.,34.,19.]};
        self.horizontal_caption(&c,cy,w,inside,layout,cmds);
    }

    fn horizontal_caption(&mut self,c:&Card,cy:f32,w:f32,inside:bool,[inset,size,x,meter]:[f32;4],cmds:&mut Vec<Cmd>){
        self.island_cover(c,inset,cy-size*0.5,size);
        let full=w>=175.0;
        let controls=self.settings.player.controls && w>=90.0 && (inside || !self.media.playing);
        let show_all=full && inside;
        // Keep a stable seek track while dragging across the bottom of the capsule.
        let end=if controls && show_all {w-84.0}else if w>=90.0 {w-meter-17.0}else{w-8.0};
        let width=(end-x).max(0.0);
        let progress=self.settings.player.progress && self.media.duration>0.0 && width>=45.0;
        self.moving_caption(c,x,cy,width,progress,None);
        if progress {self.island_scrubber(c,x,cy+8.0,width,true,cmds);}
        if controls {
            self.island_controls(c,if show_all {w-44.0}else{w-19.0},cy,true,show_all,cmds);
        }else if w>=90.0 {
            self.island_meter(c,w-meter,cy,1.0);
        }
    }

    // Exercise the real surface, sleeve and subtitle renderer without changing saved preferences.
    #[cfg(test)]
    pub(crate) fn capsule_study(&mut self,ui:&egui::Ui,rect:Rect,radius:f32,layout:[f32;4]) {
        self.music_rounded_surface(ui.painter(),rect,radius);
        let c=Card::new(ui,rect.min,rect).ghost();
        self.horizontal_caption(&c,rect.height()/2.0,rect.width(),false,layout,&mut Vec::new());
    }

    fn island_volume(&mut self,c:&Card,cmds:&mut Vec<Cmd>) {
        let Some((volume,muted))=self.music_volume_ui else{return;};
        let (y,speaker,x,w)=(154.0,423.0,440.0,56.0);
        let button=c.hit(speaker-12.0,y-10.0,24.0,20.0,"island-mute").on_hover_cursor(egui::CursorIcon::PointingHand);
        let (h,_)=c.hover_t(&button);
        paint::speaker(&c.scaled(speaker,y,0.85),speaker,y,muted || volume==0,paint::mix(theme::GRAY,theme::WHITE,h));
        if button.on_hover_text(if muted {crate::tr!("取消静音","Unmute")}else{crate::tr!("静音","Mute")}).clicked() {
            self.change_music_volume(Transport::SetMute(!muted),cmds);
        }
        let slider=c.hit_drag(x-4.0,y-9.0,w+8.0,18.0,"m-volume-track").on_hover_cursor(egui::CursorIcon::PointingHand);
        if slider.clicked() || slider.is_pointer_button_down_on() || slider.drag_stopped() {
            if let Some(pointer)=slider.interact_pointer_pos() {
                let value=(((c.to_local(pointer).x-x)/w).clamp(0.0,1.0)*100.0).round() as u32;
                self.change_music_volume(Transport::SetVolume(value),cmds);
            }
        }
        let head=x+w*(volume.min(100) as f32/100.0);
        let ink=Color32::from_white_alpha(if muted {90}else{205});
        c.fill(x,y-1.5,w,3.0,1.5,Color32::from_white_alpha(50));
        if head>x {c.fill(x,y-1.5,head-x,3.0,1.5,ink);}
        c.circle(head,y,3.2+c.hover_t(&slider).0,ink);
        slider.on_hover_text(format!("{}%",volume));
    }

    fn track_title_enabled(&self,c:&Card,width:f32)->bool {
        c.live && c.painter.opacity()>=0.95 && width>0. && !self.media.browser_source()
            && crate::music_launcher::can_open(&self.media.source)
    }

    // Only the title opens the verified current player. Keep the hit target off the
    // artist and scrubber, and cancel a press if the source or track changes.
    fn player_title_hit(&self,c:&Card,left:f32,cy:f32,width:f32,cmds:&mut Vec<Cmd>) {
        if !self.track_title_enabled(c,width) {return;}
        let id=("island-track-title",&self.media.source,&self.media.title,&self.media.album);
        let h=if self.show_lyrics {28.0}else{20.0};
        let hit=c.hit(left-5.0,cy-h*0.5,width+10.0,h,id)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        // The press is track-specific. The animation belongs to the single visible title.
        let (hover,pressed)=c.hover_t_for(&hit,egui::Id::new("island-title-feedback"));
        if hover>0.01 {
            c.seg((left,cy+8.0),(left+width,cy+8.0),0.8,Color32::from_white_alpha((hover*110.0+pressed*60.0) as u8));
        }
        if hit.clicked() || hit.enabled() && self.touch_tap.is_some_and(|at|hit.interact_rect.contains(at)) {
            cmds.push(Cmd::OpenMusicPlayer(self.media.source.clone()));
        }
        let anchor=Rect::from_x_y_ranges(hit.rect.x_range(),c.painter.clip_rect().y_range());
        hit.with_new_rect(anchor).on_hover_text(crate::tr!("打开当前播放器","Open current player"));
    }

    fn taskbar_music(&mut self,c:&Card,w:f32,cy:f32,hover:bool,cmds:&mut Vec<Cmd>){
        let show=self.settings.player.controls && hover && w>=85.0;
        let tiny=w<130.0;
        if !show || !tiny {
            let round=self.rounded_music_capsule();
            let art=if round {(2.0*cy-10.0).clamp(12.,20.)}else{(2.0*cy-6.0).clamp(16.,26.)};
            self.island_cover(c,if round{10.0}else{3.0},cy-art*0.5,art);
        }
        if w>=165.0 {
            let text_w=w-if show {128.0}else{76.0};
            self.moving_caption(c,40.0,cy,text_w,false,None);
        }
        if show { self.island_controls(c,if tiny{w*0.5}else{w-44.0},cy,true,true,cmds); }
        else if w>66.0 {
            self.island_meter(c,w-20.,cy,1.);
        }
    }

    /// A click is a hold toggle, a drag changes placement. Never start from the seek/volume lanes.
    pub(super) fn music_position_input(&mut self,ctx:&egui::Context,env:&Env,hit:Rect,home:Option<Rect>,allowed:bool,sliding:bool) {
        let id=egui::Id::new("music-drag-origin");
        let (pressed,down,origin,at)=ctx.input(|i|(i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.press_origin(),i.pointer.interact_pos()));
        let mut start=ctx.data(|d|d.get_temp::<Pos2>(id));
        if pressed {
            start=origin.filter(|&p| {
                if let Some(bar)=home.filter(|bar|bar.contains(p)){
                    return self.music_clock() || !self.settings.player.controls || bar.width()<85.0 ||
                        bar.width()>=130.0 && p.x<bar.right()-88.0;
                }
                if !hit.contains(p) || !self.last_island.contains(p){return false;}
                let q=p-self.last_island.min;
                if !self.open {
                    if self.music_clock() || self.side(){return true;}
                    let w=self.last_island.width();
                    return (q.x<33.0 || q.x<w-88.0) && (self.taskbar_lane.is_some() || q.y<self.last_island.height()-10.0)
                }
                if !self.show_lyrics {return q.x<105.0 || q.y<28.0;}
                q.x<186.0 && q.y<124.0 || q.x>=186.0 && q.y<43.0
            });
        }
        if !allowed || self.settings.player.position_locked || !down || sliding || env.cancel_position_drag ||
            ctx.input(|i|i.key_down(egui::Key::Escape)) {
            start=None;
        }
        if let (Some(grab),Some(cursor),Some(screen))=(start,at,env.screen) {
            if grab.distance(cursor)>6.0 {
                self.start_position_drag(grab,screen);
                start=None;
                ctx.request_repaint();
            }
        }
        ctx.data_mut(|d|{if let Some(p)=start{d.insert_temp(id,p)}else{d.remove::<Pos2>(id);}});
    }

    fn cover_hold(&mut self,c:&Card,x:f32,y:f32,edge:f32,title:Option<Rect>)->bool{
        if !c.live || c.painter.opacity()<0.95 {return false;}
        // winit maps Grab and Grabbing to the Windows four-way sizing cursor.
        // The cover remains clickable even when position is unlocked.
        let hit=c.hit(x,y,edge,edge,("island-art-hold",&self.media.source,&self.media.title,&self.media.album))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let in_title=|p:Pos2|title.is_some_and(|area|area.contains(p));
        let clicked=hit.clicked() && !hit.interact_pointer_pos().is_some_and(in_title);
        let tapped=hit.enabled() && self.touch_tap.is_some_and(|at|hit.interact_rect.contains(at) && !in_title(at));
        if self.position_drag.is_none() && (clicked || tapped) {
            self.hold_open=!self.hold_open;
            self.hover_lock=false;
            self.leave_since=None;
            self.forced_open_until=0.0;
            c.ui.ctx().request_repaint();
        }
        hit.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::Checkbox,true,self.hold_open,crate::tr!("保持展开","Keep open")));
        hit.is_pointer_button_down_on() && self.position_drag.is_none()
    }

    pub(super) fn music_panel(&mut self,c:&Card,_env:&Env,cmds:&mut Vec<Cmd>) {
        if !self.show_lyrics {
            // Compact player uses the same transport and typography. Retain
            // both lyric shortcuts and the native application's volume popup.
            let down=self.cover_hold(c,12.,12.,116.,None);
            let pressed=c.ui.ctx().animate_bool_with_time(egui::Id::new("art-only-down"),down,
                if motion::enabled(c.ui.ctx()){0.1}else{0.});
            self.island_cover(&c.scaled(70.,70.,1.-pressed*0.015),12.,12.,116.);
            let title=c.fit(&crate::rtl_text::display(&self.media.title),16.,W::Semibold,211.);
            let artist=c.fit(&crate::rtl_text::display(&self.media.artist),12.5,W::Regular,211.);
            let y=if artist.is_empty(){33.}else{24.};
            c.centered_text(144.,y,&title,16.,W::Semibold,theme::WHITE,H::Left);
            self.player_title_hit(c,144.,y,c.text_w(&title,16.,W::Semibold),cmds);
            c.centered_text(144.,44.,&artist,12.5,W::Regular,theme::GRAY,H::Left);
            self.island_meter(c,388.,32.,1.);
            let total=if self.media.duration>0.{crate::pages::mmss(self.media.duration)}else{"--:--".into()};
            let gap=(c.text_w(&total,11.,W::Regular)+10.).max(41.);
            let pos=self.island_scrubber(c,144.+gap,71.,257.-gap*2.,false,cmds);
            c.centered_text(144.,71.,&crate::pages::mmss(pos),11.,W::Regular,theme::GRAY,H::Left);
            c.centered_text(401.,71.,&total,11.,W::Regular,theme::GRAY,H::Right);
            self.island_controls(c,199.,108.,false,true,cmds);
            let lyric=c.hit(263.,93.,35.,30.,"m-lyr").on_hover_cursor(egui::CursorIcon::PointingHand);
            let label=crate::tr!("词","Lyrics");
            c.centered_text(280.5,108.,label,11.,W::Regular,if lyric.hovered(){theme::WHITE}else{theme::GRAY},H::Center);
            if lyric.on_hover_text(crate::tr!("显示歌词","Show lyrics")).clicked(){
                self.show_lyrics=true;self.settings.lyrics_enabled=true;self.settings.save();
            }
            if !self.side(){
                let on=self.settings.island_lyrics;
                let btn=c.hit(300.,94.,64.,28.,"m-island-lyrics").on_hover_cursor(egui::CursorIcon::PointingHand);
                c.fill(300.,96.,64.,24.,12.,Color32::from_white_alpha(if btn.hovered(){39}else{22}));
                c.centered_text(332.,108.,crate::tr!("岛上歌词","Island lyrics"),10.,W::Regular,
                    if on{Color32::from_rgb(92,207,196)}else{theme::GRAY},H::Center);
                if btn.clicked(){self.settings.island_lyrics=!on;self.settings.save();}
            }
            let speaker=c.hit(370.,93.,30.,30.,"m-volume").on_hover_cursor(egui::CursorIcon::PointingHand);
            let (volume,muted)=self.music_volume_ui.unwrap_or((0,false));
            paint::speaker(c,385.,108.,muted,if self.music_volume_ui.is_some(){theme::WHITE}else{theme::GRAY});
            if c.live && self.music_volume_ui.is_some() {
                if speaker.clicked(){self.music_volume_open=!self.music_volume_open;}
                if speaker.hovered(){
                    let delta=c.ui.ctx().input(|i|i.raw_scroll_delta.y);
                    if delta.abs()>0.5 {self.change_music_volume(Transport::SetVolume((volume as f32+delta/120.*4.).round().clamp(0.,100.) as u32),cmds);}
                }
                speaker.on_hover_text(format!("{volume}%"));
                self.draw_music_volume(c,cmds);
            }
            return;
        }
        self.single_panel(c,cmds);
    }
}
