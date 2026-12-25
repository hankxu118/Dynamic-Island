//! Controls for the settings window. All dimensions use logical points.
//! Each row measures its own label before placing the control.
use super::*;
use egui::{pos2,vec2,Response,Ui,Stroke,StrokeKind,Sense,Align,Layout,Pos2};

/// Shared text axis: row labels and captions start here, measured from the
/// outer edge of a group (16 margin + 1 border).
const INSET:f32=17.0;

pub(super) fn color(ui:&Ui,light:u32,dark:u32)->Color32 {
    let rgb=if ui.visuals().dark_mode {dark}else{light};
    Color32::from_rgb((rgb>>16)as u8,(rgb>>8)as u8,rgb as u8)
}
pub(super) fn base(ui:&Ui)->Color32 { color(ui,0xf3f4f6,0x17191d) }
pub(super) fn surface(ui:&Ui)->Color32 { color(ui,0xffffff,0x212429) }
pub(super) fn ink(ui:&Ui)->Color32 { color(ui,0x16181d,0xf1f2f4) }
pub(super) fn secondary(ui:&Ui)->Color32 { color(ui,0x5a606b,0xa3a9b4) }
/// Only for things that are on, sliders, focus and the landing spot.
/// Graphite on light surfaces, silver on dark ones.
pub(super) fn accent(ui:&Ui)->Color32 { crate::theme::control_accent(ui.visuals().dark_mode) }
pub(super) fn line(ui:&Ui)->Color32 { color(ui,0xe3e5e9,0x32363d) }
/// Outlines that have to be seen, at 3:1 or better against a surface.
pub(super) fn outline(ui:&Ui)->Color32 { color(ui,0x8a909b,0x6b717d) }
fn control(ui:&Ui)->Color32 { color(ui,0xe9ebef,0x343841) }
fn control_over(ui:&Ui)->Color32 { color(ui,0xdfe2e7,0x3f444e) }
fn control_down(ui:&Ui)->Color32 { color(ui,0xd2d6dd,0x2b2f36) }

/// Narrow windows put wide controls below their names.
pub(super) fn narrow(ui:&Ui)->bool { ui.ctx().screen_rect().width()<620.0 }

/// True while Windows asks apps not to animate.
pub(super) fn still()->bool { !crate::bar_layout::animations_enabled() }

pub(super) fn style(ui:&mut Ui){
    let text=ink(ui);
    let stroke=Stroke::new(1.0_f32,line(ui));
    let default=control(ui);
    let over=control_over(ui);
    let menu=surface(ui);
    let mark=accent(ui);
    let chosen=color(ui,0xd9dde3,0x434954);
    let s=ui.style_mut();
    s.spacing.item_spacing=vec2(6.0,0.0);
    s.spacing.button_padding=vec2(9.0,3.0);
    s.spacing.interact_size.y=32.0;
    s.spacing.scroll.bar_width=7.0;
    s.spacing.scroll.bar_outer_margin=3.0;
    s.visuals.override_text_color=Some(text);
    s.visuals.selection.bg_fill=chosen;
    s.visuals.selection.stroke=Stroke::new(1.0_f32,text);
    s.visuals.text_cursor.stroke=Stroke::new(1.5_f32,mark);
    s.visuals.window_fill=menu;
    s.visuals.window_stroke=stroke;
    s.visuals.menu_corner_radius=egui::CornerRadius::same(8);
    s.visuals.widgets.noninteractive.bg_stroke=stroke;
    for t in [egui::TextStyle::Body,egui::TextStyle::Button] {s.text_styles.insert(t,theme::font(14.0,W::Regular));}
    let widgets=&mut s.visuals.widgets;
    for (widget,col) in [(&mut widgets.inactive,default),(&mut widgets.hovered,over),(&mut widgets.active,over),(&mut widgets.open,over)]{
        widget.weak_bg_fill=col;
        widget.bg_fill=col;
        widget.fg_stroke=Stroke::new(1.0_f32,text);
        widget.bg_stroke=Stroke::NONE;
        widget.corner_radius=egui::CornerRadius::same(8);
        widget.expansion=0.0;
    }
    // Keyboard focus on standard controls uses the active style.
    widgets.active.bg_stroke=Stroke::new(2.0_f32,mark);
}

/// Pop-up menus live in their own area and do not inherit the window style.
pub(super) fn menu(ui:&mut Ui){
    style(ui);
    let over=color(ui,0xe8e8ec,0x48484d);
    ui.spacing_mut().item_spacing.y=2.0;
    let v=ui.visuals_mut();
    // Each entry takes the text colour of its own state.
    v.override_text_color=None;
    v.widgets.hovered.weak_bg_fill=over;
    v.widgets.active.weak_bg_fill=over;
    v.widgets.hovered.bg_stroke=Stroke::NONE;
    v.widgets.active.bg_stroke=Stroke::NONE;
}

/// Uses the line box rather than the glyph bounds, so labels with and
/// without descenders share one baseline.
fn text_top(at:f32,height:f32,size:f32)->f32 { at-height/2.0-size*0.05 }

/// Starts text on a physical pixel, also at 125% and 150% display scaling.
fn snap(ui:&Ui,at:Pos2)->Pos2 {
    let scale=ui.ctx().pixels_per_point();
    pos2((at.x*scale).round()/scale,(at.y*scale).round()/scale)
}

/// Wrapped small text with a fixed, slightly open line height.
fn wrapped(ui:&Ui,text:&str,size:f32,leading:f32,fill:Color32,width:f32)->std::sync::Arc<egui::Galley> {
    let mut job=egui::text::LayoutJob::simple(text.to_owned(),theme::font(size,W::Regular),fill,width);
    for section in &mut job.sections {section.format.line_height=Some(leading);}
    ui.fonts(|f|f.layout_job(job))
}

pub(super) fn label_at(ui:&Ui,at:Pos2,text:&str,size:f32,w:W,fill:Color32,center:bool) {
    let galley=ui.painter().layout_no_wrap(text.to_owned(),theme::font(size,w),fill);
    let x=at.x-if center{galley.size().x/2.0}else{0.0};
    let pos=snap(ui,pos2(x,text_top(at.y,galley.size().y,size)));
    ui.painter().galley(pos,galley,fill);
}

/// Single line, shortened with an ellipsis. Returns whether text was cut.
pub(super) fn label_fit(ui:&Ui,at:Pos2,text:&str,size:f32,fill:Color32,width:f32)->bool {
    let mut job=egui::text::LayoutJob::simple_singleline(text.to_owned(),theme::font(size,W::Regular),fill);
    job.wrap=egui::text::TextWrapping::truncate_at_width(width);
    let galley=ui.fonts(|f|f.layout_job(job));
    let cut=galley.elided;
    let pos=snap(ui,pos2(at.x,text_top(at.y,galley.size().y,size)));
    ui.painter().galley(pos,galley,fill);
    cut
}

pub(super) fn focus_ring(ui:&Ui,rect:Rect,radius:f32,response:&Response){
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.0),radius+1.0,Stroke::new(2.0_f32,accent(ui)),StrokeKind::Outside);
    }
}

#[derive(Clone)]
struct Reveal {
    title:String,
    at:f64,
    scrolled:bool,
}
fn reveal_id()->egui::Id { egui::Id::new("island-settings-reveal") }

/// Search results bring the matching row into view and tint it briefly.
pub(super) fn request_reveal(ctx:&egui::Context,title:&str){
    let at=ctx.input(|i|i.time);
    ctx.data_mut(|d|d.insert_temp(reveal_id(),Reveal{title:title.to_owned(),at,scrolled:false}));
}
/// Call after allocating a row and before painting its text.
pub(super) fn reveal(ui:&Ui,rect:Rect,title:&str){
    let Some(mut state)=ui.data(|d|d.get_temp::<Reveal>(reveal_id())) else {return;};
    let age=(ui.input(|i|i.time)-state.at) as f32;
    if age>1.6 {
        ui.data_mut(|d|d.remove::<Reveal>(reveal_id()));
        return;
    }
    if state.title!=title {return;}
    if !state.scrolled {
        state.scrolled=true;
        ui.scroll_to_rect(rect,Some(Align::Center));
        ui.data_mut(|d|d.insert_temp(reveal_id(),state));
    }
    let strength=if still(){1.0}else{(age/0.15).clamp(0.0,1.0)*((1.6-age)/0.6).clamp(0.0,1.0)};
    ui.painter().rect_filled(rect.expand2(vec2(8.0,-2.0)),8.0,color(ui,0xdfe2e7,0x383d46).gamma_multiply(strength));
    ui.ctx().request_repaint();
}

pub(super) fn title(ui:&mut Ui,text:&str){
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),52.0),Sense::hover());
    label_at(ui,pos2(r.left()+2.0,r.bottom()-17.0),text,15.0,W::Semibold,ink(ui),false);
}
pub(super) fn caption(ui:&mut Ui,text:&str) {
    let width=ui.available_width();
    let fill=secondary(ui);
    let galley=wrapped(ui,text,12.5,18.0,fill,(width-2.0*INSET).max(40.0));
    let (r,_)=ui.allocate_exact_size(vec2(width,galley.size().y+8.0),Sense::hover());
    ui.painter().galley(snap(ui,r.min+vec2(INSET,8.0)),galley,fill);
}
pub(super) fn group(ui:&mut Ui,add:impl FnOnce(&mut Ui)) -> Rect {
    let pane=egui::Frame::new().fill(surface(ui))
        .stroke(Stroke::new(1.0_f32,line(ui))).corner_radius(14.0)
        .inner_margin(egui::Margin::symmetric(16,1));
    pane.show(ui,|ui|{
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y=0.0;
        add(ui);
    }).response.rect
}
pub(super) fn divider(ui:&mut Ui){
    let (rect,_)=ui.allocate_exact_size(vec2(ui.available_width(),1.0),Sense::hover());
    ui.painter().hline(rect.x_range(),rect.center().y,Stroke::new(1.0_f32,line(ui)));
}

pub(super) fn row(ui:&mut Ui,title:&str,hint:&str,right:f32,add:impl FnOnce(&mut Ui)) -> Rect {
    let width=ui.available_width();
    let below=right>150.0 && narrow(ui);
    let right=if below{width}else{right.min(width*0.68)};
    let available=if below{width}else{(width-right-16.0).max(56.0)};
    let top=ui.painter().layout(title.to_owned(),theme::font(14.0,W::Regular),ink(ui),available);
    let bottom=(!hint.is_empty()).then(||wrapped(ui,hint,12.5,18.0,secondary(ui),available));
    let text_h=top.size().y+bottom.as_ref().map_or(0.0,|t|t.size().y+1.0);
    // Whole points keep every control on the pixel grid.
    let height=if below{text_h+60.0}else{(text_h+20.0).max(52.0)};
    let (rect,_)=ui.allocate_exact_size(vec2(width,height.round()),Sense::hover());
    reveal(ui,rect,title);
    let start=if below{rect.top()+10.0}else{rect.center().y-text_h/2.0-0.5};
    let origin=snap(ui,pos2(rect.left(),start));
    let y=origin.y+top.size().y+1.0;
    ui.painter().galley(origin,top,ink(ui));
    if let Some(more)=bottom { ui.painter().galley(snap(ui,pos2(origin.x,y)),more,secondary(ui)); }
    let region=if below{Rect::from_min_max(pos2(rect.left(),rect.bottom()-42.0),pos2(rect.right(),rect.bottom()-10.0))}
        else{Rect::from_min_max(pos2(rect.right()-right,rect.top()),rect.max)};
    let layout=if below{Layout::left_to_right(Align::Center)}else{Layout::right_to_left(Align::Center)};
    let mut child=ui.new_child(egui::UiBuilder::new().id_salt(("mac-row",title)).max_rect(region).layout(layout));
    add(&mut child);
    rect
}

pub(super) fn toggle(ui:&mut Ui,value:&mut bool,name:&str)->Response {
    let (hit,mut response)=ui.allocate_exact_size(vec2(44.0,32.0),Sense::click());
    if response.clicked(){*value=!*value;response.mark_changed();}
    response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::Checkbox,ui.is_enabled(),*value,name));
    let track=Rect::from_center_size(hit.center(),vec2(44.0,24.0));
    if *value {
        ui.painter().rect_filled(track,12.0,accent(ui));
    }else{
        // Off is a quiet, outlined track, so it never reads as a grey "on".
        ui.painter().rect_filled(track,12.0,if response.hovered(){control_over(ui)}else{control(ui)});
        ui.painter().rect_stroke(track,12.0,Stroke::new(1.5_f32,outline(ui)),StrokeKind::Inside);
    }
    focus_ring(ui,track,12.0,&response);
    // The place of the knob tells the state without the colour.
    let x=if *value{track.right()-12.0}else{track.left()+12.0};
    let knob=if *value{color(ui,0xffffff,0x17191d)}else{secondary(ui)};
    let size:f32=if *value{9.0}else{8.0};
    let radius=if response.is_pointer_button_down_on(){size-1.0}else{size};
    ui.painter().circle_filled(pos2(x,track.center().y),radius,knob);
    response
}
pub(super) fn toggle_row(ui:&mut Ui,title:&str,hint:&str,value:&mut bool)->bool {
    let mut change=false;
    row(ui,title,hint,44.0,|ui| {change=toggle(ui,value,title).changed();});
    change
}

/// `width` is a minimum. Longer translations widen the button.
pub(super) fn button(ui:&mut Ui,name:&str,width:f32)->Response {
    let text=ui.painter().layout_no_wrap(name.to_owned(),theme::font(14.0,W::Regular),ink(ui)).size().x;
    let (rect,response)=ui.allocate_exact_size(vec2(width.max((text+24.0).ceil()),32.0),Sense::click());
    let face=if response.is_pointer_button_down_on(){control_down(ui)}
        else if response.hovered(){control_over(ui)}else{control(ui)};
    ui.painter().rect_filled(rect,8.0,face);
    focus_ring(ui,rect,8.0,&response);
    label_at(ui,rect.center(),name,14.0,W::Regular,ink(ui),true);
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),name));
    response
}

pub(super) fn segmented<T:Copy+PartialEq>(ui:&mut Ui,value:&mut T,items:&[(T,&str)],desired:f32)->bool {
    let base=ui.id();
    segments(ui,value,items,desired,|i|base.with(("segment",i)))
}

/// A segmented control whose segments carry ids chosen by the caller.
pub(super) fn segments<T:Copy+PartialEq>(ui:&mut Ui,value:&mut T,items:&[(T,&str)],desired:f32,id_of:impl Fn(usize)->egui::Id)->bool {
    let count=items.len().max(1) as f32;
    let w=(desired*count).min(ui.available_width());
    let (r,_)=ui.allocate_exact_size(vec2(w,32.0),Sense::hover());
    let tile=w/count;
    let cell=|i:usize|Rect::from_min_size(r.min+vec2(i as f32*tile,0.0),vec2(tile,32.0));
    let mut changed=false;
    let mut responses=Vec::with_capacity(items.len());
    for (i,&(id,title)) in items.iter().enumerate(){
        let response=ui.interact(cell(i),id_of(i),Sense::click());
        if response.clicked() && id!=*value {*value=id;changed=true;}
        response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::RadioButton,ui.is_enabled(),id==*value,title));
        responses.push(response);
    }
    ui.painter().rect_filled(r,8.0,control(ui));
    // All segments share one size, reduced together when a label is too long.
    let roomy=items.iter().all(|item|ui.painter()
        .layout_no_wrap(item.1.to_owned(),theme::font(14.0,W::Regular),ink(ui)).size().x<=tile-10.0);
    let size=if roomy{14.0}else{12.5};
    for (i,(item,response)) in items.iter().zip(&responses).enumerate(){
        let face=cell(i).shrink(3.0);
        let selected=item.0==*value;
        if selected {
            ui.painter().rect_filled(face,5.0,color(ui,0xffffff,0x17191d));
            ui.painter().rect_stroke(face,5.0,Stroke::new(1.0_f32,outline(ui)),StrokeKind::Inside);
        }else if response.hovered(){
            ui.painter().rect_filled(face,5.0,if response.is_pointer_button_down_on(){control_down(ui)}else{control_over(ui)});
        }
        focus_ring(ui,face,5.0,response);
        label_at(ui,face.center(),item.1,size,W::Regular,ink(ui),true);
    }
    changed
}

/// The value column is fixed, so sliders in one card share both ends.
pub(super) fn slide(ui:&mut Ui,setting:&mut i32,min:i32,max:i32,step:i32,suffix:&str) {
    const VALUE:f32=44.0;
    let width=ui.available_width().min(196.0);
    let (r,_)=ui.allocate_exact_size(vec2(width,32.0),Sense::hover());
    let active=Rect::from_min_max(r.min,r.max-vec2(VALUE,0.0));
    let res=ui.interact(active,ui.id().with("slider"),Sense::click_and_drag());
    let track=Rect::from_center_size(active.center(),vec2((active.width()-18.0).max(35.0),4.0));
    if res.clicked()||res.dragged()||res.is_pointer_button_down_on() {
        if let Some(p)=res.interact_pointer_pos(){
            let frac=((p.x-track.left())/track.width()).clamp(0.0,1.0);
            *setting=(min+((max-min)as f32*frac/step as f32).round()as i32*step).clamp(min,max);
        }
    }
    if res.has_focus() {
        // Keeps the arrow keys on the slider instead of moving the focus.
        ui.memory_mut(|m|m.set_focus_lock_filter(res.id,egui::EventFilter{horizontal_arrows:true,..Default::default()}));
        if ui.input(|i|i.key_pressed(egui::Key::ArrowLeft)){*setting=(*setting-step).max(min);}
        if ui.input(|i|i.key_pressed(egui::Key::ArrowRight)){*setting=(*setting+step).min(max);}
    }
    let place=|value:i32|track.left()+track.width()*((value-min)as f32/(max-min)as f32).clamp(0.0,1.0);
    let center=pos2(place(*setting),track.center().y);
    let p=ui.painter();
    p.rect_filled(track,2.0,color(ui,0xd7d7dc,0x4e4e53));
    // Signed ranges fill from zero, which makes the offset direction clear.
    let origin=if min<0 {place(0)}else{track.left()};
    p.rect_filled(Rect::from_min_max(pos2(origin.min(center.x),track.top()),pos2(origin.max(center.x),track.bottom())),2.0,accent(ui));
    if min<0 {
        p.rect_filled(Rect::from_center_size(pos2(origin,track.center().y),vec2(2.0,9.0)),1.0,color(ui,0xb9b9c0,0x77777d));
    }
    let radius=if res.hovered()||res.dragged(){8.6}else{8.0};
    if res.has_focus() {p.circle_stroke(center,radius+2.5,Stroke::new(2.0_f32,accent(ui)));}
    p.circle_filled(center+vec2(0.0,1.0),radius+0.7,Color32::from_black_alpha(30));
    p.circle_filled(center,radius,if res.is_pointer_button_down_on(){Color32::from_gray(240)}else{Color32::WHITE});
    p.circle_stroke(center,radius,Stroke::new(1.0_f32,outline(ui)));
    let value=ui.painter().layout_no_wrap(format!("{}{}",*setting,suffix),theme::font(13.0,W::Regular),secondary(ui));
    let at=snap(ui,pos2(r.right()-value.size().x,text_top(r.center().y,value.size().y,13.0)));
    ui.painter().galley(at,value,secondary(ui));
}

/// Up and down chevrons over the default combo arrow, as on a pop-up button.
pub(super) fn popup_mark(ui:&Ui,combo:Rect){
    let tile=Rect::from_center_size(pos2(combo.right()-12.0,combo.center().y),vec2(17.0,17.0));
    ui.painter().rect_filled(tile,4.5,control(ui));
    for s in [-1.0_f32,1.0] {
        let tip=tile.center()+vec2(0.0,5.0*s);
        let points=vec![tip+vec2(-2.8,-2.7*s),tip,tip+vec2(2.8,-2.7*s)];
        ui.painter().add(egui::Shape::line(points,Stroke::new(1.3_f32,ink(ui))));
    }
}

/// Minus, the value in seconds, plus. A larger value shows lyrics earlier.
pub(super) fn time_control(ui:&mut Ui,delay:&mut i32) {
    let (r,_)=ui.allocate_exact_size(vec2(148.0,32.0),Sense::hover());
    let field=Rect::from_center_size(r.center(),vec2(76.0,32.0));
    let mut seconds=-*delay as f64/1000.0;
    let mut entry=ui.new_child(egui::UiBuilder::new().max_rect(field).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
    let well=surface(ui);
    {
        let v=entry.visuals_mut();
        v.extreme_bg_color=well;
        let w=&mut v.widgets;
        for widget in [&mut w.inactive,&mut w.hovered,&mut w.active,&mut w.open] {
            widget.weak_bg_fill=Color32::TRANSPARENT;
            widget.bg_fill=Color32::TRANSPARENT;
            widget.bg_stroke=Stroke::NONE;
        }
    }
    let drag=entry.add(egui::DragValue::new(&mut seconds).fixed_decimals(2).speed(0.05).range(-5.0..=5.0).suffix(crate::tr!(" 秒"," s")));
    if drag.changed(){*delay=(-1000.0*seconds).round() as i32;}
    let edge=if drag.hovered(){secondary(ui)}else{outline(ui)};
    ui.painter().rect_stroke(field,8.0,Stroke::new(1.0_f32,edge),StrokeKind::Inside);
    focus_ring(ui,field,8.0,&drag);

    for up in [false,true] {
        let x=if up{r.right()-16.0}else{r.left()+16.0};
        let rect=Rect::from_center_size(pos2(x,r.center().y),vec2(32.0,32.0));
        let res=ui.interact(rect,ui.id().with(("time",up)),Sense::click());
        let name=if up{crate::tr!("提前 0.05 秒","Earlier by 0.05 s")}else{crate::tr!("延后 0.05 秒","Later by 0.05 s")};
        res.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),name));
        let face=if res.is_pointer_button_down_on(){control_down(ui)}
            else if res.hovered(){control_over(ui)}else{control(ui)};
        ui.painter().rect_filled(rect,8.0,face);
        focus_ring(ui,rect,8.0,&res);
        let c=rect.center();
        let pen=Stroke::new(1.6_f32,ink(ui));
        ui.painter().line_segment([c-vec2(5.0,0.0),c+vec2(5.0,0.0)],pen);
        if up {ui.painter().line_segment([c-vec2(0.0,5.0),c+vec2(0.0,5.0)],pen);}
        if res.on_hover_text(name).clicked() {
            *delay=(*delay+if up{-50}else{50}).clamp(-5000,5000);
        }
    }
}
