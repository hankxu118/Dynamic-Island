//! Line icons, the lyric sample, the shape stage and the screen wireframe.
use super::mac::{accent,color,focus_ring,ink,label_at,line,narrow,outline,reveal,secondary,surface};
use super::*;
use egui::{pos2,vec2,Ui,Stroke,StrokeKind,Sense,Painter};

/// Texture and the square crop of the current album cover.
pub(super) type Cover=Option<(egui::TextureId,Rect)>;

const THUMB:f32=8.0;
/// Corner radius of the small cover inside a capsule, as a share of its side.
const ART_ROUND:f32=0.17;

fn rgb(value:u32)->Color32 {
    Color32::from_rgb((value>>16)as u8,(value>>8)as u8,value as u8)
}

/// A 1.6 pt line with round ends, shared by every icon.
pub(super) fn trace(p:&Painter,points:Vec<egui::Pos2>,fill:Color32) {
    for at in [points.first(),points.last()].into_iter().flatten() {p.circle_filled(*at,0.8,fill);}
    p.add(egui::Shape::line(points,Stroke::new(1.6_f32,fill)));
}

/// The symbol of a page on a 20 pt grid.
pub(super) fn page_icon(p:&Painter,center:egui::Pos2,tab:usize,fill:Color32) {
    let at=|x:f32,y:f32|center+vec2(x-10.0,y-10.0);
    let pen=Stroke::new(1.6_f32,fill);
    match tab {
        1=>{
            // A single note with an open head.
            p.circle_stroke(at(7.3,14.1),2.7,pen);
            trace(p,vec![at(10.0,14.1),at(10.0,3.4),at(15.0,6.4)],fill);
        }
        SETTINGS_TAB_APPEARANCE=>{
            // The outline of the capsule.
            p.rect_stroke(Rect::from_center_size(center,vec2(16.4,8.4)),4.2,pen,StrokeKind::Middle);
        }
        SETTINGS_TAB_POSITION=>{
            // A screen with the island at its landing spot.
            p.rect_stroke(Rect::from_min_max(at(2.4,3.6),at(17.6,16.4)),2.6,pen,StrokeKind::Middle);
            p.rect_filled(Rect::from_center_size(at(10.0,7.4),vec2(6.4,2.4)),1.2,fill);
        }
        _=>{
            // Two sliders set to different values.
            for (y,knob) in [(6.4_f32,12.8_f32),(13.6,7.2)] {
                trace(p,vec![at(2.8,y),at(knob-2.4,y)],fill);
                trace(p,vec![at(knob+2.4,y),at(17.2,y)],fill);
                p.circle_stroke(at(knob,y),2.4,pen);
            }
        }
    }
}

pub(super) fn search_icon(p:&Painter,center:egui::Pos2,fill:Color32) {
    p.circle_stroke(center+vec2(-1.4,-1.4),5.2,Stroke::new(1.6_f32,fill));
    trace(p,vec![center+vec2(2.4,2.4),center+vec2(6.6,6.6)],fill);
}

/// Stand-in for a missing cover: a plain disc.
fn sleeve(p:&Painter,rect:Rect,radius:f32) {
    let w=rect.width();
    p.rect_filled(rect,radius,rgb(0x5d626c));
    p.circle_stroke(rect.center(),0.25*w,Stroke::new(0.07*w,rgb(0xe3e5e9)));
    p.circle_filled(rect.center(),0.07*w,rgb(0xe3e5e9));
}

pub(super) fn cover_art(ui:&Ui,rect:Rect,radius:f32,cover:Cover) {
    if let Some((texture,uv))=cover {textured(ui.painter(),rect,radius,Color32::WHITE,texture,uv);}
    else{sleeve(ui.painter(),rect,radius);}
}

/// The quiet surface behind a preview.
fn plate(ui:&mut Ui,height:f32)->Rect {
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::hover());
    ui.painter().rect_filled(r,14.0,surface(ui));
    ui.painter().rect_stroke(r,14.0,Stroke::new(1.0_f32,line(ui)),StrokeKind::Inside);
    r
}

/// Three lines of made-up lyrics set straight on the page. The current line
/// follows the lyric switches and the karaoke highlight, all of them the weight.
pub(super) fn lyric_sample(ui:&mut Ui,on:bool,highlight:bool,bold:bool) {
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),128.0),Sense::hover());
    let soft=secondary(ui);
    let weight=||crate::theme::lyric_weight(bold);
    let x=r.left()+2.0;
    label_at(ui,pos2(x,r.top()+22.0),crate::tr!("晚风把站台的灯吹亮","The evening wind lights up the platform"),15.0,weight(),soft,false);
    label_at(ui,pos2(x,r.top()+104.0),crate::tr!("等下一班列车慢慢靠近","While the next train takes its time"),15.0,weight(),soft,false);
    let now=crate::tr!("我把这一刻哼给你听","I hum this little moment to you");
    let y=r.top()+63.0;
    // Sung words take the strongest contrast, the rest stays above 3:1.
    let sung=color(ui,0x000000,0xffffff);
    let rest=color(ui,0x7c818b,0x7a808b);
    if !on {
        label_at(ui,pos2(x,y),now,22.0,weight(),soft,false);
    }else if !highlight {
        label_at(ui,pos2(x,y),now,22.0,weight(),sung,false);
    }else{
        let wide=ui.painter().layout_no_wrap(now.to_owned(),theme::font(22.0,weight()),sung).size().x;
        let split=x+0.56*wide;
        let clip=ui.clip_rect();
        // The same helper draws both parts, so they align to the pixel. They
        // never overlap, which keeps grey fringes off the sung words.
        for (salt,from,to,fill) in [("lyric-sung",r.left(),split,sung),("lyric-rest",split,clip.right().max(split),rest)] {
            let part=Rect::from_min_max(pos2(from,r.top()),pos2(to,r.bottom()));
            let mut layer=ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(r));
            layer.set_clip_rect(clip.intersect(part));
            label_at(&layer,pos2(x,y),now,22.0,weight(),fill,false);
        }
    }
    let tag=crate::tr!("示例","Sample");
    let wide=ui.painter().layout_no_wrap(tag.to_owned(),theme::font(12.5,W::Regular),soft).size().x;
    label_at(ui,pos2(r.right()-wide-2.0,r.top()+22.0),tag,12.5,W::Regular,soft,false);
}

/// Corners of a capsule: `edge` faces the screen edge, `free` the desktop.
fn corners(bottom:bool,edge:f32,free:f32)->egui::CornerRadius {
    let (edge,free)=(edge.round() as u8,free.round() as u8);
    if bottom {egui::CornerRadius{nw:free,ne:free,sw:edge,se:edge}}
    else{egui::CornerRadius{nw:edge,ne:edge,sw:free,se:free}}
}

fn textured(p:&Painter,rect:Rect,radius:impl Into<egui::CornerRadius>,fill:Color32,texture:egui::TextureId,uv:Rect) {
    p.add(egui::epaint::RectShape::filled(rect,radius,fill).with_texture(texture,uv));
}

pub(super) struct Capsule<'a> {
    /// The two settings below, in points and percent.
    pub width:f32,
    pub size:f32,
    /// 0 follows the cover, 1 is black, 2 is white.
    pub color:usize,
    pub cover:Cover,
    /// Leaves out the picture only, its colours stay in use.
    pub hide_cover:bool,
    pub text:&'a str,
    /// 0 is the top of the screen, 1 the bottom, 0.5 stands for the taskbar.
    pub anchor:f32,
    /// Attached to the screen edge instead of floating.
    pub notch:bool,
    pub progress:bool,
    /// The played part of the progress line, already fitted to the background.
    pub progress_color:Color32,
}

/// Shows the capsule with the current colour, width and size. It follows the
/// sliders directly, without easing.
pub(super) fn stage(ui:&mut Ui,capsule:&Capsule<'_>) {
    let height:f32=if narrow(ui){112.0}else{136.0};
    let area=plate(ui,height);
    let p=ui.painter().with_clip_rect(ui.clip_rect().intersect(area));
    let (width,size)=(capsule.width,capsule.size);
    let white:f32=if capsule.color==2{1.0}else{0.0};
    let album:f32=if capsule.color==0{1.0}else{0.0};
    // A 320 pt capsule at 100% takes about three fifths of the stage.
    let unit=(0.6*area.width()/320.0).min(1.2);
    let scale=(unit*size/100.0).min(0.9*area.width()/width.max(1.0)).min(0.62*height/37.0);
    let anchor=capsule.anchor;
    let notch:f32=if capsule.notch{1.0}else{0.0};
    let progress:f32=if capsule.progress{1.0}else{0.0};
    let (w,h)=(width*scale,37.0*scale);
    let inset=0.14*area.height()*(1.0-notch);
    let top=area.top()+inset+anchor*(area.height()-h-2.0*inset);
    let middle=area.center().x;
    let pill=Rect::from_min_size(pos2(middle-0.5*w,top),vec2(w,h));
    let bottom=anchor>0.5;
    // Fully round ends while floating, a flat edge while attached.
    let (edge,free)=(0.5*h*(1.0-notch),h*(0.5-0.08*notch));
    let round=corners(bottom,edge,free);

    for (grow,drop,alpha) in [(6.0,5.0,7),(3.5,3.5,11),(1.2,1.6,22)] {
        p.rect_filled(pill.expand(grow).translate(vec2(0.0,drop)),corners(bottom,edge+grow,free+grow),Color32::from_black_alpha(alpha));
    }
    p.rect_filled(pill,round,Color32::BLACK.lerp_to_gamma(Color32::WHITE,white));
    if album>0.0 {
        if let Some((texture,uv))=capsule.cover {
            // A tiny, magnified patch reads as the main colour of the cover.
            let patch=Rect::from_center_size(uv.center(),vec2(uv.width()*0.12,uv.height()*0.04));
            textured(&p,pill,round,Color32::WHITE.gamma_multiply(album),texture,patch);
            p.rect_filled(pill,round,Color32::from_black_alpha((118.0*album) as u8));
        }else{
            p.rect_filled(pill,round,rgb(0x34373e).gamma_multiply(album));
        }
    }
    let text=Color32::WHITE.lerp_to_gamma(rgb(0x1d1d1f),white);
    let side=0.68*h;
    // The cover starts 10 pt in on a height of 30.
    let lead=h/3.0;
    let art=Rect::from_center_size(pos2(pill.left()+lead+side/2.0,pill.center().y),vec2(side,side));
    match capsule.cover {
        _ if capsule.hide_cover=>{}
        Some((texture,uv))=>textured(&p,art,ART_ROUND*side,Color32::WHITE,texture,uv),
        None=>sleeve(&p,art,ART_ROUND*side),
    }
    let gap=0.085*h;
    // The bars centre 22 pt from the right on a height of 30.
    let mut right=pill.right()-0.523*h;
    for level in [0.24,0.44,0.34,0.18] {
        let bar=Rect::from_center_size(pos2(right,pill.center().y),vec2(0.055*h,level*h));
        p.rect_filled(bar,1.0,text);
        right-=gap+0.055*h;
    }
    // Half-point steps keep dragging a slider from filling the font atlas.
    let font=((12.5*scale*2.0).round()/2.0).clamp(7.0,20.0);
    // Centred beside the cover. Without it the text also takes the left end.
    let (from,to)=if capsule.hide_cover {(pill.left()+lead,right-0.1*h)}
        else{
            let half=(pill.center().x-art.right()-0.25*h).min(right-pill.center().x-0.1*h);
            (pill.center().x-half,pill.center().x+half)
        };
    let space=to-from;
    let center=pos2(0.5*(from+to),pill.center().y);
    if space>24.0 {
        let mut job=egui::text::LayoutJob::simple_singleline(capsule.text.to_owned(),theme::font(font,W::Regular),text);
        job.wrap=egui::text::TextWrapping::truncate_at_width(space);
        let galley=ui.fonts(|f|f.layout_job(job));
        // The title moves up a little to leave room for the progress line.
        let lift=vec2(0.0,font*0.05+0.07*h*progress);
        p.galley(center-galley.size()/2.0-lift,galley,text);
    }
    if progress>0.0 && space>0.0 {
        let line=Rect::from_center_size(center+vec2(0.0,0.33*h),vec2(space,(0.045*h).max(1.2)));
        let played=Rect::from_min_max(line.min,pos2(line.left()+0.38*space,line.bottom()));
        p.rect_filled(line,1.0,text.gamma_multiply(0.24*progress));
        p.rect_filled(played,1.0,capsule.progress_color);
    }
    // The outline keeps a white or black island visible in both themes.
    p.rect_stroke(pill,round,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Outside);
}

/// Selectable pictures with their names. `key` is the title used by the
/// search, `paint` draws one picture into its rounded frame.
fn thumbs<const N:usize>(ui:&mut Ui,kind:u8,names:[&str;N],current:usize,key:&str,headed:bool,paint:impl Fn(&Ui,Rect,usize))->Option<usize>{
    const GAP:f32=12.0;
    let width=ui.available_width();
    let count=N as f32;
    let w=((width-(count-1.0)*GAP)/count).floor();
    let h:f32=if narrow(ui){64.0}else{76.0};
    let head:f32=if headed{42.0}else{16.0};
    let (whole,_)=ui.allocate_exact_size(vec2(width,head+h+40.0),Sense::hover());
    reveal(ui,whole,key);
    if headed {label_at(ui,pos2(whole.left(),whole.top()+21.0),key,14.0,W::Regular,ink(ui),false);}
    let mut clicked=None;
    for (i,title) in names.into_iter().enumerate(){
        let rect=Rect::from_min_size(pos2(whole.left()+i as f32*(w+GAP),whole.top()+head),vec2(w,h));
        // The name belongs to the target as well.
        let hit=Rect::from_min_max(rect.min-vec2(5.0,5.0),pos2(rect.right()+5.0,whole.bottom()-4.0));
        let r=ui.interact(hit,egui::Id::new(("preview",kind,i)),Sense::click());
        let selected=i==current;
        r.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::RadioButton,ui.is_enabled(),selected,title));
        if r.clicked(){clicked=Some(i);}
        let back=if r.hovered(){color(ui,0xe3e6ea,0x343942)}else{color(ui,0xeceef1,0x2b2f36)};
        ui.painter().rect_filled(rect,THUMB,back);
        paint(ui,rect,i);
        if selected {
            ui.painter().rect_stroke(rect,THUMB,Stroke::new(2.0_f32,ink(ui)),StrokeKind::Outside);
        }
        focus_ring(ui,rect.expand(2.0),THUMB+2.0,&r);
        let fill=if selected{ink(ui)}else{secondary(ui)};
        label_at(ui,pos2(rect.center().x,rect.bottom()+20.0),title,14.0,W::Regular,fill,true);
    }
    clicked
}

/// The two shapes: a floating capsule beside one flush with the upper edge.
/// In the taskbar, a capsule beside content set straight on the bar.
pub(super) fn shapes(ui:&mut Ui,names:[&str;2],current:usize,taskbar:bool,cover:Cover)->Option<usize>{
    thumbs(ui,4,names,current,crate::tr!("形状","Shape"),true,|ui,rect,i|{
        let p=ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let h=(0.44*rect.height()).round();
        let unit=h/30.0;
        let mut pill=Rect::from_center_size(rect.center(),vec2((0.72*rect.width()).min(210.0),h));
        if taskbar {
            let shelf=Rect::from_min_max(pos2(rect.left(),rect.bottom()-h-12.0),rect.max);
            p.rect_filled(shelf,corners(false,0.0,THUMB),color(ui,0xd3d8df,0x3d434e));
            pill=pill.translate(vec2(0.0,shelf.center().y-pill.center().y));
        }else if i==1 {
            pill=pill.translate(vec2(0.0,rect.top()-pill.top()));
        }
        let embedded=taskbar && i==1;
        if !embedded {
            let round=if i==1{corners(false,0.0,0.42*h)}else{corners(false,0.5*h,0.5*h)};
            p.rect_filled(pill,round,Color32::BLACK);
            p.rect_stroke(pill,round,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Outside);
        }
        let fill=if embedded{ink(ui)}else{Color32::WHITE};
        let side=20.0*unit;
        let art=Rect::from_center_size(pos2(pill.left()+10.0*unit+0.5*side,pill.center().y),vec2(side,side));
        cover_art(ui,art,ART_ROUND*side,cover);
        p.rect_filled(Rect::from_center_size(pill.center(),vec2(0.34*pill.width(),3.0)),1.5,fill.gamma_multiply(0.85));
        for (n,level) in [0.22_f32,0.46,0.32].into_iter().enumerate() {
            let x=pill.right()-22.0*unit+(n as f32-1.0)*4.0;
            p.rect_filled(Rect::from_center_size(pos2(x,pill.center().y),vec2(2.0,level*h)),1.0,fill);
        }
    })
}

/// The island in each of its three colours.
pub(super) fn swatches(ui:&mut Ui,names:[&str;3],current:usize,cover:Cover)->Option<usize>{
    thumbs(ui,2,names,current,crate::tr!("灵动岛配色","Island color"),true,|ui,rect,i|{
        let p=ui.painter();
        let h=(0.38*rect.height()).round();
        let pill=Rect::from_center_size(rect.center(),vec2((0.78*rect.width()).min(170.0),h));
        let r=0.5*h;
        match (i,cover) {
            (0,Some((texture,uv)))=>{
                let patch=Rect::from_center_size(uv.center(),vec2(uv.width()*0.12,uv.height()*0.04));
                textured(p,pill,r,Color32::WHITE,texture,patch);
                p.rect_filled(pill,r,Color32::from_black_alpha(118));
            }
            (0,None)=>{p.rect_filled(pill,r,rgb(0x34373e));}
            (1,_)=>{p.rect_filled(pill,r,Color32::BLACK);}
            _=>{p.rect_filled(pill,r,Color32::WHITE);}
        }
        p.rect_stroke(pill,r,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Outside);
        let text=if i==2{rgb(0x16181d)}else{Color32::WHITE};
        let art=Rect::from_center_size(pos2(pill.left()+0.66*h,pill.center().y),vec2(0.66*h,0.66*h));
        cover_art(ui,art,ART_ROUND*art.width(),cover);
        p.rect_filled(Rect::from_center_size(pill.center(),vec2(0.4*pill.width(),3.0)),1.5,text.gamma_multiply(0.85));
    })
}

/// This window in miniature: the black island over a page.
fn mini_window(p:&Painter,rect:Rect,dark:bool) {
    let (page,panel,text)=if dark{(0x17191d,0x2b2f36,0xa3a9b4)}else{(0xf3f4f6,0xffffff,0x8a909b)};
    p.rect_filled(rect,THUMB,rgb(page));
    p.rect_stroke(rect,THUMB,Stroke::new(1.0_f32,rgb(if dark{0x4a505b}else{0xc9cdd4})),StrokeKind::Inside);
    let bar=Rect::from_center_size(pos2(rect.center().x,rect.top()+15.0),vec2(0.46*rect.width(),11.0));
    p.rect_filled(bar,5.5,rgb(0x0b0c0e));
    p.rect_stroke(bar,5.5,Stroke::new(1.0_f32,rgb(0x3a3e46)),StrokeKind::Inside);
    let card=Rect::from_min_max(pos2(rect.left()+0.14*rect.width(),rect.top()+29.0),pos2(rect.right()-0.14*rect.width(),rect.bottom()-9.0));
    p.rect_filled(card,4.0,rgb(panel));
    for n in 0..2 {
        let y=card.top()+card.height()*(0.32+0.36*n as f32);
        let row=Rect::from_min_size(pos2(card.left()+7.0,y-1.5),vec2((0.6-0.18*n as f32)*card.width(),3.0));
        p.rect_filled(row,1.5,rgb(text));
    }
}

/// Light, dark and automatic appearance of this window.
pub(super) fn themes(ui:&mut Ui,names:[&str;3],current:usize)->Option<usize>{
    thumbs(ui,3,names,current,crate::tr!("设置窗口外观","Settings appearance"),false,|ui,rect,i|{
        let p=ui.painter();
        mini_window(p,rect,i==1);
        if i==2 {
            // Automatic shows both halves of the day.
            let half=Rect::from_min_max(pos2(rect.center().x,rect.top()),rect.max);
            mini_window(&p.with_clip_rect(p.clip_rect().intersect(half)),rect,true);
        }
    })
}

/// Where the island rests on the screen.
#[derive(Clone,Copy,PartialEq)]
pub(super) enum Place {
    Top,
    Bottom,
    Left,
    Right,
    /// The middle of the island, from 0 at the left end to 1 at the right.
    Taskbar(f32),
    /// The middle of the island as shares of the work area, always lying flat.
    Floating(f32,f32),
}

/// The island as a small accent mark, flat on the edge it is attached to.
fn island_mark(p:&Painter,mark:Rect,place:Place,notch:bool,fill:Color32) {
    let full=(0.5*mark.width().min(mark.height())).round() as u8;
    let mut radius=egui::CornerRadius::same(full);
    if notch {
        match place {
            Place::Top=>{radius.nw=0;radius.ne=0;}
            Place::Bottom=>{radius.sw=0;radius.se=0;}
            Place::Left=>{radius.nw=0;radius.sw=0;}
            Place::Right=>{radius.ne=0;radius.se=0;}
            Place::Taskbar(_)|Place::Floating(..)=>{}
        }
    }
    p.rect_filled(mark,radius,fill);
}

/// The spot inside the taskbar, which runs from `shelf` to the lower edge.
/// Always stays within the screen.
fn taskbar_mark(view:Rect,shelf:f32,at:f32)->Rect {
    let long=0.26*view.width();
    let inset=0.5*long+3.0;
    let x=(view.left()+at*view.width()).min(view.right()-inset).max(view.left()+inset);
    Rect::from_center_size(pos2(x,0.5*(shelf+view.bottom())),vec2(long,0.6*(view.bottom()-shelf)))
}

/// The floating capsule, kept inside the work area above `shelf`.
fn floating_mark(view:Rect,shelf:f32,x:f32,y:f32)->Rect {
    let work=Rect::from_min_max(view.min,pos2(view.right(),shelf));
    let size=vec2(0.2*view.width(),0.1*view.width().min(view.height()));
    let center=pos2(work.left()+x*work.width(),work.top()+y*work.height());
    Rect::from_center_size(work.shrink2(0.5*size).clamp(center),size)
}

/// All displays in their real arrangement. A click or drag returns the area
/// given to `layout` and the point in it, the caller moves the island there.
pub(super) fn monitors(ui:&mut Ui,place:Place,notch:bool,offset:i32,layout:impl FnOnce(Rect)->Vec<(usize,Rect,bool)>)->Option<(Rect,egui::Pos2)> {
    let height:f32=if narrow(ui){140.0}else{200.0};
    let area=plate(ui,height).shrink2(vec2(28.0,22.0));
    let mut target=None;
    let displays=layout(area);
    for &(index,rect,selected) in &displays {
        let number=(index+1).to_string();
        let name=crate::tr!("显示屏 {}","Display {}"; number);
        let id=egui::Id::new(("island-display",index));
        let r=ui.interact(rect,id,Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::RadioButton,ui.is_enabled(),selected,&name));
        // A small gap keeps touching displays apart.
        let view=rect.shrink(3.0);
        let short=view.width().min(view.height());
        let shelf=view.bottom()-0.14*short;
        if r.drag_started() {
            // Remembers where the island in the taskbar was grabbed.
            let grab=match place {
                Place::Taskbar(at) if selected=>ui.input(|i|i.pointer.press_origin())
                    .filter(|from|taskbar_mark(view,shelf,at).contains(*from))
                    .map_or(0.0,|from|from.x-(view.left()+at*view.width())),
                _=>0.0,
            };
            ui.data_mut(|d|d.insert_temp(id,grab));
        }
        // The release counts too, it can carry the last movement.
        if r.clicked() || r.dragged() || r.drag_stopped() {
            // The keyboard has no pointer and picks the middle of the top edge.
            let mut point=r.interact_pointer_pos().unwrap_or(pos2(rect.center().x,rect.top()+1.0));
            if !r.clicked() {
                let grab=ui.data(|d|d.get_temp::<f32>(id)).unwrap_or(0.0);
                // Stays on the display under the pointer.
                if let Some((_,under,_))=displays.iter().find(|d|d.1.contains(point)) {
                    point.x=(point.x-grab).min(under.right()-1.0).max(under.left()+1.0);
                }
            }
            target=Some((area,point));
        }
        let p=ui.painter();
        if r.hovered() {p.rect_filled(view,6.0,color(ui,0xe3e6ea,0x343942));}
        let pen=if selected{Stroke::new(2.0_f32,ink(ui))}else{Stroke::new(1.2_f32,outline(ui))};
        p.rect_stroke(view,6.0,pen,StrokeKind::Outside);
        focus_ring(ui,view.expand(2.0),8.0,&r);
        label_at(ui,view.center(),&number,12.5,W::Regular,if selected{ink(ui)}else{secondary(ui)},true);
        if !selected {continue;}

        p.hline(view.x_range(),shelf,Stroke::new(1.0_f32,outline(ui)));
        let thick=0.1*short;
        let gap=0.5*thick+if notch{0.0}else{0.05*short};
        let t=offset as f32/100.0;
        let long=0.32*view.width();
        let tall=0.36*view.height();
        let x=view.center().x+t*(0.5*(view.width()-long)-4.0).max(0.0);
        let y=0.5*(view.top()+shelf)+t*(0.5*(shelf-view.top()-tall)-4.0).max(0.0);
        let mark=match place {
            Place::Top=>Rect::from_center_size(pos2(x,view.top()+gap),vec2(long,thick)),
            Place::Bottom=>Rect::from_center_size(pos2(x,shelf-gap),vec2(long,thick)),
            Place::Left=>Rect::from_center_size(pos2(view.left()+gap,y),vec2(thick,tall)),
            Place::Right=>Rect::from_center_size(pos2(view.right()-gap,y),vec2(thick,tall)),
            Place::Taskbar(at)=>taskbar_mark(view,shelf,at),
            Place::Floating(x,y)=>floating_mark(view,shelf,x,y),
        };
        island_mark(p,mark,place,notch,accent(ui));
    }
    target
}

/// A screen in outline with the landing spot in the accent colour. At the top
/// and bottom the spot can be dragged sideways. It edits the same offset
/// (-100 to 100) as the slider and rests softly in the middle. In the taskbar
/// a drag returns the new position from 0 to 1 instead. A floating capsule
/// moves freely and returns its new place, or the edge it was dropped on.
pub(super) fn screen(ui:&mut Ui,place:Place,notch:bool,offset:&mut i32)->Option<Place> {
    let height:f32=if narrow(ui){140.0}else{200.0};
    let area=plate(ui,height);
    let h=area.height()-40.0;
    let view=Rect::from_center_size(area.center(),vec2(1.72*h,h));
    let shelf=view.bottom()-0.14*h;
    let p=ui.painter().clone();
    let pen=Stroke::new(1.6_f32,outline(ui));
    p.rect_stroke(view,8.0,pen,StrokeKind::Outside);
    p.hline(view.x_range(),shelf,Stroke::new(1.0_f32,outline(ui)));
    for n in 0..4 {
        let at=pos2(view.center().x+(n as f32-1.5)*0.09*h,0.5*(shelf+view.bottom()));
        p.rect_filled(Rect::from_center_size(at,vec2(0.055*h,0.055*h)),1.5,outline(ui));
    }

    let thick=0.1*h;
    let long=if matches!(place,Place::Left|Place::Right){0.36*h}else{0.32*view.width()};
    let gap=0.5*thick+if notch{0.0}else{0.05*h};
    let across=(0.5*(view.width()-long)-8.0).max(1.0);
    let down=(0.5*(shelf-view.top()-long)-6.0).max(1.0);
    let middle=0.5*(view.top()+shelf);
    let spot=|value:i32|{
        let t=value as f32/100.0;
        match place {
            Place::Top=>Rect::from_center_size(pos2(view.center().x+t*across,view.top()+gap),vec2(long,thick)),
            Place::Bottom=>Rect::from_center_size(pos2(view.center().x+t*across,shelf-gap),vec2(long,thick)),
            Place::Left=>Rect::from_center_size(pos2(view.left()+gap,middle+t*down),vec2(thick,long)),
            Place::Right=>Rect::from_center_size(pos2(view.right()-gap,middle+t*down),vec2(thick,long)),
            Place::Taskbar(at)=>taskbar_mark(view,shelf,at),
            Place::Floating(x,y)=>floating_mark(view,shelf,x,y),
        }
    };

    let mut grip=None;
    let mut moved:Option<f32>=None;
    if matches!(place,Place::Top|Place::Bottom) {
        let id=egui::Id::new("island-offset-drag");
        let from=spot(*offset);
        let r=ui.interact(from.expand2(vec2(4.0,(16.0-0.5*thick).max(4.0))),id,Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if let Some(at)=r.interact_pointer_pos() {
            // Keeps the grabbed point under the pointer.
            if r.drag_started() {ui.data_mut(|d|d.insert_temp(id,at.x-from.center().x));}
            if r.dragged() {
                let grab=ui.data(|d|d.get_temp::<f32>(id)).unwrap_or(0.0);
                let value=((at.x-grab-view.center().x)/across*100.0).round().clamp(-100.0,100.0) as i32;
                *offset=if value.abs()<=3 {0}else{value};
            }
        }
        if r.has_focus() {
            ui.memory_mut(|m|m.set_focus_lock_filter(id,egui::EventFilter{horizontal_arrows:true,..Default::default()}));
            if ui.input(|i|i.key_pressed(egui::Key::ArrowLeft)){*offset=(*offset-1).max(-100);}
            if ui.input(|i|i.key_pressed(egui::Key::ArrowRight)){*offset=(*offset+1).min(100);}
        }
        let value=*offset;
        r.widget_info(||egui::WidgetInfo::slider(ui.is_enabled(),value as f64,crate::tr!("水平位置","Offset")));
        grip=Some(r);
    }

    if let Place::Taskbar(at)=place {
        let id=egui::Id::new("island-taskbar-drag");
        let r=ui.interact(taskbar_mark(view,shelf,at).expand2(vec2(4.0,8.0)),id,Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if let Some(point)=r.interact_pointer_pos() {
            // Measured from the stored position, so grabbing an end adds no jump.
            if r.drag_started() {ui.data_mut(|d|d.insert_temp(id,point.x-(view.left()+at*view.width())));}
            if r.dragged() || r.drag_stopped() {
                let grab=ui.data(|d|d.get_temp::<f32>(id)).unwrap_or(0.0);
                let value=((point.x-grab-view.left())/view.width().max(1.0)).clamp(0.0,1.0);
                // A press without movement keeps the chosen segment.
                if (value-at).abs()>0.0005 {moved=Some(value);}
            }
        }
        if r.has_focus() {
            ui.memory_mut(|m|m.set_focus_lock_filter(id,egui::EventFilter{horizontal_arrows:true,..Default::default()}));
            if ui.input(|i|i.key_pressed(egui::Key::ArrowLeft)){moved=Some((at-0.01).max(0.0));}
            if ui.input(|i|i.key_pressed(egui::Key::ArrowRight)){moved=Some((at+0.01).min(1.0));}
        }
        let value=moved.unwrap_or(at)*100.0;
        r.widget_info(||egui::WidgetInfo::slider(ui.is_enabled(),value as f64,crate::tr!("任务栏位置","Taskbar")));
        grip=Some(r);
    }

    let mut floated:Option<Place>=None;
    if let Place::Floating(x,_)=place {
        let id=egui::Id::new("island-floating-drag");
        let from=spot(0);
        let work=Rect::from_min_max(view.min,pos2(view.right(),shelf));
        let share=|center:egui::Pos2|{
            let at=work.shrink2(0.5*from.size()).clamp(center);
            Place::Floating((at.x-work.left())/work.width(),(at.y-work.top())/work.height())
        };
        let r=ui.interact(from.expand2(vec2(4.0,8.0)),id,Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
        if let Some(at)=r.interact_pointer_pos() {
            // Measured from the visible capsule, so a press adds no jump.
            if r.drag_started() {ui.data_mut(|d|d.insert_temp(id,at-from.center()));}
            if r.dragged() || r.drag_stopped() {
                let center=at-ui.data(|d|d.get_temp::<egui::Vec2>(id)).unwrap_or_default();
                if (center-from.center()).length()>0.5 {floated=Some(share(center));}
                if r.drag_stopped() {
                    // Released clearly past an edge, the island docks there.
                    let drop=Rect::from_center_size(center,from.size());
                    let past=[(Place::Top,work.top()-drop.top()),(Place::Bottom,drop.bottom()-work.bottom()),
                        (Place::Left,work.left()-drop.left()),(Place::Right,drop.right()-work.right())];
                    if let Some((edge,_))=past.into_iter().filter(|(_,by)|*by>4.0).max_by(|a,b|a.1.total_cmp(&b.1)) {
                        let t=if matches!(edge,Place::Top|Place::Bottom) {(center.x-view.center().x)/across}
                            else{(center.y-middle)/(0.5*(work.height()-0.36*h)-6.0).max(1.0)};
                        *offset=(t*100.0).round().clamp(-100.0,100.0) as i32;
                        floated=Some(edge);
                    }
                }
            }
        }
        if r.has_focus() {
            ui.memory_mut(|m|m.set_focus_lock_filter(id,egui::EventFilter{horizontal_arrows:true,vertical_arrows:true,..Default::default()}));
            let key=|key:egui::Key|if ui.input(|i|i.key_pressed(key)){1.0_f32}else{0.0};
            let by=vec2(key(egui::Key::ArrowRight)-key(egui::Key::ArrowLeft),key(egui::Key::ArrowDown)-key(egui::Key::ArrowUp));
            if by!=egui::Vec2::ZERO {
                floated=Some(share(from.center()+vec2(0.01*by.x*work.width(),0.01*by.y*work.height())));
            }
        }
        r.widget_info(||egui::WidgetInfo::slider(ui.is_enabled(),(x*100.0) as f64,crate::tr!("水平位置","Offset")));
        grip=Some(r);
    }

    let next=floated.or(moved.map(Place::Taskbar));
    let mark=match next {
        Some(Place::Taskbar(at))=>taskbar_mark(view,shelf,at),
        Some(Place::Floating(x,y))=>floating_mark(view,shelf,x,y),
        _=>spot(*offset),
    };
    let round=0.5*mark.width().min(mark.height());
    island_mark(&p,mark,place,notch,accent(ui));
    if let Some(r)=grip {
        // Small arrows on both sides show that the spot can be moved.
        for s in [-1.0_f32,1.0] {
            let tip=pos2(mark.center().x+s*(0.5*mark.width()+9.0),mark.center().y);
            if !matches!(place,Place::Floating(..)) && view.shrink(3.0).x_range().contains(tip.x) {
                trace(&p,vec![tip+vec2(-3.0*s,-3.5),tip,tip+vec2(-3.0*s,3.5)],secondary(ui));
            }
        }
        focus_ring(ui,mark.expand(1.0),round+1.0,&r);
    }
    next
}
