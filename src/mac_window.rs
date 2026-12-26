//! Settings navigation: a light floating bar or a sidebar below the native Windows caption.
use super::*;
use super::mac::{self,color,focus_ring,ink,label_at,label_fit,request_reveal,secondary};
use egui::{pos2,vec2,Ui,Pos2,Stroke,StrokeKind,Sense};

/// The island keeps its place while the page scrolls below it.
const TOP:f32=16.0;
const BAR:f32=48.0;
const HEADER:f32=TOP+BAR+8.0;
/// Space between the island and its cells, and the width of an icon cell.
const PAD:f32=5.0;
const CELL:f32=44.0;
/// Reading width in wide and maximised windows.
const FORM_WIDTH:f32=720.0;
/// The order in the island, by page id.
const TABS:[usize;4]=[1,SETTINGS_TAB_APPEARANCE,SETTINGS_TAB_POSITION,0];

/// Blue for the current label only, readable on the grey selection.
fn blue_text(ui:&Ui)->Color32 {color(ui,0x005fc8,0x6bb8ff)}
/// A brighter blue for the sidebar symbols.
fn blue_icon(ui:&Ui)->Color32 {color(ui,0x0071e3,0x6bb8ff)}

#[derive(Clone,Default)]
struct History {
    back:Vec<usize>,
    forward:Vec<usize>,
}
impl History {
    fn visit(&mut self,tab:&mut usize,next:usize) {
        if *tab==next{return;}
        self.back.push(*tab);
        if self.back.len()>32 {self.back.remove(0);}
        self.forward.clear();
        *tab=next;
    }
    fn step(&mut self,tab:&mut usize,forward:bool) {
        let (src,dst)=if forward {(&mut self.forward,&mut self.back)}else{(&mut self.back,&mut self.forward)};
        if let Some(next)=src.pop(){dst.push(*tab);*tab=next;}
    }
}

/// A search result: a page, or one of its settings.
#[derive(Clone,Copy)]
struct Entry {
    tab:usize,
    setting:Option<&'static str>,
}

/// Row titles as shown on each page, followed by extra search words.
const SETTINGS:&[(usize,&str,&str,&str)]=&[
    (1,"在灵动岛显示音乐","Show music on the island","播放器 总开关 player artwork"),
    (1,"岛上歌词","Capsule lyrics","island"),
    (1,"展开时显示歌词","Expanded lyrics","滚动"),
    (1,"逐字高亮","Karaoke highlight","歌词 卡拉ok lyrics singing"),
    (1,"歌词加粗","Bold lyrics","粗体 常规 字重 字体 font weight regular"),
    (1,"自动校准歌词","Auto-sync lyrics","同步 对齐 补偿 automatic align calibrate correction"),
    (1,"时间偏移","Timing offset","歌词 同步 延迟 lyrics delay sync"),
    (1,"浏览器音乐","Browser music","浏览器媒体 网页 播放来源 media source"),
    (1,"音乐应用","Music apps","添加应用 播放来源 播放器 快捷入口 apple music player source"),
    (SETTINGS_TAB_APPEARANCE,"形状","Shape","外形 样式 胶囊 贴边 嵌入 任务栏 capsule pill notch embedded taskbar style"),
    (SETTINGS_TAB_APPEARANCE,"灵动岛配色","Island color","颜色 主题 皮肤 跟随封面 纯黑 纯白 album cover black white theme skin"),
    (SETTINGS_TAB_APPEARANCE,"整体大小","Size","缩放 尺寸 比例 自动 自适应 自定义 屏幕 scale auto adaptive custom"),
    (SETTINGS_TAB_APPEARANCE,"胶囊宽度","Capsule width","尺寸 size"),
    (SETTINGS_TAB_APPEARANCE,"快捷控制","Quick controls","上一首 下一首 播放 按钮 previous next transport"),
    (SETTINGS_TAB_APPEARANCE,"播放进度","Progress bar","进度条 seek"),
    // Listed after the bar itself, which stays the first match for its name.
    (SETTINGS_TAB_APPEARANCE,"进度条跟随封面","Match progress to artwork","播放进度 颜色 配色 专辑 progress bar color album cover"),
    (SETTINGS_TAB_APPEARANCE,"空闲时隐藏","Hide when idle","空闲隐藏 暂停 pause"),
    (SETTINGS_TAB_APPEARANCE,"导航布局","Navigation layout","顶部栏 左侧栏 侧边栏 顶栏 左栏 导航栏 选项卡 top bar sidebar tabs"),
    (SETTINGS_TAB_APPEARANCE,"设置窗口外观","Settings appearance","主题 浅色 深色 自动 theme light dark auto mode"),
    (SETTINGS_TAB_POSITION,"停靠位置","Dock position","顶部 底部 任务栏 置顶 top bottom taskbar placement"),
    (SETTINGS_TAB_POSITION,"左右两侧","Side edges","左侧 右侧 侧边 停靠 left right dock"),
    (SETTINGS_TAB_POSITION,"显示屏","Display","屏幕 显示器 主屏 跟随鼠标 monitor screen pointer"),
    (SETTINGS_TAB_POSITION,"水平位置","Offset","水平偏移 居中 horizontal center"),
    (SETTINGS_TAB_POSITION,"垂直位置","Vertical offset","垂直偏移 居中 高度 center height"),
    (SETTINGS_TAB_POSITION,"任务栏位置","Taskbar","左侧 托盘 spot"),
    (SETTINGS_TAB_POSITION,"展开方式","Open on","点击 悬停 click hover expand"),
    (0,"开机启动","Start with Windows","自启 登录启动 startup login"),
    (0,"全屏时隐藏","Hide in full screen","全屏隐藏 fullscreen"),
    (0,"游戏全屏防误触","Protect full-screen games","fullscreen hover"),
    (0,"界面语言","Language","简体中文 英文 chinese english"),
    (0,"关于","About","版本 许可证 作者 version license"),
];

struct Query {
    enter:bool,
    close:bool,
    /// Arrow keys pressed in the field, for walking through the results.
    step:i32,
}

enum Hit {
    Page(usize),
    Search,
    Layout,
}

/// The floating capsule: a soft shadow, a light fill and a fine edge.
fn shell(ui:&Ui,rect:Rect) {
    for (grow,alpha) in [(4.0_f32,4_u8),(2.5,6),(1.0,9)] {
        ui.painter().rect_filled(rect.expand(grow).translate(vec2(0.0,1.5)),0.5*BAR+grow,Color32::from_black_alpha(alpha));
    }
    ui.painter().rect_filled(rect,0.5*BAR,color(ui,0xfbfbfd,0x2a2d34));
    ui.painter().rect_stroke(rect,0.5*BAR,Stroke::new(1.0_f32,color(ui,0xdcdfe5,0x484d58)),StrokeKind::Inside);
}

/// A small window with a side pane, or with a bar at its top.
fn layout_icon(p:&egui::Painter,at:Pos2,top:bool,fill:Color32) {
    let r=Rect::from_center_size(at,vec2(20.0,16.0));
    let stroke=Stroke::new(1.5_f32,fill);
    p.rect_stroke(r,3.0,stroke,StrokeKind::Inside);
    if top {
        p.line_segment([r.min+vec2(4.5,4.5),pos2(r.right()-4.5,r.top()+4.5)],stroke);
    }else{
        p.line_segment([r.min+vec2(7.5,1.0),pos2(r.left()+7.5,r.bottom()-1.0)],stroke);
        for y in [4.5_f32,7.5] {
            p.line_segment([r.min+vec2(3.0,y),r.min+vec2(5.5,y)],Stroke::new(1.0_f32,fill));
        }
    }
}

/// The switch between both layouts. One id keeps the keyboard focus on it.
fn layout_toggle(ui:&Ui,rect:Rect,top:bool)->egui::Response {
    let name=if top{crate::tr!("切换到顶部栏","Switch to top bar")}else{crate::tr!("切换到左侧栏","Switch to sidebar")};
    let response=ui.interact(rect,egui::Id::new("island-layout-toggle"),Sense::click());
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,name));
    response.on_hover_text(name)
}

/// The island as a search field. Escape and the cross both leave the search.
fn search(ui:&mut Ui,region:Rect,id:egui::Id,query:&mut String)->Query {
    let mut step=0;
    if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown)){step+=1;}
    if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp)){step-=1;}
    let mut close=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
    shell(ui,region);
    let (text,hint,mark)=(ink(ui),secondary(ui),mac::accent(ui));
    let marked=color(ui,0xcfd3da,0x4a505b);
    let y=region.center().y;
    super::previews::search_icon(ui.painter(),pos2(region.left()+24.0,y),hint);
    let input=Rect::from_min_max(region.min+vec2(44.0,0.0),region.max-vec2(44.0,0.0));
    let mut child=ui.new_child(egui::UiBuilder::new().max_rect(input).layout(egui::Layout::left_to_right(egui::Align::Center)));
    {
        let v=child.visuals_mut();
        v.selection.bg_fill=marked;
        v.selection.stroke=Stroke::new(1.0_f32,text);
        v.text_cursor.stroke=Stroke::new(1.5_f32,mark);
    }
    let edit=child.add(egui::TextEdit::singleline(query).id(id).desired_width(input.width()).char_limit(96)
        .frame(false).margin(egui::Margin::ZERO).font(theme::font(14.0,W::Regular))
        .hint_text(egui::RichText::new(crate::tr!("搜索设置","Search settings")).color(hint)).text_color(text));
    if edit.has_focus() {
        ui.painter().rect_stroke(region,0.5*BAR,Stroke::new(2.0_f32,mark),StrokeKind::Inside);
    }
    let p=pos2(region.right()-24.0,y);
    let cross=ui.interact(Rect::from_center_size(p,vec2(34.0,34.0)),id.with("clear"),Sense::click());
    cross.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,crate::tr!("关闭搜索","Close search")));
    if cross.hovered() {ui.painter().circle_filled(p,17.0,color(ui,0xe9ebf0,0x3a3f49));}
    if cross.has_focus() {ui.painter().circle_stroke(p,16.0,Stroke::new(2.0_f32,mark));}
    for sign in [-1.0_f32,1.0] {
        let v=vec2(4.2,4.2*sign);
        ui.painter().line_segment([p-v,p+v],Stroke::new(1.6_f32,text));
    }
    if cross.on_hover_text(crate::tr!("关闭搜索","Close search")).clicked() {close=true;}
    // The icon and the padding belong to the field as well.
    if !close && ui.rect_contains_pointer(region) && ui.input(|i|i.pointer.primary_clicked()) {edit.request_focus();}
    Query{enter:edit.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)),close,step}
}

/// Cell widths from the real label widths, and the label size. All four names
/// always show: narrow windows tighten the gaps first, then the type.
/// Both sides keep 84 points free for the history buttons.
fn measure(ui:&Ui,space:f32)->([f32;4],f32) {
    let room=space-168.0-2.0*(CELL+PAD);
    let texts=|size:f32|TABS.map(|id|ui.painter()
        .layout_no_wrap(tab_name(id).to_owned(),theme::font(size,W::Regular),ink(ui)).size().x.ceil());
    let size=[14.0_f32,13.0].into_iter().find(|size|texts(*size).iter().sum::<f32>()+48.0<=room).unwrap_or(12.0);
    let text=texts(size);
    let gap=((room-text.iter().sum::<f32>())/4.0).floor().clamp(8.0,32.0);
    (text.map(|w|w+gap),size)
}

fn bar_width(widths:[f32;4])->f32 {
    widths.iter().sum::<f32>()+2.0*(CELL+PAD)
}

#[derive(Clone,Copy)]
struct Glide {
    from:[f32;2],
    to:[f32;2],
    at:f64,
}
impl Glide {
    fn value(&self,now:f64)->[f32;2] {
        let t=((now-self.at)/0.18).clamp(0.0,1.0) as f32;
        let ease=1.0-(1.0-t).powi(3);
        std::array::from_fn(|i|self.from[i]+(self.to[i]-self.from[i])*ease)
    }
}

/// The one signature motion: 180 ms ease-out. A new target takes over from
/// the current place. Without system animations it jumps to the target.
fn glide(ctx:&egui::Context,to:[f32;2])->[f32;2] {
    let id=egui::Id::new("island-nav-glide");
    let now=ctx.input(|i|i.time);
    let mut state=ctx.data(|d|d.get_temp::<Glide>(id)).unwrap_or(Glide{from:to,to,at:now-1.0});
    if state.to!=to {
        state=Glide{from:state.value(now),to,at:now};
        if mac::still() {state.from=to;}
    }
    ctx.data_mut(|d|d.insert_temp(id,state));
    if now-state.at<0.18 {ctx.request_repaint();}
    state.value(now)
}

/// The layout switch, four named pages and the search. Targets never move
/// under the pointer while the selection slides.
fn navigation(ui:&Ui,center:Pos2,tab:usize,widths:[f32;4],size:f32)->Option<Hit> {
    let half=0.5*BAR-PAD;
    let wide=bar_width(widths);
    let cell=|x:f32,w:f32|Rect::from_min_max(center+vec2(x,-half),center+vec2(x+w,half));
    let mut hit=None;
    let mut chosen=[0.0_f32;2];
    let mut responses=Vec::with_capacity(6);
    let mut x=-0.5*wide+PAD;
    let toggle=layout_toggle(ui,cell(x,CELL),false);
    if toggle.clicked() {hit=Some(Hit::Layout);}
    responses.push(toggle);
    x+=CELL;
    for (id,w) in TABS.into_iter().zip(widths) {
        if id==tab {chosen=[x,x+w];}
        let response=ui.interact(cell(x,w),egui::Id::new(("island-tab",id)),Sense::click());
        response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,true,id==tab,tab_name(id)));
        if response.clicked() {hit=Some(Hit::Page(id));}
        responses.push(response);
        x+=w;
    }
    let find=ui.interact(cell(x,CELL),egui::Id::new("island-open-search"),Sense::click());
    find.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,crate::tr!("搜索设置","Search settings")));
    if find.clicked() {hit=Some(Hit::Search);}
    responses.push(find.on_hover_text(crate::tr!("搜索设置 (Ctrl+F)","Search settings (Ctrl+F)")));

    let now=glide(ui.ctx(),chosen);
    shell(ui,Rect::from_center_size(center,vec2(wide,BAR)));
    for response in &responses {
        if response.hovered() {ui.painter().rect_filled(response.rect,half,color(ui,0xeff0f4,0x343842));}
    }
    let paint=|p:&egui::Painter,fill:Color32|{
        let mut x=center.x-0.5*wide+PAD+CELL;
        for (id,w) in TABS.into_iter().zip(widths) {
            let text=p.layout_no_wrap(tab_name(id).to_owned(),theme::font(size,W::Regular),fill);
            p.galley(pos2(x+0.5*(w-text.size().x),center.y-0.5*text.size().y-0.7),text,fill);
            x+=w;
        }
    };
    // Dark labels everywhere, blue ones only inside the moving selection.
    let mark=Rect::from_min_max(center+vec2(now[0],-half),center+vec2(now[1],half));
    paint(ui.painter(),ink(ui));
    ui.painter().rect_filled(mark,half,color(ui,0xe2e4ea,0x3a3f49));
    paint(&ui.painter().with_clip_rect(ui.clip_rect().intersect(mark)),blue_text(ui));
    let edge=0.5*wide-PAD-0.5*CELL;
    layout_icon(ui.painter(),pos2(center.x-edge,center.y),false,ink(ui));
    super::previews::search_icon(ui.painter(),pos2(center.x+edge,center.y),ink(ui));
    for response in &responses {
        if response.has_focus() {
            ui.painter().rect_stroke(response.rect,half,Stroke::new(2.0_f32,mac::accent(ui)),StrokeKind::Outside);
        }
    }
    hit
}

/// The page as one sheet on the window colour. Beside the sidebar its left
/// corners are round, with a fine edge at the top and left only. Below the top
/// bar it spans the window with a single edge. Returns the area inside the edge.
fn pane(ui:&Ui,rect:Rect,side:bool)->Rect {
    let scale=ui.ctx().pixels_per_point();
    let snap=|v:f32|(v*scale).round()/scale;
    let px=1.0/scale;
    let round=|r:u8|egui::CornerRadius{nw:r,ne:0,sw:r,se:0};
    let outer=Rect::from_min_max(pos2(snap(rect.left()),snap(rect.top())),rect.max);
    let inner=Rect::from_min_max(outer.min+vec2(if side{px}else{0.0},px),rect.max);
    let (large,small)=if side{(12_u8,(12.0-px).round() as u8)}else{(0,0)};
    // Two fills share the bottom, so the edge fades out in the lower corner.
    ui.painter().rect_filled(outer,round(large),color(ui,0xd3d9e3,0x32363d));
    ui.painter().rect_filled(inner,round(small),mac::base(ui));
    inner
}

/// Width of the sidebar when only its icons fit.
const RAIL:f32=72.0;

/// Sidebar width from the real label widths, and whether the labels show.
/// The page keeps at least 540 points before any label does.
fn side_width(ui:&Ui,space:f32)->(f32,bool) {
    let text=TABS.map(tab_name).into_iter().chain([crate::tr!("搜索","Search")])
        .map(|name|ui.painter().layout_no_wrap(name.to_owned(),theme::font(14.0,W::Semibold),ink(ui)).size().x)
        .fold(0.0_f32,f32::max);
    // About a quarter of the window, without growing endlessly when maximised.
    let full=(text.ceil()+76.0).max((0.25*space).round().clamp(180.0,280.0));
    if space-full>=540.0 {(full,true)}else{(RAIL,false)}
}

/// The same pages and search as the island, as a column in the window colours.
/// The history buttons sit above the first cell.
fn sidebar(ui:&Ui,rect:Rect,tab:usize,named:bool)->Option<Hit> {
    // The island starts at rest when the top bar comes back.
    ui.ctx().data_mut(|d|d.remove::<Glide>(egui::Id::new("island-nav-glide")));
    ui.painter().rect_filled(rect,0.0,color(ui,0xe6ebf3,0x1f232b));
    let mut hit=None;
    // Top right beside the history, or on its own line in the narrow column.
    let at=if named{pos2(rect.right()-27.0,rect.top()+35.0)}else{pos2(rect.center().x,rect.top()+75.0)};
    let round=Rect::from_center_size(at,vec2(34.0,34.0));
    let toggle=layout_toggle(ui,round,true);
    let fill=if toggle.hovered(){color(ui,0xffffff,0x434956)}else{color(ui,0xf6f8fb,0x323844)};
    ui.painter().circle_filled(at,17.0,fill);
    ui.painter().circle_stroke(at,16.5,Stroke::new(1.0_f32,color(ui,0xd3d9e3,0x4a515e)));
    focus_ring(ui,round,17.0,&toggle);
    layout_icon(ui.painter(),at,true,ink(ui));
    if toggle.clicked() {hit=Some(Hit::Layout);}
    let mut y=rect.top()+if named{66.0}else{102.0};
    for item in std::iter::once(None).chain(TABS.map(Some)) {
        let cell=Rect::from_min_size(pos2(rect.left()+10.0,y),vec2(rect.width()-20.0,40.0));
        y+=if item.is_none(){50.0}else{44.0};
        let id=match item {
            Some(page)=>egui::Id::new(("island-tab",page)),
            None=>egui::Id::new("island-open-search"),
        };
        let name=item.map_or(crate::tr!("搜索","Search"),tab_name);
        let picked=item==Some(tab);
        let response=ui.interact(cell,id,Sense::click());
        response.widget_info(||match item {
            Some(_)=>egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,true,picked,name),
            None=>egui::WidgetInfo::labeled(egui::WidgetType::Button,true,crate::tr!("搜索设置","Search settings")),
        });
        if picked {ui.painter().rect_filled(cell,20.0,color(ui,0xd0d5de,0x3a404c));}
        else if response.hovered() {ui.painter().rect_filled(cell,20.0,color(ui,0xdbe0e9,0x2c323c));}
        focus_ring(ui,cell,20.0,&response);
        let fill=blue_icon(ui);
        let at=pos2(if named{cell.left()+21.0}else{cell.center().x},cell.center().y);
        match item {
            Some(page)=>super::previews::page_icon(ui.painter(),at,page,fill),
            None=>super::previews::search_icon(ui.painter(),at,fill),
        }
        if named {
            let weight=if picked{W::Semibold}else{W::Regular};
            label_at(ui,pos2(cell.left()+42.0,at.y),name,14.0,weight,ink(ui),false);
        }
        if response.clicked() {hit=Some(item.map_or(Hit::Search,Hit::Page));}
        if item.is_none() {response.on_hover_text(crate::tr!("搜索设置 (Ctrl+F)","Search settings (Ctrl+F)"));}
        else if !named {response.on_hover_text(name);}
    }
    hit
}

/// Matches grouped by page. The picked line answers to Enter.
fn results(ui:&mut Ui,entries:&[Entry],pick:usize,follow:bool)->Option<Entry> {
    if entries.is_empty() {
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),150.0),Sense::hover());
        label_at(ui,pos2(r.center().x,r.top()+66.0),crate::tr!("没有找到相关设置","No matching settings"),15.0,W::Semibold,ink(ui),true);
        label_at(ui,pos2(r.center().x,r.top()+94.0),crate::tr!("换个词试试，例如“歌词”或“任务栏”。","Try another word, such as “lyrics” or “taskbar”."),12.5,W::Regular,secondary(ui),true);
        return None;
    }
    let mut chosen=None;
    ui.add_space(8.0);
    for (i,entry) in entries.iter().enumerate() {
        if i>0 && entry.setting.is_none() {ui.add_space(12.0);}
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),44.0),Sense::hover());
        let id=match entry.setting {
            Some(name)=>egui::Id::new(("island-hit",name)),
            // The island may still draw its own tabs in the frame that opens the search.
            None=>egui::Id::new(("island-search-page",entry.tab)),
        };
        let response=ui.interact(r,id,Sense::click());
        let picked=i==pick;
        if picked && follow {ui.scroll_to_rect(r,None);}
        if picked {ui.painter().rect_filled(r,8.0,color(ui,0xe1e4e9,0x323740));}
        else if response.hovered() {ui.painter().rect_filled(r,8.0,color(ui,0xe9ebef,0x25292f));}
        focus_ring(ui,r.shrink(3.0),6.0,&response);
        let name=entry.setting.unwrap_or_else(||tab_name(entry.tab));
        let at=pos2(r.left()+44.0,r.center().y);
        if entry.setting.is_some() {
            label_fit(ui,at,name,14.0,ink(ui),r.width()-56.0);
        }else{
            super::previews::page_icon(ui.painter(),pos2(r.left()+22.0,r.center().y),entry.tab,ink(ui));
            label_at(ui,at,name,15.0,W::Semibold,ink(ui),false);
        }
        response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,true,picked,name));
        if response.clicked() {chosen=Some(*entry);}
    }
    chosen
}

fn tab_name(id:usize)->&'static str {
    match id {
        1=>crate::tr!("音乐与歌词","Music & Lyrics"),
        SETTINGS_TAB_APPEARANCE=>crate::tr!("外形","Appearance"),
        SETTINGS_TAB_POSITION=>crate::tr!("位置","Position"),
        _=>crate::tr!("通用","General"),
    }
}
fn contains_all(terms:&str,q:&str)->bool {
    let terms=terms.to_lowercase();
    q.to_lowercase().split_whitespace().all(|word|terms.contains(word))
}
fn matches_query(tab:usize,q:&str)->bool {
    let terms=match tab {
        1=>"音乐与歌词 & 音乐 播放器 歌词 岛上 同步 自动校准 对齐 补偿 auto-sync automatic align calibrate correction 时间偏移 逐字高亮 歌词加粗 粗体 字重 浏览器媒体 播放来源 音乐应用 快捷入口 apple music lyrics player delay offset timing singing karaoke bold font weight browser apps",
        SETTINGS_TAB_APPEARANCE=>"外观 外形 形状 样式 胶囊 贴边 嵌入 配色 颜色 主题 跟随封面 纯黑 纯白 深色 浅色 自动 大小 胶囊宽度 进度条 快捷控制 空闲隐藏 appearance capsule shape style pill notch embedded color width size theme cover black white dark light scale controls idle progress",
        SETTINGS_TAB_POSITION=>"位置 停靠 置顶 显示屏 任务栏 屏幕 底部 顶部 水平偏移 垂直偏移 左侧 右侧 侧边 取消固定 拖动 left right side vertical unpin drag 托盘 展开方式 悬停 点击 position screen location placement display offset hover dock monitor top bottom taskbar click",
        _=>"通用 开机启动 自启 登录启动 全屏隐藏 游戏 防误触 关于 界面语言 版本 简体中文 英文 general startup login windows fullscreen games language about version english",
    };
    contains_all(terms,q)
}

fn arrow(ui:&Ui,center:Pos2,forward:bool,enabled:bool)->bool {
    let rect=Rect::from_center_size(center,vec2(32.0,32.0));
    let response=ui.interact(rect,egui::Id::new(("history-arrow",forward)),if enabled{Sense::click()}else{Sense::hover()});
    let name=if forward{crate::tr!("前进","Forward")}else{crate::tr!("后退","Back")};
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,enabled,name));
    if enabled && response.hovered() {
        let fill=if response.is_pointer_button_down_on(){color(ui,0xc9d0db,0x434956)}else{color(ui,0xd8dde6,0x343a45)};
        ui.painter().rect_filled(rect,8.0,fill);
    }
    focus_ring(ui,rect.shrink(2.0),6.0,&response);
    let fill=if enabled{ink(ui)}else{color(ui,0xb4b9c2,0x545a65)};
    let d=if forward{1.0}else{-1.0};
    super::previews::trace(ui.painter(),vec![center+vec2(-2.5*d,-5.0),center+vec2(2.5*d,0.0),center+vec2(-2.5*d,5.0)],fill);
    enabled && response.on_hover_text(name).clicked()
}

impl App {
    fn preferences_entries(&self)->Vec<Entry> {
        let query=self.settings_search.trim();
        let english=crate::tr!("zh","en")=="en";
        let mut entries=Vec::new();
        for tab in [1,SETTINGS_TAB_APPEARANCE,SETTINGS_TAB_POSITION,0] {
            if query.is_empty() {
                entries.push(Entry{tab,setting:None});
                continue;
            }
            let hits:Vec<Entry>=SETTINGS.iter().filter(|item|item.0==tab).filter(|item|{
                // Taskbar, side and top or bottom docking show different rows.
                match item.1 {
                    "任务栏位置"=>self.settings.in_taskbar(),
                    // Alone, the word taskbar means the place, not the shape.
                    "形状"=>!["任务栏","taskbar"].contains(&query.to_lowercase().as_str()),
                    "水平位置"=>!self.settings.in_taskbar() && !self.settings.dock.is_side(),
                    "垂直位置"=>!self.settings.in_taskbar() && self.settings.dock.is_side(),
                    // On their own these words mean an edge for the island.
                    "导航布局"=>!["顶部","左侧","侧边","top","side"].contains(&query.to_lowercase().as_str()),
                    _=>true,
                }
            }).filter(|item|contains_all(&format!("{} {} {}",item.1,item.2,item.3),query))
                .map(|item|Entry{tab,setting:Some(if english{item.2}else{item.1})}).collect();
            if !hits.is_empty() || matches_query(tab,query) {
                entries.push(Entry{tab,setting:None});
                entries.extend(hits);
            }
        }
        entries
    }

    pub(super) fn preferences_window(&mut self,ui:&mut Ui,startup:AutostartState) {
        let ctx=ui.ctx().clone();
        let frame=ui.max_rect();
        // Windows draws and manages the caption, resizing and Snap.
        // The caption uses the same colour, so both read as one surface.
        ui.painter().rect_filled(frame,0.0,crate::settings_theme::chrome(ui.visuals().dark_mode));
        if !TABS.contains(&self.settings_tab) {self.settings_tab=1;}
        let history=egui::Id::new("island-settings-history");
        let mut nav=ctx.data(|d|d.get_temp::<History>(history)).unwrap_or_default();
        let open_id=egui::Id::new("island-search-open");
        let pick_id=egui::Id::new("island-search-pick");
        let mut open=ctx.data(|d|d.get_temp::<bool>(open_id)).unwrap_or(false) || !self.settings_search.is_empty();
        let field=ui.make_persistent_id("island-search");
        if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::F)) {
            open=true;
            ctx.memory_mut(|m|m.request_focus(field));
        }

        // A search borrows the top bar, then the sidebar returns.
        let side=self.settings.player.settings_sidebar && !open;
        let (rail,named)=if side{side_width(ui,frame.width())}else{(0.0,false)};
        let area=Rect::from_min_max(pos2(frame.left()+rail,frame.top()),frame.max);
        let sheet=pane(ui,Rect::from_min_max(pos2(area.left(),frame.top()+if side{0.0}else{HEADER}),frame.max),side);
        let content_w=(area.width()-if side{32.0}else{40.0}).min(FORM_WIDTH);
        let left=(area.center().x-0.5*content_w).round();
        let center=pos2(frame.center().x.round(),frame.top()+TOP+0.5*BAR);
        let (widths,size)=measure(ui,frame.width());
        let mut wide=bar_width(widths);
        let mut enter=false;
        let mut step=0;
        if open {
            wide=wide.max(420.0).min(frame.width()-180.0).max(220.0);
            let query=search(ui,Rect::from_center_size(center,vec2(wide,BAR)),field,&mut self.settings_search);
            enter=query.enter;
            step=query.step;
            if query.close {
                self.settings_search.clear();
                open=false;
                ctx.request_repaint();
            }
        }else{
            let hit=if side {
                let column=Rect::from_min_max(frame.min,pos2(area.left(),frame.bottom()));
                sidebar(ui,column,self.settings_tab,named)
            }else{navigation(ui,center,self.settings_tab,widths,size)};
            match hit {
                Some(Hit::Page(tab))=>{
                    nav.visit(&mut self.settings_tab,tab);
                    ctx.request_repaint();
                }
                Some(Hit::Layout)=>{
                    // The host saves the setting. The page stays where it is.
                    self.settings.player.settings_sidebar=!self.settings.player.settings_sidebar;
                    ctx.request_repaint();
                }
                Some(Hit::Search)=>{
                    open=true;
                    ctx.memory_mut(|m|m.request_focus(field));
                    ctx.request_repaint();
                }
                None=>{}
            }
        }

        // Quiet history buttons beside the island, on the edge of the column.
        // With the sidebar they sit at its top, level with the page title.
        let (start,level)=if side {(frame.left()+if named{10.0}else{3.0},frame.top()+35.0)}
            else{(left.min(center.x-0.5*wide-76.0).max(frame.left()+8.0),center.y)};
        for next in [false,true] {
            let allowed=if next{!nav.forward.is_empty()}else{!nav.back.is_empty()};
            let shortcut=ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT,if next{egui::Key::ArrowRight}else{egui::Key::ArrowLeft}))
                || ctx.input(|i|i.pointer.button_pressed(if next{egui::PointerButton::Extra2}else{egui::PointerButton::Extra1}));
            let at=pos2(start+16.0+if next{34.0}else{0.0},level);
            if arrow(ui,at,next,allowed) || (shortcut && allowed) {
                nav.step(&mut self.settings_tab,next);
                self.settings_search.clear();
                open=false;
                ctx.request_repaint();
            }
        }

        let entries=if open{self.preferences_entries()}else{Vec::new()};
        let mut pick=0;
        // Scrolls only when the pick moves, so the wheel stays free otherwise.
        let mut follow=step!=0;
        if open {
            let query=self.settings_search.trim().to_owned();
            let stored=ctx.data(|d|d.get_temp::<(String,usize)>(pick_id)).filter(|state|state.0==query);
            // Nothing stored means a new query or a search that just opened.
            follow|=stored.is_none();
            pick=stored.map_or_else(||{
                if query.is_empty() {entries.iter().position(|entry|entry.tab==self.settings_tab).unwrap_or(0)}
                // Prefers the first matching row over the page that holds it.
                else{usize::from(entries.get(1).is_some_and(|entry|entry.setting.is_some()))}
            },|state|state.1);
            pick=(pick as i32+step).clamp(0,entries.len().saturating_sub(1) as i32) as usize;
            ctx.data_mut(|d|d.insert_temp(pick_id,(query,pick)));
        }
        let mut chosen=if enter && open {entries.get(pick).copied()}else{None};

        // The scroll area spans the window: the wheel works in the margins and
        // the scroll bar stays at the window edge.
        let tab=self.settings_tab;
        let page=if open{usize::MAX}else{tab};
        let view=Rect::from_min_max(pos2(area.left(),frame.top()+if side{0.0}else{HEADER}),frame.max);
        let mut content=ui.new_child(egui::UiBuilder::new().id_salt(("panel",page)).max_rect(view).layout(egui::Layout::top_down(egui::Align::Min)));
        let clip=view.intersect(ui.clip_rect());
        // Scrolled content stays inside the fine edge of the sheet.
        let clip=clip.intersect(sheet);
        content.set_clip_rect(clip);
        egui::ScrollArea::vertical().id_salt(("island-scroll",page)).auto_shrink([false,false])
            .show(&mut content,|ui|{
                let origin=ui.cursor().min;
                let form=Rect::from_min_size(pos2(left,origin.y),vec2(content_w,10_000.0));
                let mut body=ui.new_child(egui::UiBuilder::new().id_salt("form").max_rect(form).layout(egui::Layout::top_down(egui::Align::Min)));
                if open {
                    if let Some(entry)=results(&mut body,&entries,pick,follow) {chosen=Some(entry);}
                }else{
                    if side {body.add_space(8.0);}
                    let (head,_)=body.allocate_exact_size(vec2(content_w,56.0),Sense::hover());
                    label_at(&body,pos2(head.left()+2.0,head.top()+27.0),tab_name(tab),24.0,W::Semibold,ink(&body),false);
                    match tab {
                        1=>self.settings_playback(&mut body),
                        SETTINGS_TAB_APPEARANCE=>self.settings_music_appearance(&mut body),
                        SETTINGS_TAB_POSITION=>self.settings_music_position(&mut body),
                        _=>self.settings_music_general(&mut body,startup),
                    }
                }
                // Room below the last group, so it never touches the window.
                let end=pos2(left+content_w,body.min_rect().bottom()+28.0);
                ui.allocate_rect(Rect::from_min_max(origin,end),Sense::hover());
            });
        if let Some(entry)=chosen {
            nav.visit(&mut self.settings_tab,entry.tab);
            if let Some(name)=entry.setting {request_reveal(&ctx,name);}
            self.settings_search.clear();
            open=false;
            ctx.request_repaint();
        }
        // The native close button hides the window before this frame is drawn.
        // The next opening starts from the plain navigation.
        if !self.settings_open {
            self.settings_search.clear();
            open=false;
            ctx.memory_mut(|m|m.surrender_focus(field));
            egui::TextEdit::store_state(&ctx,field,Default::default());
        }
        ctx.data_mut(|d|{
            d.insert_temp(history,nav);
            if open {
                d.insert_temp(open_id,true);
            }else{
                d.remove::<bool>(open_id);
                d.remove::<(String,usize)>(pick_id);
            }
        });
    }
}
