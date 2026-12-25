//! Per-view, time-based motion. No animation state crosses a song boundary.
use super::*;

pub(super) fn enabled(ctx: &egui::Context) -> bool {
    crate::bar_layout::animations_enabled() && ctx.style().animation_time > 0.0
}

fn eased(t: f32) -> f32 {
    // A short acceleration followed by a longer, soft landing.
    let u = t.clamp(0.0, 1.0);
    1.0 - (1.0-u).powi(4) * (1.0 + 4.0*u)
}

#[derive(Clone, Copy)]
pub(super) struct Scroll {
    key: u64,
    from: f32,
    pub(super) to: f32,
    start: f64,
    duration: f32,
    initial_speed: f32,
    last: f64,
    stagger: bool,
}

impl Scroll {
    pub(super) fn new(key: u64, target: f32, now: f64) -> Self {
        Self {key, from: target, to: target, start: now, duration: 0.0, initial_speed: 0., last: now, stagger: false}
    }

    // Continue the current velocity on retarget instead of restarting a
    // zero-speed ease on every high-frequency trackpad event. Both the curve
    // and its derivative land at rest at a definite time.
    fn sample(&self, now: f64, delay: f32) -> (f32,f32) {
        if self.duration <= 0. {return (self.to,0.);}
        let duration=(self.duration-delay).max(0.01);
        let u=(((now-self.start) as f32-delay)/duration).clamp(0.,1.);
        if u>=1. {return (self.to,0.);}
        let d=self.to-self.from;
        let tail=(1.-u).powi(3);
        let value=self.from+d*eased(u)+self.initial_speed*duration*u*(1.-u)*tail;
        let rate=tail*(d*20.*u/duration+self.initial_speed*(1.-5.*u));
        (value,rate)
    }

    pub(super) fn center(&self, now: f64) -> f32 {
        self.sample(now,0.).0
    }

    pub(super) fn position(&self, row: usize, now: f64) -> f32 {
        let rank=(row as f32-self.to)*(self.to-self.from).signum();
        let delay=if self.stagger {rank.clamp(0.0,2.0)*self.duration.min(0.46)*0.06} else {0.0};
        self.sample(now,delay).0
    }

    pub(super) fn update(&mut self, key: u64, target: f32, now: f64, animate: bool,
                         manual: bool, line_length: f32) -> bool {
        let gap=now-self.last;
        self.last=now;
        if !animate || self.key!=key || !(0.0..=0.45).contains(&gap)
            || !manual && (target-self.to).abs()>2.0 {
            *self=Self::new(key,target,now);
            return false;
        }
        if target!=self.to {
            let (from,speed)=self.sample(now,0.);
            self.from=from;
            self.to=target;
            self.start=now;
            self.stagger=!manual && (self.from-target).abs()<=1.1;
            self.duration=if manual {0.21} else {(line_length*0.63).clamp(0.16,0.28)};
            let delta=target-from;
            self.initial_speed=if speed*delta>0. {
                speed.signum()*speed.abs().min(4.*delta.abs()/self.duration)
            } else {0.};
        }
        now-self.start < self.duration as f64 && self.from!=self.to
    }
}

#[derive(Clone, Copy)]
struct Caption {
    key: u64,
    current: usize,
    previous: Option<usize>,
    start: f64,
    last: f64,
    duration: f32,
}

pub(super) fn clear_single(ctx:&egui::Context){
    ctx.data_mut(|m|m.remove::<Caption>(egui::Id::new(("music-island-caption",true))));
}

impl App {
    pub(super) fn moving_caption(&self,c:&Card,x:f32,cy:f32,width:f32,progress:bool,expanded:Option<usize>) {
        let ctx=c.ui.ctx();
        let big=expanded.is_some();
        let size=if big {20.0}else{13.0};
        let rise=if big {32.0}else{18.5};
        let id=egui::Id::new(("music-island-caption",big));
        let baseline=cy-if progress {2.5} else {0.0};
        let line=c.clipped(x-1.0,baseline-rise*0.5,width+2.0,rise);
        let Some(index)=expanded.or_else(||self.island_lyric().map(|(i,_)|i)) else {
            ctx.data_mut(|data|data.remove::<Caption>(id));
            let label=if self.media.artist.is_empty() {self.media.title.clone()}
                else {format!("{}  ·  {}",self.media.title,self.media.artist)};
            let fit=line.fit(&label,size,W::Semibold,width);
            line.centered_text(x,baseline,&fit,size,W::Semibold,theme::WHITE,H::Left);
            return;
        };
        let Some(lyrics)=self.ly.lyrics.as_ref() else { return; };
        let key=egui::Id::new((&self.ly.key,&self.media.album,self.media.song_id)).value();
        let animate=enabled(ctx);
        let now=self.t;
        let Some(active)=lyrics.lines.get(index) else { return; };
        let end=lyrics.line_end(index,self.media.duration as f32);
        let duration=((end-active.t)*0.32).clamp(0.08,if big {0.17}else{0.14});
        let fresh=Caption{key,current:index,previous:None,start:now,last:now,duration};
        let mut state=ctx.data(|m|m.get_temp::<Caption>(id))
            .filter(|s|s.key==key && animate && self.media.playing && self.music_seek_ui.is_none()
                && (0.0..=0.45).contains(&(now-s.last)))
            .unwrap_or(fresh);
        if state.current!=index {
            state=Caption{previous:(state.current.abs_diff(index)==1).then_some(state.current),..fresh};
        }
        state.last=now;
        let mut phase=1.0;
        let mut opacity=1.0;
        if let Some(old)=state.previous {
            let t=((now-state.start) as f32/state.duration).clamp(0.0,1.0);
            phase=eased(t);
            opacity=smoothstep(0.10,0.92,t);
            if phase<1.0 {
                if let Some(previous)=lyrics.lines.get(old) {
                    let fit=line.fit(&previous.text,size,self.lyric_weight(),width);
                    line.faded(1.0-smoothstep(0.0,0.69,t)).centered_text(
                        x,baseline,&fit,size,self.lyric_weight(),theme::WHITE,H::Left);
                }
                transition_frame(ctx,now);
            } else {state.previous=None;}
        }
        ctx.data_mut(|m|m.insert_temp(id,state));
        if phase<=0.001 || width<3.0 {return;}
        self.sung_text(&line.faded(opacity),index,x,baseline,width,size,big);
    }

    pub(super) fn sung_text(&self,text:&Card,index:usize,x:f32,y:f32,width:f32,size:f32,big:bool) {
        let Some(lyrics)=self.ly.lyrics.as_ref() else {return;};
        let Some(active)=lyrics.lines.get(index) else {return;};
        let animate=enabled(text.ui.ctx());
        let end=lyrics.line_end(index,self.media.duration as f32);
        let ink=theme::WHITE;
        let source=active.text.trim_end_matches(&['\r','\n'][..]);
        let styled=source.len()<=crate::lyrics_style::STYLED_TEXT_LIMIT;
        let timed=styled && self.settings.player.highlight && (animate || text.text_w(source,size,self.lyric_weight())<=width);
        let time=self.lyric_position();
        let (galley,map)=if timed {
            let font=text.font(size,self.lyric_weight());
            let measure=|s:&str|text.painter.layout_no_wrap(s.to_owned(),font.clone(),ink).size().x;
            let (mut job,mapping)=crate::lyrics_style::job(source,font.clone(),ink,f32::INFINITY,measure);
            job.wrap.max_rows=1;
            (text.painter.layout_job(job),mapping)
        } else {
            let plain=if !styled || !animate {text.fit(source,size,self.lyric_weight(),width)}else{source.to_owned()};
            (text.galley(&plain,size,self.lyric_weight(),ink),Vec::new())
        };
        let overflow=(galley.size().x-width*text.s).max(0.0);
        let fraction=if animate && !timed && overflow>0.0 {
            let f=((time-active.t)/(end-active.t).max(0.35)).clamp(0.0,1.0);
            smoothstep(0.10,0.91,f)
        }else{0.0};
        let at=text.pos(x,y)-Vec2::new(
            overflow*fraction,galley.mesh_bounds.center().y);
        if timed {
            let accent=self.ly.accents.get_or_init(||lyric_accents::analyze(lyrics))
                .get(index).copied().unwrap_or_default();
            let time=self.sweep_time(active,time);
            performance::Voice {line:active,time,end,moving:animate,compact:!big,accent,rest:self.lyric_rest_opacity(!big)}
                .draw(text,at,galley,&map,width*text.s);
        }else{text.painter.galley(at,galley,ink);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_carries_momentum_across_trackpad_samples_then_lands() {
        for hz in [60.,90.,120.,144.,240.] {
            let mut m=Scroll::new(7,0.,0.);
            let mut previous=0.;
            for n in 1..=hz as i32{
                let t=n as f64/hz;
                let goal=8.*t as f32;
                let (before,speed)=m.sample(t,0.);
                m.update(7,goal,t,true,true,2.);
                assert!((m.center(t)-before).abs()<0.0001);
                assert!((speed-m.sample(t,0.).1).abs()<0.01);
                assert!(m.center(t)>=previous && m.center(t)<=goal);
                previous=m.center(t);
            }
            assert!(previous>7.25,"{hz}: {previous}");
            assert_eq!(m.center(1.23),8.);
            m.update(7,5.,1.24,true,true,2.);
            assert!((5.0..8.0).contains(&m.center(1.35)));
            assert_eq!(m.center(1.46),5.);
        }
    }

    #[test]
    fn motion_staggers_followers_then_lands_exactly() {
        let mut motion=Scroll::new(7,1.0,0.0);
        assert!(motion.update(7,2.0,0.02,true,false,3.0));
        let y=motion.position(2,0.18);
        assert!(1.0<y && y<2.0);
        assert!(motion.position(3,0.18)<y && motion.position(4,0.18)<motion.position(3,0.18));
        for row in 0..6 {assert_eq!(motion.position(row,0.54),2.0);}
        assert!(!motion.update(7,2.0,0.54,true,false,3.0));
    }

    #[test]
    fn motion_resets_on_new_song_seek_pause_or_reduced_motion() {
        let mut m=Scroll::new(9,6.0,1.0);
        assert!(m.update(9,7.0,1.02,true,false,3.0));
        assert!(!m.update(10,0.0,1.04,true,false,2.0));
        assert_eq!(m.center(1.04),0.0);
        assert!(!m.update(10,23.0,1.06,true,false,2.0));
        assert_eq!(m.center(1.06),23.0);
        assert!(!m.update(10,24.0,1.08,false,false,2.0));
        assert_eq!(m.center(1.08),24.0);
        assert!(!m.update(10,25.0,2.0,true,false,2.0));
    }
}
