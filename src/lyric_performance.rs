//! Playback-only cues. Keep estimates out of the lyric document, cache and seek targets.
use crate::{lyrics::LyricsLine,paint::Card};
use eframe::egui::{self,Color32,Pos2};
use std::sync::Arc;
use super::lyric_accents::Accent;

#[derive(Clone, Copy, Default)]
struct Cue { start:f32, end:f32 }
impl Cue {
    fn at(self, now:f32)->f32 {
        ((now-self.start)/(self.end-self.start).max(0.001)).clamp(0.0,1.0)
    }
    fn emphasis(self,now:f32)->f32 {
        let len=self.end-self.start;
        let attack=(len*0.42).clamp(0.075,0.14);
        let release=(len*0.48).clamp(0.095,0.26);
        let u=crate::anim::smoothstep(self.start,self.start+attack,now);
        let v=crate::anim::smoothstep((self.end-0.04).max(self.start+attack),self.end+release,now);
        u*(1.0-v)*(0.54+0.46*crate::anim::smoothstep(0.10,0.60,len))
    }
}

fn weight(c:char)->f32 {
    if c.is_whitespace() {0.18}
    else if "。，、！？,.;:…!?；：".contains(c){0.72}
    else if c.is_ascii_alphanumeric(){0.38}
    else if matches!(c,'\u{300}'..='\u{36f}'|'\u{fe00}'..='\u{fe0f}'|'\u{200d}') {0.0}
    else {1.0}
}

// A line timestamp says nothing about pauses at punctuation or held final
// syllables. Use text length only to cap the sweep before a long interlude.
fn phrase_window(text:&str,start:f32,end:f32)->Cue {
    if !start.is_finite() || !end.is_finite() || end<=start || text.trim().is_empty() {
        return Cue::default();
    }
    let units=text.trim_end().chars().map(weight).sum::<f32>();
    Cue{start,end:start+((end-start)*0.91).min(1.+0.58*units)}
}

// Used for mixed-direction text and an untimed suffix after a timed word.
// Ordinary line-only lyrics use the measured row length directly.
fn estimate(out:&mut [Cue],text:&str,start:f32,end:f32) {
    let window=phrase_window(text,start,end);
    if window.end<=window.start {return;}
    let text=text.trim_end();
    let step=(window.end-window.start)/text.chars().map(weight).sum::<f32>().max(0.1);
    let mut t=start;
    for (byte,ch) in text.char_indices() {
        let next=t+weight(ch)*step;
        out[byte]=Cue{start:t,end:next};
        t=next;
    }
}

// Byte offsets match the source document even after bidi reordering and wrapping.
fn cues(line:&LyricsLine,end:f32)->Vec<Cue> {
    let mut out=vec![Cue::default();line.text.len()];
    if line.spans.is_empty() {
        estimate(&mut out,&line.text,line.t,end);
        return out;
    }
    for s in &line.spans {
        let Some(text)=line.text.get(s.from..s.to) else {continue};
        if s.end_ms<=s.start_ms {continue;}
        let units=text.chars().map(weight).sum::<f32>().max(0.01);
        let step=(s.end_ms-s.start_ms) as f32/(1000.0*units);
        let mut t=s.start_ms as f32/1000.0;
        for (byte,ch) in text.char_indices() {
            let next=t+weight(ch)*step;
            out[s.from+byte]=Cue{start:t,end:next};
            t=next;
        }
    }
    // Some enhanced LRC files end with an onset but no closing time.
    // Complete that suffix only, preserving all measured gaps and durations.
    if let Some(last)=line.spans.last() {
        if let Some(rest)=line.text.get(last.to..).filter(|v|!v.is_empty()) {
            estimate(&mut out[last.to..],rest,last.end_ms as f32/1000.0,end);
        }
    }
    out
}

pub(super) fn vertical_edge(line:&LyricsLine,end:f32,now:f32,at:impl Fn(usize)->f32)->f32 {
    if line.spans.is_empty() {
        let window=phrase_window(&line.text,line.t,end);
        if window.end<=window.start {return 0.;}
        return at(line.text.len())*window.at(now);
    }
    let times=cues(line,end);
    for (byte,ch) in line.text.char_indices().rev() {
        let cue=times[byte];
        if cue.end>cue.start && now>=cue.start {
            let a=at(byte);
            return a+(at(byte+ch.len_utf8())-a)*cue.at(now);
        }
    }
    0.
}

fn cue_at(cues:&[Cue],map:&[(usize,bool)],section:usize)->Option<(Cue,bool)> {
    let &(byte,rtl)=map.get(section)?;
    let cue=*cues.get(byte)?;
    (cue.end>cue.start).then_some((cue,rtl))
}

// The leading edge tracks actual advances, including gaps and proportional Latin fonts.
fn cursor(galley:&egui::Galley,map:&[(usize,bool)],times:&[Cue],now:f32)->f32 {
    let mut edge=0.0_f32;
    for glyph in galley.rows.iter().flat_map(|row|row.glyphs.iter()) {
        if let Some((cue,rtl))=cue_at(times,map,glyph.section_index as usize) {
            if now<cue.start {continue;}
            let x=cue.at(now);
            let at=glyph.pos.x+glyph.advance_width*if rtl {1.0-x}else{x};
            if rtl {if now<=cue.end {return at;}} else {edge=edge.max(at);}
        }
    }
    edge
}

// At most two accents in a refrain. Never infer a long note from a gap between lines.
// A measured sustained word brightens as one unit, even for multi-byte text.
fn select_accents(line:&LyricsLine,accent:Accent)->[Option<(usize,usize,Cue)>;2] {
    let mut picked=[None,None];
    if accent==Accent::Plain {return picked;}
    let mut last=f32::NEG_INFINITY;
    let mut n=0;
    for span in &line.spans {
        if span.end_ms<=span.start_ms || line.text.get(span.from..span.to).is_none(){continue;}
        let duration=span.end_ms-span.start_ms;
        let word=&line.text[span.from..span.to];
        let cue=Cue{start:span.start_ms as f32/1000., end:span.end_ms as f32/1000.};
        if accent.amount(span.from)==0.0 || duration<700 || cue.start-last<2.0 ||
            !word.chars().any(char::is_alphabetic) || word.chars().count()>if word.is_ascii(){14}else{3} {continue;}
        picked[n]=Some((span.from,span.to,cue));
        n+=1;
        if n==2 {break;}
        last=cue.start;
    }
    picked
}

pub(super) struct Voice<'a> {
    pub line:&'a LyricsLine, pub time:f32, pub end:f32,
    pub moving:bool, pub compact:bool, pub accent:Accent, pub rest:f32,
}

/// Refine just the few quads crossed by the moving feather. The outside
/// vertices stay in place for text layout, hit testing and baseline stability.
/// This is the same TL, TR, BL, BR order as egui Mesh::add_rect_with_uv.
fn feather_quad(mesh:&mut egui::epaint::Mesh,vertex:usize,index:usize,shade:impl Fn(f32)->Color32){
    let v=vertex as u32;
    if mesh.indices.get(index..index+6)!=Some(&[v,v+1,v+2,v+2,v+1,v+3][..]){return;}
    let [tl,tr,bl,br]=[mesh.vertices[vertex],mesh.vertices[vertex+1],mesh.vertices[vertex+2],mesh.vertices[vertex+3]];
    if tl.color.a().abs_diff(tr.color.a())<4 || tr.pos.x-tl.pos.x<4. {return;}
    let (mut top,mut bottom)=(v,v+2);
    for n in 1..=4 {
        let (r,b)=if n<4 {
            let t=n as f32/4.;
            let start=mesh.vertices.len() as u32;
            for (mut pt,end) in [(tl,tr),(bl,br)]{
                pt.pos+=(end.pos-pt.pos)*t;
                pt.uv+=(end.uv-pt.uv)*t;
                pt.color=shade(pt.pos.x);
                mesh.vertices.push(pt);
            }
            (start,start+1)
        }else{(v+1,v+3)};
        let faces=[top,r,bottom,bottom,r,b];
        if n==1{mesh.indices[index..index+6].copy_from_slice(&faces);}
        else{mesh.indices.extend_from_slice(&faces);}
        (top,bottom)=(r,b);
    }
}

// A single spatial front follows the word clock without resetting brightness
// at every glyph boundary. Edge fading applies only to hidden continuations.
fn sweep(x:f32,head:f32,soft:f32)->f32 {
    1.0-crate::anim::smoothstep(head-soft*0.5,head+soft*0.5,x)
}

// Travel a single distance along the rendered rows. Spread the feather's
// run-in and run-out over the whole phrase, never over just its first and
// last characters. No per-frame state: pausing and seeking are exact.
#[derive(Clone,Copy)]
struct LineSweep {
    window:Cue,
    distance:f32,
    pad:f32,
}
impl LineSweep {
    fn new(line:&LyricsLine,end:f32,galley:&egui::Galley,soft:f32)->Self {
        let pad=soft*0.65;
        let distance=galley.rows.iter().map(|r|r.rect.width()+2.*pad).sum();
        Self{window:phrase_window(&line.text,line.t,end),distance,pad}
    }
    fn head(self,now:f32)->f32 {
        if self.window.end<=self.window.start {return -self.pad;}
        self.distance*self.window.at(now)-self.pad
    }
    // Derived only for static highlighting and the local glow. The moving
    // boundary never has to switch clocks when crossing glyphs or spaces.
    fn glyph(self,left:f32,width:f32)->Cue {
        let rate=(self.window.end-self.window.start)/self.distance.max(0.001);
        let start=self.window.start+(left+self.pad)*rate;
        Cue{start,end:start+width*rate}
    }
}

impl Voice<'_> {
    pub fn draw(&self,card:&Card,mut pos:Pos2,galley:Arc<egui::Galley>,
                map:&[(usize,bool)],window:f32) {
        use crate::anim::smoothstep;
        let em=galley.job.sections.first().map_or(16.,|section|section.format.font_id.size);
        let soft=(em*0.58).max(4.);
        let rtl=map.iter().any(|&(_,rtl)|rtl);
        let plain=(self.line.spans.is_empty() && !rtl)
            .then(||LineSweep::new(self.line,self.end,&galley,soft));
        let times=if plain.is_some(){Vec::new()}else{cues(self.line,self.end)};
        let mut text=(*galley).clone();
        let cursor_at=|t|plain.map_or_else(||cursor(&galley,map,&times,t),|s|s.head(t));
        let front=cursor_at(self.time);
        let overflow=(galley.size().x-window).max(0.);
        let mut offset=0.;
        if self.moving && overflow>0. {
            // Smooth the camera, never the lyric clock. A symmetric sample has
            // no lag at steady speed and no per-frame state after a seek.
            let look=0.10;
            let pan=|x:f32|(x-window*0.61).clamp(0.,overflow);
            offset=pan(front)*0.5+
                (pan(cursor_at(self.time-look))+pan(cursor_at(self.time+look)))*0.25;
            pos.x-=offset;
        }
        // Keep measured words and bidirectional runs on their source clock.
        let direction_mixed=plain.is_none() && (galley.rows.len()>1 || rtl);
        let measured_head=if plain.is_none() {
            let mut valid=times.iter().filter(|t|t.end>t.start);
            let first=valid.next().copied().unwrap_or_default();
            let last=valid.next_back().copied().unwrap_or(first);
            front-(1.-first.at(self.time))*soft*0.65+last.at(self.time)*soft*0.65
        }else{front};
        let fade=(em*0.76).min(window*0.16).max(0.5);
        let glow_enabled=self.moving && !self.compact;
        let accents=if glow_enabled {
            select_accents(self.line,self.accent)
        }else{[None,None]};
        let closing=if glow_enabled && self.accent==Accent::Chorus && self.line.spans.is_empty() {
            self.line.text.char_indices().rev().find(|(_,c)|c.is_alphabetic()).map(|(byte,_)|byte)
        }else{None};
        let mut distance=0.;
        for row in &mut text.rows {
            let base=if let Some(s)=plain {
                let start=distance-row.rect.left();
                distance+=row.rect.width()+2.*s.pad;
                start
            }else{0.};
            let head=measured_head-base;
            let mut vertex=row.visuals.glyph_vertex_range.start;
            let mut index=row.visuals.glyph_index_start;
            let last_vertex=row.visuals.glyph_vertex_range.end;
            for glyph in &row.glyphs {
                if glyph.uv_rect.is_nothing(){continue;}
                if vertex+4>last_vertex {break;}
                let (v0,i0)=(vertex,index);
                vertex+=4;
                index+=6;
                let Some(quad)=row.visuals.mesh.vertices.get_mut(v0..vertex) else {break;};
                let section=glyph.section_index as usize;
                let (cue,rtl)=if let Some(s)=plain {
                    (s.glyph(base+glyph.pos.x,glyph.advance_width),false)
                }else{cue_at(&times,map,section).unwrap_or_default()};
                let byte=map.get(section).map_or(usize::MAX,|v|v.0);
                let pulse=if closing==Some(byte) && cue.end-cue.start>=0.12 {
                    cue.emphasis(self.time)*self.accent.amount(byte)
                }else{
                    accents.iter().flatten().find(|(start,end,_)|(*start..*end).contains(&byte))
                        .map_or(0.0,|(_,_,beat)|beat.emphasis(self.time)*self.accent.amount(byte))
                };
                let p=cue.at(self.time);
                let left=quad[0].pos.x;
                let right=quad[1].pos.x;
                let shade=|x:f32|{
                    let fill=if !self.moving {if p>=0.5 {1.}else{0.}}
                        else if direction_mixed {
                            let progress=(right-left+soft)*p-soft*0.5;
                            sweep(if rtl{right-x}else{x-left},progress,soft)
                        }else{sweep(x,head,soft)};
                    let glow=if glow_enabled {
                        let local=(1.-((x-head)/(1.12*em)).abs()).max(0.);
                        // Only time-stamped words need to gate the glow between notes.
                        let nearby=plain.is_some() || (cue.end>cue.start && self.time>=cue.start-0.045 && self.time<=cue.end+0.045);
                        if nearby {local*local*(0.05+0.09*pulse)}else{0.}
                    } else {0.};
                    let mut alpha=(self.rest+(1.-self.rest)*fill+glow*(1.-fill)).min(1.);
                    if offset>0.5 {alpha*=smoothstep(0.,fade.min(offset),x-offset);}
                    if overflow-offset>0.5 {alpha*=smoothstep(0.,fade.min(overflow-offset),window+offset-x);}
                    Color32::from_white_alpha((255.*alpha).round() as u8)
                };
                // Colour only. A glyph's position and hit box never lift or stretch.
                for v in quad {v.color=shade(v.pos.x);}
                if self.moving {feather_quad(&mut row.visuals.mesh,v0,i0,shade);}
            }
            row.visuals.glyph_vertex_range.end=row.visuals.mesh.vertices.len();
            row.visuals.mesh_bounds=row.visuals.mesh.calc_bounds();
        }
        text.num_vertices=text.rows.iter().map(|r|r.visuals.mesh.vertices.len()).sum();
        text.num_indices=text.rows.iter().map(|r|r.visuals.mesh.indices.len()).sum();
        text.mesh_bounds=text.rows.iter().fold(egui::Rect::NOTHING,|r,row|r.union(row.visuals.mesh_bounds));
        card.painter.galley(pos,Arc::new(text),Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::TimedSpan;

    #[test]
    fn lyric_performance_soft_front_is_continuous_and_silent_in_long_gaps(){
        let line=LyricsLine{t:1.,text:"甲乙丙".into(),spans:vec![
            TimedSpan{from:0,to:3,start_ms:1000,end_ms:1350},
            TimedSpan{from:3,to:6,start_ms:1400,end_ms:1800},
            TimedSpan{from:6,to:9,start_ms:2650,end_ms:4000}]};
        let times=cues(&line,5.);
        assert!((times[0].end-1.35).abs()<0.001);
        assert_eq!(times[0].at(1.38),1.);
        assert_eq!(times[3].at(1.38),0.);
        assert_eq!(times[3].at(2.2),1.);
        assert_eq!(times[6].at(2.2),0.);
        assert_eq!(line.spans[0].end_ms,1350);
        assert!(select_accents(&line,Accent::Plain).iter().all(Option::is_none));
        let chosen=select_accents(&line,Accent::Chorus);
        assert_eq!(chosen[0].unwrap().0,6);
        assert!(chosen[1].is_none());
        let values=(0..=12).map(|i|sweep(i as f32,6.,12.)).collect::<Vec<_>>();
        assert_eq!(values[0],1.);
        assert_eq!(values[6],0.5);
        assert_eq!(values[12],0.);
        assert!(values.windows(2).all(|pair|pair[0]>pair[1]));
    }

    #[test]
    fn lyric_performance_plain_distance_is_uniform_at_different_frame_rates() {
        let line=LyricsLine{t:12.,text:"甲 乙，Wi丙丁".into(),spans:Vec::new()};
        // Synthetic advances: full-width CJK, a space and a proportional Latin pair.
        let widths=[20.,5.,20.,20.,19.,4.,20.,20.];
        let at=|byte| widths[..line.text[..byte].chars().count()].iter().sum::<f32>();
        let edge=|t| vertical_edge(&line,15.,t,at);
        for hz in [20,30,60,120] {
            let step=1./hz as f32;
            let mut slowest=f32::MAX;
            let mut fastest=0_f32;
            for i in 1..=(2.73*hz as f32).floor() as u32 {
                let t=12.+i as f32*step;
                let delta=edge(t)-edge(t-step);
                slowest=slowest.min(delta);
                fastest=fastest.max(delta);
            }
            eprintln!("plain sweep {hz} Hz: min={slowest:.5} max={fastest:.5} px/frame");
            assert!((fastest-slowest).abs()<0.001);
        }
        assert_eq!(edge(11.),0.);
        assert_eq!(edge(14.9),128.);
        assert!((edge(13.365)-64.).abs()<0.001);
        // No frame history after pausing or seeking backwards.
        let paused=edge(12.4);
        assert!(paused<edge(13.4));
        assert_eq!(edge(12.4),paused);
        assert_eq!(vertical_edge(&line,12.,13.,at),0.);
    }

    #[test]
    fn lyric_performance_line_only_uses_measured_width_including_wrapped_rows() {
        let ctx=egui::Context::default();
        let line=LyricsLine{t:100.,text:"Wi, iW 1234!? wide ill".into(),spans:Vec::new()};
        let size=20.;
        let soft=size*0.58;
        let rest=0.40;
        for width in [400.,82.] {
            for fraction in [0.,0.125,0.50,0.82,1.,0.25] {
                let time=100.+2.73*fraction;
                let out=ctx.run(Default::default(),|ctx| {
                    egui::CentralPanel::default().show(ctx,|ui| {
                        let card=Card::new(ui,Pos2::ZERO,ui.max_rect());
                        let (job,map)=crate::lyrics_style::job(&line.text,egui::FontId::proportional(size),
                            Color32::WHITE,width,|_|unreachable!());
                        let galley=card.painter.layout_job(job);
                        Voice{line:&line,time,end:103.,moving:true,compact:true,accent:Accent::Plain,rest}
                            .draw(&card,Pos2::ZERO,galley,&map,width);
                    });
                });
                let g=out.shapes.into_iter().find_map(|s|match s.shape {
                    egui::Shape::Text(t)=>Some(t.galley),
                    _=>None,
                }).expect("highlighted text");
                assert_eq!(g.rows.len()>1,width<100.);
                let pad=soft*0.65;
                let total=g.rows.iter().map(|row|row.rect.width()+2.*pad).sum::<f32>();
                let mut travel=0.;
                let mut checked=0;
                for row in &g.rows {
                    let head=fraction*total-travel-pad+row.rect.left();
                    for v in &row.visuals.mesh.vertices {
                        let expected=rest+(1.-rest)*sweep(v.pos.x,head,soft);
                        let error=(v.color.a() as f32-255.*expected).abs();
                        assert!(error<4.,"alpha error {error} at {fraction} on {width} px");
                        checked+=1;
                    }
                    travel+=row.rect.width()+2.*pad;
                }
                assert!(checked>32);
            }
        }
    }

    #[test]
    fn lyric_performance_feather_preserves_uv_bounds_and_full_coverage(){
        let mut mesh=egui::epaint::Mesh::default();
        let size=egui::vec2(20.,18.);
        let rect=egui::Rect::from_min_size(Pos2::ZERO,size);
        mesh.add_rect_with_uv(rect,egui::Rect::from_min_size(Pos2::ZERO,egui::vec2(1.,1.)),Color32::WHITE);
        let shade=|x|Color32::from_white_alpha((255.*sweep(x,10.,12.)).round() as u8);
        for v in &mut mesh.vertices {v.color=shade(v.pos.x);}
        feather_quad(&mut mesh,0,0,shade);
        assert_eq!((mesh.vertices.len(),mesh.indices.len()),(10,24));
        assert_eq!(mesh.calc_bounds(),rect);
        assert!(mesh.is_valid());
        for v in &mesh.vertices{
            assert!((v.uv.x*size.x-v.pos.x).abs()<0.001);
            assert!((v.uv.y*size.y-v.pos.y).abs()<0.001);
            assert_eq!(v.color,shade(v.pos.x));
        }
        let mut area=0.;
        for tri in mesh.indices.chunks_exact(3){
            let point=|i:usize|mesh.vertices[tri[i] as usize].pos;
            let a=point(1)-point(0);let b=point(2)-point(0);
            area+=0.5*(a.x*b.y-a.y*b.x).abs();
        }
        assert_eq!(area,size.x*size.y);
    }

    #[test]
    fn lyric_performance_measured_beats_and_gaps_take_precedence() {
        let line=LyricsLine {t:1.,text:"甲乙".into(),spans:vec![
            TimedSpan {from:0,to:3,start_ms:1300,end_ms:1550},
            TimedSpan {from:3,to:6,start_ms:2300,end_ms:2900}]};
        let cue=cues(&line,50.);
        assert_eq!(cue[0].at(1.2),0.0);
        assert_eq!(cue[0].at(1.8),1.0);
        assert_eq!(cue[3].at(2.2),0.0);
        assert!(cue[3].emphasis(2.6)>0.8);
        assert!((cue[3].at(2.6)-0.5).abs()<0.001);
        assert_eq!(cue[3].emphasis(3.2),0.0);
    }

    #[test]
    fn lyric_performance_estimated_cues_end_before_interlude() {
        let line=LyricsLine {t:12.,text:"坐标、灯光".into(),spans:vec![]};
        let cue=cues(&line,65.);
        assert!(cue[0].start==12.0 && cue[0].end<cue[9].start);
        assert!(cue[12].end<17.0 && cue[12].end>14.0);
        assert!(cues(&line,12.).iter().all(|p|p.end==0.0));
        assert!(line.spans.is_empty());
    }

    #[test]
    fn word_times_fast_slow_and_paused_match_on_each_edge() {
        let lines=crate::lyrics::parse_lrc("[1000,3000](1000,100,0)甲(1100,900,0)乙(2400,1600,0)丙").lines;
        let line=&lines[0];
        let timed=cues(line,4.);
        let edge=|t|vertical_edge(line,4.,t,|byte|byte as f32/3.*16.);
        for (i,t,p) in [(0,1.05,8.),(3,1.55,24.),(6,3.2,40.)] {
            assert!((timed[i].at(t)-0.5).abs()<0.001);
            assert!((edge(t)-p).abs()<0.001);
        }
        assert_eq!(edge(2.0),edge(2.39));
        assert_eq!(edge(2.39),32.);
        let doc=crate::lyrics::parse_lrc("[00:01]甲<00:01.1>乙");
        let times=cues(&doc.lines[0],5.);
        assert!((times[3].start-1.1).abs()<0.001 && times[3].end<4.);
        assert_eq!(doc.lines[0].spans.len(),1);
    }

    #[test]
    fn word_times_plain_lines_do_not_invent_held_final_syllables() {
        let doc=crate::lyrics::parse_lrc("[00:01]甲乙丙丁");
        let l=&doc.lines[0];
        let c=cues(l,3.);
        assert!(((c[9].end-c[9].start)-(c[0].end-c[0].start)).abs()<0.001);
        assert!((c[9].end-2.82).abs()<0.001);
        assert!(l.spans.is_empty());
    }
}
