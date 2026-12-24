//! Line icons, the lyric sample, the shape stage and the screen wireframe.
use super::mac::{accent,color,focus_ring,ink,label_at,line,narrow,outline,reveal,secondary,surface};
use super::*;
use egui::{pos2,vec2,Ui,Stroke,StrokeKind,Sense,Painter};

/// Texture and the square crop of the current album cover.
pub(super) type Cover=Option<(egui::TextureId,Rect)>;

const THUMB:f32=8.0;
/// Corner radius of the floating or taskbar island, as a share of its short side.
const ROUND:f32=0.27;
/// Corner radius of the small cover inside a capsule, as a share of its side.
/// Close to concentric with `ROUND` at the usual inset.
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
    p.rect_filled(rect,radius,rgb(0x566b75));
    p.circle_stroke(rect.center(),0.25*w,Stroke::new(0.07*w,rgb(0xdce5e8)));
    p.circle_filled(rect.center(),0.07*w,rgb(0xdce5e8));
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
/// follows the lyric switches and the karaoke highlight.
pub(super) fn lyric_sample(ui:&mut Ui,on:bool,highlight:bool) {
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),128.0),Sense::hover());
    let soft=secondary(ui);
    let x=r.left()+2.0;
    label_at(ui,pos2(x,r.top()+22.0),crate::tr!("晚风把站台的灯吹亮","The evening wind lights up the platform"),15.0,W::Regular,soft,false);
    label_at(ui,pos2(x,r.top()+104.0),crate::tr!("等下一班列车慢慢靠近","While the next train takes its time"),15.0,W::Regular,soft,false);
    let now=crate::tr!("我把这一刻哼给你听","I hum this little moment to you");
    let y=r.top()+63.0;
    if !on || highlight {label_at(ui,pos2(x,y),now,22.0,W::Regular,soft,false);}
    if on {
        let text=ui.painter().layout_no_wrap(now.to_owned(),theme::font(22.0,W::Regular),ink(ui));
        let sung=if highlight{0.56*text.size().x}else{text.size().x+4.0};
        let part=Rect::from_min_max(pos2(x-2.0,r.top()),pos2(x+sung,r.bottom()));
        // The same helper draws both layers, so they align to the pixel.
        let mut top=ui.new_child(egui::UiBuilder::new().id_salt("lyric-sung").max_rect(r));
        top.set_clip_rect(ui.clip_rect().intersect(part));
        label_at(&top,pos2(x,y),now,22.0,W::Regular,ink(ui),false);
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
    pub text:&'a str,
    /// 0 is the top of the screen, 1 the bottom, 0.5 stands for the taskbar.
    pub anchor:f32,
    /// Attached to the screen edge instead of floating.
    pub notch:bool,
    /// Fully round ends instead of a rounded rectangle.
    pub round:bool,
    pub progress:bool,
}

/// Shows the capsule with the current colour, width and size. It follows the
/// sliders directly, without easing.
pub(super) fn stage(ui:&mut Ui,capsule:&Capsule<'_>) {
    let height:f32=if narrow(ui){140.0}else{200.0};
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
    let oval:f32=if capsule.round{1.0}else{0.0};
    let (w,h)=(width*scale,37.0*scale);
    let inset=0.14*area.height()*(1.0-notch);
    let top=area.top()+inset+anchor*(area.height()-h-2.0*inset);
    let middle=area.center().x;
    let pill=Rect::from_min_size(pos2(middle-0.5*w,top),vec2(w,h));
    let bottom=anchor>0.5;
    // Floating corners are equal, an attached capsule keeps its deeper free side.
    let base=ROUND+(0.5-ROUND)*oval;
    let (edge,free)=(base*h*(1.0-notch),h*(base+(0.42-base)*notch));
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
            p.rect_filled(pill,round,rgb(0x2b3a44).gamma_multiply(album));
        }
    }
    let text=Color32::WHITE.lerp_to_gamma(rgb(0x1d1d1f),white);
    let side=0.68*h;
    // Round ends need more room: the cover starts 10 pt in on a height of 30.
    let lead=(0.18+(10.0/30.0-0.18)*oval)*h;
    let art=Rect::from_center_size(pos2(pill.left()+lead+side/2.0,pill.center().y),vec2(side,side));
    if let Some((texture,uv))=capsule.cover {
        textured(&p,art,ART_ROUND*side,Color32::WHITE,texture,uv);
    }else{
        sleeve(&p,art,ART_ROUND*side);
    }
    let gap=0.085*h;
    // With round ends the bars centre 22 pt from the right on a height of 30.
    let mut right=pill.right()-(0.36+0.163*oval)*h;
    for level in [0.24,0.44,0.34,0.18] {
        let bar=Rect::from_center_size(pos2(right,pill.center().y),vec2(0.055*h,level*h));
        p.rect_filled(bar,1.0,text);
        right-=gap+0.055*h;
    }
    // Half-point steps keep dragging a slider from filling the font atlas.
    let font=((12.5*scale*2.0).round()/2.0).clamp(7.0,20.0);
    let space=2.0*(pill.center().x-art.right()-0.25*h).min(right-pill.center().x-0.1*h);
    if space>24.0 {
        let mut job=egui::text::LayoutJob::simple_singleline(capsule.text.to_owned(),theme::font(font,W::Regular),text);
        job.wrap=egui::text::TextWrapping::truncate_at_width(space);
        let galley=ui.fonts(|f|f.layout_job(job));
        // The title moves up a little to leave room for the progress line.
        let lift=vec2(0.0,font*0.05+0.07*h*progress);
        p.galley(pill.center()-galley.size()/2.0-lift,galley,text);
    }
    if progress>0.0 && space>0.0 {
        let line=Rect::from_center_size(pill.center()+vec2(0.0,0.33*h),vec2(space,(0.045*h).max(1.2)));
        let played=Rect::from_min_max(line.min,pos2(line.left()+0.38*space,line.bottom()));
        p.rect_filled(line,1.0,text.gamma_multiply(0.24*progress));
        p.rect_filled(played,1.0,text.gamma_multiply(0.8*progress));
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

/// The two capsule shapes. The ends follow the real sizes on a height of
/// 30 pt, only the middle is shortened, so the round one is longer by 20 pt.
pub(super) fn shapes(ui:&mut Ui,names:[&str;2],current:usize,cover:Cover)->Option<usize>{
    thumbs(ui,4,names,current,crate::tr!("胶囊外形","Capsule shape"),true,|ui,rect,i|{
        let p=ui.painter();
        let h=(0.44*rect.height()).round();
        let unit=h/30.0;
        let long=(0.86*rect.width()).min(230.0);
        let (wide,r,lead,tail)=if i==1{(long,0.5*h,10.0,22.0)}else{(long-20.0*unit,ROUND*h,5.4,17.0)};
        let pill=Rect::from_center_size(rect.center(),vec2(wide,h));
        p.rect_filled(pill,r,Color32::BLACK);
        p.rect_stroke(pill,r,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Outside);
        // The cover stays a rounded square in both shapes.
        let side=20.0*unit;
        let art=Rect::from_center_size(pos2(pill.left()+lead*unit+0.5*side,pill.center().y),vec2(side,side));
        cover_art(ui,art,ART_ROUND*side,cover);
        p.rect_filled(Rect::from_center_size(pill.center(),vec2(0.32*long,3.0)),1.5,Color32::from_white_alpha(217));
        for (n,level) in [0.22_f32,0.46,0.32].into_iter().enumerate() {
            let x=pill.right()-tail*unit+(n as f32-1.0)*4.0;
            p.rect_filled(Rect::from_center_size(pos2(x,pill.center().y),vec2(2.0,level*h)),1.0,Color32::WHITE);
        }
    })
}

/// The island in each of its three colours.
pub(super) fn swatches(ui:&mut Ui,names:[&str;3],current:usize,cover:Cover)->Option<usize>{
    thumbs(ui,2,names,current,crate::tr!("灵动岛配色","Island color"),true,|ui,rect,i|{
        let p=ui.painter();
        let h=(0.38*rect.height()).round();
        let pill=Rect::from_center_size(rect.center(),vec2((0.78*rect.width()).min(170.0),h));
        let r=ROUND*h;
        match (i,cover) {
            (0,Some((texture,uv)))=>{
                let patch=Rect::from_center_size(uv.center(),vec2(uv.width()*0.12,uv.height()*0.04));
                textured(p,pill,r,Color32::WHITE,texture,patch);
                p.rect_filled(pill,r,Color32::from_black_alpha(118));
            }
            (0,None)=>{p.rect_filled(pill,r,rgb(0x2b3a44));}
            (1,_)=>{p.rect_filled(pill,r,Color32::BLACK);}
            _=>{p.rect_filled(pill,r,Color32::WHITE);}
        }
        p.rect_stroke(pill,r,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Outside);
        let text=if i==2{rgb(0x16181d)}else{Color32::WHITE};
        let art=Rect::from_center_size(pos2(pill.left()+0.5*h,pill.center().y),vec2(0.66*h,0.66*h));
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
    /// True beside the tray, false towards the left end.
    Taskbar(bool),
}

/// A screen in outline with the landing spot in the accent colour. At the top
/// and bottom the spot can be dragged sideways. It edits the same offset
/// (-100 to 100) as the slider and rests softly in the middle.
pub(super) fn screen(ui:&mut Ui,place:Place,notch:bool,offset:&mut i32) {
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
            Place::Taskbar(tray)=>{
                let x=view.left()+view.width()*if tray{0.83}else{0.17};
                Rect::from_center_size(pos2(x,0.5*(shelf+view.bottom())),vec2(0.26*view.width(),0.085*h))
            }
        }
    };

    let mut grip=None;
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

    let mark=spot(*offset);
    let round=0.5*mark.width().min(mark.height());
    let full=round.round() as u8;
    let mut radius=egui::CornerRadius::same(full);
    if notch {
        match place {
            Place::Top=>{radius.nw=0;radius.ne=0;}
            Place::Bottom=>{radius.sw=0;radius.se=0;}
            Place::Left=>{radius.nw=0;radius.sw=0;}
            Place::Right=>{radius.ne=0;radius.se=0;}
            Place::Taskbar(_)=>{}
        }
    }
    p.rect_filled(mark,radius,accent(ui));
    if let Some(r)=grip {
        // Small arrows on both sides show that the spot can be moved.
        for s in [-1.0_f32,1.0] {
            let tip=pos2(mark.center().x+s*(0.5*mark.width()+9.0),mark.center().y);
            if view.shrink(3.0).x_range().contains(tip.x) {
                trace(&p,vec![tip+vec2(-3.0*s,-3.5),tip,tip+vec2(-3.0*s,3.5)],secondary(ui));
            }
        }
        focus_ring(ui,mark.expand(1.0),round+1.0,&r);
    }
}
