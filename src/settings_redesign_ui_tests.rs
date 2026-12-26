use super::*;
struct SettingsSearchUi {
    pref_hits:std::collections::HashMap<egui::Id,Rect>,
    close_requested:bool,
    h: H,
    size: [u32; 2],
    scale: f32,
    rendered_scale: f32,
    ime: Option<egui::output::IMEOutput>,
    preview: Option<(std::path::PathBuf, crate::preview_raster::Raster)>,
}

impl SettingsSearchUi {

    fn at_size(language: crate::locale::Language, theme: crate::settings_theme::SettingsTheme, size: [u32; 2]) -> Self {
        let mut h = H::new();
        crate::locale::set(language);
        h.app.settings.language = language;
        h.app.settings.settings_theme = theme;
        h.app.open_settings();
        h.ctx.set_embed_viewports(false);
        let preview = std::env::var_os("DYNAMIC_ISLAND_SETTINGS_SEARCH_PREVIEW").map(|path| {
            (path.into(), crate::preview_raster::Raster::new(size[0] as usize, size[1] as usize))
        });
        let mut ui = Self {
            pref_hits:Default::default(),
            close_requested:false,
            h, size, scale: 1.0, rendered_scale: 1.0, ime: None, preview };
        for _ in 0..3 { ui.frame(vec![]); }
        ui
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.h.t += 1.0 / 60.0;
        let time = self.h.t;
        let size = self.size;
        let scale = self.scale;
        let output = std::sync::Arc::new(Mutex::new(None));
        let capture = output.clone();
        let hits = std::sync::Arc::new(Mutex::new(std::collections::HashMap::new()));
        let targets = hits.clone();
        let closing=std::mem::take(&mut self.close_requested);
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            let raw = egui::RawInput {
                time: Some(time), viewport_id: id, events: events.clone(),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32))),
                viewports: std::iter::once((id, egui::ViewportInfo {
                    events:if closing {vec![egui::ViewportEvent::Close]} else {vec![]},
                    native_pixels_per_point: Some(scale), ..Default::default()
                })).collect(),
                ..Default::default()
            };
            *capture.lock().unwrap() = Some(ctx.run(raw, |ctx| {
                (viewport.viewport_ui_cb)(ctx);
                {
                    // Ask the settings child viewport for actual hit targets.
                    let mut rects=targets.lock().unwrap();
                    rects.clear();
                    for id in [1_usize,crate::extras::SETTINGS_TAB_APPEARANCE,crate::extras::SETTINGS_TAB_POSITION,0]
                        .map(|n|egui::Id::new(("island-tab",n))).into_iter()
                        .chain([false,true].map(|v|egui::Id::new(("history-arrow",v))))
                        .chain([0usize,1].map(|n|egui::Id::new(("island-settings-layout",n))))
                        .chain((0usize..4).map(|n|egui::Id::new(("island-display",n))))
                        .chain((0usize..3).map(|n|egui::Id::new(("preview",1_u8,n))))
                        .chain([egui::Id::new("island-layout-toggle"),egui::Id::new("island-taskbar-drag"),egui::Id::new("island-floating-drag")])
                        .chain([egui::Id::new("island-open-search"),egui::Id::new(("island-hit","时间偏移")),egui::Id::new("island-offset-drag")]){
                        if let Some(r)=ctx.read_response(id){rects.insert(id,r.interact_rect);}
                    }
                }
            }));
        });
        let root = self.h.ctx.run(egui::RawInput { time: Some(time), ..Default::default() },
            |ctx| self.h.app.settings_ui(ctx, false));
        let Some(child) = output.lock().unwrap().take() else {
            assert!(!self.h.app.settings_open, "设置打开时应绘制子视口");
            self.ime = None;
            self.h.shapes.clear();
            return;
        };
        if let Some((_, raster)) = &mut self.preview {
            raster.update_textures(&root.textures_delta);
            raster.update_textures(&child.textures_delta);
            raster.free_textures(&root.textures_delta);
            raster.free_textures(&child.textures_delta);
        }
        {self.pref_hits=hits.lock().unwrap().clone();}
        self.rendered_scale = child.pixels_per_point;
        self.ime = child.platform_output.ime;
        self.h.shapes = child.shapes;
    }

    fn text_where(&self, label: &str, visible: impl Fn(Pos2) -> bool) -> Option<Pos2> {
        self.h.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                let rect = text.visual_bounding_rect();
                (visible(rect.center()) && shape.clip_rect.contains_rect(rect))
                    .then_some(rect.center())
            }
            _ => None,
        })
    }

    fn click_at(&mut self, pos: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }]);
        }
        self.frame(vec![]);
    }

    fn capture(&mut self, name: &str) {
        if let Some((path, raster)) = &mut self.preview {
            let scale=self.rendered_scale;
            let primitives = self.h.ctx.tessellate(self.h.shapes.clone(),scale);
            raster.w=(self.size[0] as f32*scale).round() as usize;
            raster.h=(self.size[1] as f32*scale).round() as usize;
            raster.buf.resize(raster.w*raster.h,[0.;4]);
            raster.buf.fill([0.0, 0.0, 0.0, 1.0]);
            raster.draw(&primitives,scale);
            let mut rgba = Vec::new();
            raster.to_rgba8(&mut rgba);
            image::save_buffer(path.join(name), &rgba, raster.w as u32, raster.h as u32, image::ColorType::Rgba8).unwrap();
        }
    }
}
impl SettingsSearchUi {
    // Match visible text anywhere inside the current viewport. The redesigned
    // single-column settings have no sidebar cutoff.
    fn pref_label(&self,name:&str) -> Option<Pos2> {
        self.text_where(name,|_|true)
    }
    fn pref_hit(&self,id:egui::Id)->Rect{
        let r=*self.pref_hits.get(&id).unwrap_or_else(||panic!("settings control {id:?} unavailable"));
        assert!(r.is_positive() && r.left()>=0.0 && r.right()<=self.size[0] as f32+0.5 && r.bottom()<=self.size[1] as f32+0.5,"clipped {id:?}: {r:?}");
        r
    }
    fn pref_tab(&mut self,id:usize) {
        let r=self.pref_hit(egui::Id::new(("island-tab",id)));
        self.click_at(r.center());
        self.settle_prefs();
        assert_eq!(self.h.app.settings_tab,id);
    }
    fn settle_prefs(&mut self){
        for _ in 0..18 {self.frame(vec![]);}
    }
    fn pref_scroll(&mut self,name:&str){
        let focus=egui::pos2(self.size[0] as f32 *0.7, self.size[1] as f32 *0.77);
        for _ in 0..14 {
            if self.pref_label(name).is_some(){return;}
            self.frame(vec![egui::Event::PointerMoved(focus),egui::Event::MouseWheel{
                unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-115.0),modifiers:egui::Modifiers::NONE}]);
            for _ in 0..25{self.frame(vec![]);}
        }
        panic!("missing after scrolling {name}");
    }
    fn pref_toggle(&self,heading:&str)->Rect{
        let label=self.pref_label(heading).unwrap_or_else(||panic!("no label {heading}"));
        self.h.shapes.iter().find_map(|s|match &s.shape{
            egui::Shape::Rect(r) if (31.0..=44.0).contains(&r.rect.width()) && (18.0..=26.0).contains(&r.rect.height())
                && r.rect.left()>label.x && (r.rect.center().y-label.y).abs()<14.0
                && s.clip_rect.contains_rect(r.rect)=>Some(r.rect),
            _=>None,
        }).expect("switch next to music label")
    }
    fn pref_text_rect(&self,prefix:&str)->Rect{
        self.h.shapes.iter().find_map(|s|match &s.shape{
            egui::Shape::Text(t) if t.galley.text().starts_with(prefix) &&
                s.clip_rect.contains_rect(t.visual_bounding_rect())=>Some(t.visual_bounding_rect()),
            _=>None
        }).unwrap_or_else(||panic!("text not fully visible: {prefix}"))
    }
}

#[test]
fn music_island_settings_appearance_navigation_and_persistence() {
    use crate::locale::Language::Chinese;
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (theme,size,mode) in [(Light,[690,560],"light"),(Dark,[600,450],"dark")] {
        let mut ui=SettingsSearchUi::at_size(Chinese,theme,size);
        ui.h.app.settings_tab=1;
        for _ in 0..9 {ui.frame(vec![]);}
        ui.capture(&format!("settings-{mode}.png"));
        let version = format!("版本 {}",crate::APP_VERSION);
        for (i,tab) in [1_usize,crate::extras::SETTINGS_TAB_APPEARANCE,crate::extras::SETTINGS_TAB_POSITION,0].into_iter().enumerate(){
            let r=ui.pref_hit(egui::Id::new(("island-tab",tab)));
            assert!(r.height()>=28.0 && r.width()>=28.0);
            if i==0 {assert!(r.center().y<85.0);}
        }
        for label in ["插件","日程","邮件","旧版功能","待办与置物","页面管理"] {assert!(ui.pref_label(label).is_none(),"{label}");}
        let find_switch=|ui:&SettingsSearchUi|ui.pref_toggle("在灵动岛显示音乐").center();
        let previous=ui.h.app.settings.lyric_delay_ms;
        for enabled in [false,true] {
            ui.click_at(find_switch(&ui));
            for _ in 0..9 {ui.frame(vec![]);}
            assert_eq!(ui.h.app.settings.player.enabled,enabled);
            assert_eq!(crate::model::Settings::load().player.enabled,enabled);
            assert_eq!(previous,ui.h.app.settings.lyric_delay_ms);
        }
        for (tab,file) in [(crate::extras::SETTINGS_TAB_APPEARANCE,"appearance"),(crate::extras::SETTINGS_TAB_POSITION,"position"),(0,"general")] {
            ui.pref_tab(tab);
            ui.capture(&format!("{file}-{mode}.png"));
            if tab==crate::extras::SETTINGS_TAB_APPEARANCE {
                let title="进度条跟随封面";
                ui.pref_scroll(title);
                ui.capture(&format!("artwork-switch-{mode}.png"));
                let player=&ui.h.app.settings.player;
                let before=(player.album_color,player.progress,player.progress_album_color);
                for value in [!before.2,before.2] {
                    let at=ui.pref_toggle(title).center();
                    ui.click_at(at);
                    ui.settle_prefs();
                    let saved=crate::model::Settings::load().player;
                    assert_eq!((saved.album_color,saved.progress,saved.progress_album_color),(before.0,before.1,value));
                }
            }
        }
        ui.pref_scroll(&version);
        assert!(ui.pref_label(&version).is_some(),"about {mode}");
    }
}

#[test]
fn music_island_macos_navigation_search_and_native_settings() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Light,Dark};
    use crate::extras::{SETTINGS_TAB_APPEARANCE as APPEARANCE, SETTINGS_TAB_POSITION as POSITION};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut prefs=SettingsSearchUi::at_size(Chinese,Light,[774,590]);
    let settle=|p:&mut SettingsSearchUi|{for _ in 0..5 {p.frame(vec![]);}};
    prefs.pref_tab(POSITION);
    settle(&mut prefs);
    assert_eq!(prefs.h.app.settings_tab,POSITION);
    let click_body=|p:&mut SettingsSearchUi,name:&str|{
        p.pref_scroll(name);
        let center=p.pref_label(name).unwrap_or_else(|| panic!("missing {name}"));
        p.click_at(center);settle(p);
    };
    click_body(&mut prefs,"左侧");
    assert!(prefs.h.app.settings.dock==crate::model::Dock::Left);
    prefs.capture("position-side.png");
    click_body(&mut prefs,"右侧");
    assert!(prefs.h.app.settings.dock==crate::model::Dock::Right);
    click_body(&mut prefs,"任务栏");
    assert!(prefs.h.app.settings.in_taskbar());
    prefs.capture("position-taskbar.png");
    click_body(&mut prefs,"顶部");
    assert!(prefs.h.app.settings.dock==crate::model::Dock::Top && !prefs.h.app.settings.in_taskbar());
    assert!(prefs.pref_label("胶囊").is_none() && prefs.pref_label("贴边").is_none());
    let nav=|ui:&mut SettingsSearchUi,fwd:bool| {
        // The header belongs to the child viewport. Its hit rectangles are
        // not registered on the root player's egui Context.
        ui.click_at(ui.pref_hit(egui::Id::new(("history-arrow",fwd))).center());ui.settle_prefs();
    };
    nav(&mut prefs,false);
    assert_eq!(prefs.h.app.settings_tab,1);
    nav(&mut prefs,true);
    assert_eq!(prefs.h.app.settings_tab,POSITION);
    prefs.click_at(prefs.pref_hit(egui::Id::new("island-open-search")).center());
    prefs.frame(vec![egui::Event::Text("封面".into())]);
    settle(&mut prefs);
    prefs.capture("search.png");
    assert!(prefs.pref_label("外形").is_some() && prefs.pref_label("通用").is_none());
    prefs.click_at(prefs.pref_label("外形").unwrap());
    settle(&mut prefs);
    assert_eq!(prefs.h.app.settings_tab,APPEARANCE);
    assert!(prefs.h.app.settings_search.is_empty());
    click_body(&mut prefs,"胶囊");
    assert!(prefs.h.app.settings.island_shape==crate::model::IslandShape::Pill);
    click_body(&mut prefs,"纯白");
    assert!(prefs.h.app.settings.skin==crate::model::Skin::Cream && !prefs.h.app.settings.player.album_color);
    click_body(&mut prefs,"深色");
    assert_eq!(prefs.h.app.settings.settings_theme,Dark);
    prefs.capture("theme-changed.png");
    prefs.pref_tab(1);
    prefs.pref_scroll("0.35 秒");
    prefs.capture("offset-probe.png");
    let y=prefs.pref_label("时间偏移").expect("time offset").y;
    let field=prefs.text_where("0.35 秒",|p|p.x>350.0).expect("timing field");
    {
        let mut steps:Vec<_>=prefs.h.shapes.iter().filter_map(|s|match &s.shape {
            egui::Shape::Rect(r) if r.rect.size()==egui::vec2(32.0,32.0) && (r.rect.center().y-field.y).abs()<4.0 =>Some(r.rect.center()),
            _=>None,
        }).collect();
        steps.sort_by(|a,b|a.x.total_cmp(&b.x));
        let down=*steps.first().expect("visible minus button");
        let up=*steps.last().expect("visible plus button");
        assert!(down.x<field.x && up.x>field.x);
        prefs.click_at(up);
        assert_eq!(prefs.h.app.settings.lyric_delay_ms,-400);
        prefs.click_at(down);
        assert_eq!(prefs.h.app.settings.lyric_delay_ms,-350);
    }
    assert!((65.0..590.0).contains(&y));
    drop(prefs);
    let mut en=SettingsSearchUi::at_size(English,Light,[630,480]);
    for (tab,id) in [("Music",1),("Appearance",APPEARANCE),("Position",POSITION),("General",0)] {
        en.pref_tab(id);
        settle(&mut en);
        assert_eq!(en.h.app.settings_tab,id);
        en.capture(&format!("en-{tab}.png"));
    }
    let version = format!("Version {}",crate::APP_VERSION);
    en.pref_scroll(&version);
    assert!(en.pref_label(&version).is_some());
    crate::locale::set(Chinese);
}

#[test]
fn music_island_stage_respects_edge_offset_and_limits() {
    use crate::locale::Language::{Chinese,English};
    use crate::model::{Dock,IslandShape,ISLAND_SIZE_MIN,ISLAND_SIZE_MAX};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    use crate::extras::SETTINGS_TAB_APPEARANCE;
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (lang,theme,size,caption) in [(Chinese,Dark,[600,450],"正在播放"),(English,Light,[690,560],"Now Playing")] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,size);
        ui.h.app.settings_tab=SETTINGS_TAB_APPEARANCE;
        let mut upper=None;
        for (dock,offset,width,scale,progress) in [
            (Dock::Top,-100,200,ISLAND_SIZE_MIN,false),
            (Dock::Bottom,100,400,ISLAND_SIZE_MAX,true),
        ] {
            ui.h.app.settings_tab=SETTINGS_TAB_APPEARANCE;
            let s=&mut ui.h.app.settings;
            s.taskbar=false;
            s.dock=dock;
            s.island_shape=IslandShape::Notch;
            s.island_offset=offset;
            s.island_size_auto=false;
            s.island_size=scale;
            s.player.bar_width=width;
            s.player.progress=progress;
            for _ in 0..22 {ui.frame(vec![]);}
            let text=ui.pref_label(caption).expect("stage caption");
            assert!(text.x>14.0 && text.x<size[0] as f32-14.0 && text.y>65.0 && text.y<size[1] as f32-14.0,"{text:?}");
            ui.capture(&format!("stage-{}-{}.png",size[0],if progress{"bottom"}else{"top"}));
            // Shape & size use a centred stage. Verify actual offsets in the
            // interactive screen diagram where they can now be adjusted.
            ui.pref_tab(crate::extras::SETTINGS_TAB_POSITION);
            let spot=ui.pref_hit(egui::Id::new("island-offset-drag")).center();
            if dock==Dock::Top {upper=Some((text,spot));}
            else {
                let (top,first)=upper.unwrap();
                assert!(text.y>top.y+20.0 && spot.y>first.y+20.0 && spot.x>first.x+50.0,"{top:?} {first:?} -> {text:?} {spot:?}");
            }
            assert_eq!(ui.h.app.settings.island_size,scale);
            assert_eq!(ui.h.app.settings.island_offset,offset);
            if dock==Dock::Bottom {
                let button=|pos,pressed|egui::Event::PointerButton{
                    pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE
                };
                ui.frame(vec![egui::Event::PointerMoved(spot)]);
                ui.frame(vec![button(spot,true)]);
                let end=spot-egui::vec2(40.0,0.0);
                for delta in [5.0,14.0,40.0] {
                    ui.frame(vec![egui::Event::PointerMoved(spot-egui::vec2(delta,0.0))]);
                }
                ui.frame(vec![button(end,false)]);
                ui.settle_prefs();
                let moved=ui.h.app.settings.island_offset;
                assert!(moved<offset && moved>0,"drag from {spot:?} to {end:?} yielded {moved}");
                assert_eq!(crate::model::Settings::load().island_offset,moved);
                // Both languages must map the same enum to the same side.
                use crate::model::TaskbarSpot;
                ui.h.app.settings.taskbar=true;
                for side in [TaskbarSpot::Left,TaskbarSpot::Tray] {
                    ui.h.app.settings.taskbar_spot=side;
                    ui.settle_prefs();
                    let mark=ui.h.shapes.iter().find_map(|s|match &s.shape{
                        egui::Shape::Rect(r) if (7.0..=15.0).contains(&r.rect.height())
                            && (5.1..5.4).contains(&r.rect.aspect_ratio()) && s.clip_rect.contains_rect(r.rect)=>Some(r.rect.center()),
                        _=>None
                    }).expect("taskbar marker");
                    assert_eq!(mark.x>size[0] as f32*0.5,side==TaskbarSpot::Tray);
                }
            }
        }
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_album_card_keeps_titles_and_master_actions_apart() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let cover=super::music_island::sample_album();
    for (lang,theme,size,file,heading,open) in [
        (Chinese,Light,[690,560],"music-album-light","在灵动岛显示音乐","展开播放器"),
        (Chinese,Dark,[600,450],"music-album-dark","在灵动岛显示音乐","展开播放器"),
        (English,Light,[600,450],"music-album-en","Show music on the island","Expand player"),
    ] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,size);
        ui.h.app.settings_tab=1;
        ui.h.app.settings.player.enabled=true;
        ui.h.app.media.title="晚风经过的海岸".into();
        ui.h.app.media.artist="林屿".into();
        let texture=ui.h.ctx.load_texture("synthetic-music",cover.clone(),egui::TextureOptions::LINEAR);
        ui.h.app.music_artwork=Some((cover.clone(),texture));
        for _ in 0..12 {ui.frame(vec![]);}
        ui.capture(&format!("{file}.png"));
        let label=ui.pref_text_rect(heading);
        let song=ui.pref_text_rect("晚风经过的海岸");
        let artist=ui.pref_text_rect("林屿");
        let action=ui.pref_text_rect(open);
        let toggle=ui.pref_toggle(heading);
        let controls=[label,song,artist,action,toggle];
        for (i,r) in controls.iter().enumerate(){
            for other in &controls[i+1..]{assert!(!r.intersects(*other),"{r:?} overlaps {other:?}");}
        }
        ui.h.app.media.title="The light at the very end of the shoreline ".repeat(6);
        ui.h.app.media.artist.clear();
        for _ in 0..3 {ui.frame(vec![]);}
        let title=ui.pref_text_rect("The light");
        assert!(title.right()<size[0] as f32-12.0 && !title.intersects(action) && !title.intersects(toggle));
        ui.click_at(toggle.center());
        for _ in 0..14 {ui.frame(vec![]);}
        assert!(!ui.h.app.settings.player.enabled && ui.h.app.settings_open);
        assert!(ui.h.shapes.iter().all(|s|!matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("The light"))));
        if size[0]==690 {ui.capture("music-off.png");}
        ui.click_at(toggle.center());
        for _ in 0..6 {ui.frame(vec![]);}
        assert!(ui.h.app.settings.player.enabled);
        ui.click_at(action.center());
        assert!(!ui.h.app.settings_open);
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_shapes_move_to_appearance_at_native_dpi_and_persist() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    use crate::model::{Settings,IslandMusic,IslandShape,Dock};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let legacy:IslandMusic=serde_json::from_str(r#"{"bar_width":300}"#).unwrap();
    assert_eq!(legacy.capsule_width(),320);
    let migrated:IslandMusic=serde_json::from_str(r#"{"round_capsule":false,"bar_width":300}"#).unwrap();
    assert_eq!(migrated.capsule_width(),320);
    assert!(!migrated.hide_cover && !serde_json::to_string(&migrated).unwrap().contains("round_capsule"));
    for (lang,theme,size,scale,labels,name,on_bar) in [
        (Chinese,Light,[690,560],1.5,["胶囊","贴边"],"appearance-150.png",false),
        (Chinese,Dark,[690,560],1.25,["胶囊","嵌入"],"appearance-125.png",true),
        (English,Light,[600,450],1.0,["Pill","Notch"],"appearance-en.png",false)
    ] {
        let mut prefs=SettingsSearchUi::at_size(lang,theme,size);
        prefs.scale=scale;
        prefs.h.app.settings_tab=crate::extras::SETTINGS_TAB_APPEARANCE;
        let s=&mut prefs.h.app.settings;
        s.player=legacy.clone();
        s.dock=if on_bar{Dock::Bottom}else{Dock::Top};
        s.taskbar=on_bar;
        s.taskbar_pill=false;
        s.island_shape=IslandShape::Notch;
        for _ in 0..15 {prefs.frame(vec![]);}
        assert!(prefs.h.app.settings.island_shape==IslandShape::Notch && !prefs.h.app.settings.taskbar_pill);
        assert_eq!(prefs.rendered_scale,scale);
        for index in [0,1,0] {
            prefs.pref_scroll(labels[index]);
            let center=prefs.pref_label(labels[index]).expect("both shape choices must be reachable");
            prefs.click_at(center);
            for _ in 0..14 {prefs.frame(vec![]);}
            let s=&prefs.h.app.settings;
            let pill=index==0;
            assert_eq!(s.player.bar_width,300);
            assert_eq!(s.player.capsule_width(),320);
            assert_eq!(s.in_taskbar(),on_bar);
            assert_eq!(if on_bar {s.taskbar_pill}else{s.island_shape==IslandShape::Pill},pill);
            let saved=Settings::load();
            assert_eq!(saved.taskbar_pill,s.taskbar_pill);
            assert_eq!(saved.island_shape,s.island_shape);
            assert!(prefs.pref_label("圆角矩形").is_none() && prefs.pref_label("Rounded rectangle").is_none());
            assert_eq!(saved.player.bar_width,300);
        }
        prefs.capture(name);
        prefs.h.app.settings_tab=1;
        for _ in 0..12 {prefs.frame(vec![]);}
        prefs.capture(&name.replace("appearance","settings"));
    }
}

#[test]
fn music_island_settings_navigation_layout_roundtrip() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    use crate::extras::{SETTINGS_TAB_APPEARANCE as APPEARANCE,SETTINGS_TAB_POSITION as POSITION};
    use crate::model::{Settings,IslandMusic};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let legacy:IslandMusic=serde_json::from_str(r#"{"round_capsule":true,"bar_width":304}"#).unwrap();
    assert!(!legacy.settings_sidebar && legacy.capsule_width()==324);
    let tab=|id:usize|egui::Id::new(("island-tab",id));
    let layout=|id:usize|egui::Id::new(("island-settings-layout",id));
    let key=|key,modifiers|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers};
    let art=super::music_island::sample_album();
    for (lang,theme,size,scale,tag) in [
        (Chinese,Light,[774,590],1.5,"day"),
        (Chinese,Dark,[880,640],1.25,"night"),
        (English,Light,[600,450],1.0,"compact"),
        (English,Dark,[720,520],1.0,"medium"),
    ] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,size);
        ui.scale=scale;
        ui.h.app.settings_tab=APPEARANCE;
        ui.h.app.settings.player=legacy.clone();
        ui.h.app.media.title="晚风经过的海岸".into();
        ui.h.app.media.artist="林屿".into();
        let texture=ui.h.ctx.load_texture("layout-album",art.clone(),egui::TextureOptions::LINEAR);
        ui.h.app.music_artwork=Some((art.clone(),texture));
        let dock=ui.h.app.settings.dock;
        let heading=if lang==English{"Navigation layout"}else{"导航布局"};
        let choice=if lang==English{"Sidebar"}else{"左侧栏"};
        ui.settle_prefs();
        assert!((ui.pref_hit(tab(1)).center().y-ui.pref_hit(tab(0)).center().y).abs()<2.);
        ui.pref_scroll(choice);
        assert!(ui.pref_label(heading).is_some());
        ui.capture(&format!("prefs-{tag}-layout-top.png"));
        let side=ui.pref_hit(layout(1));
        assert!(side.contains(ui.pref_label(choice).unwrap()));
        ui.click_at(side.center());
        ui.settle_prefs();
        assert!(ui.h.app.settings.player.settings_sidebar && Settings::load().player.settings_sidebar);
        assert_eq!(ui.h.app.settings_tab,APPEARANCE);
        ui.capture(&format!("prefs-{tag}-layout-side.png"));
        for (n,label) in [(1,"music"),(POSITION,"position"),(0,"general")] {
            ui.pref_tab(n);
            let mut last=0.;
            for target in [1,APPEARANCE,POSITION,0] {
                let r=ui.pref_hit(tab(target));
                assert!(r.height()>=27. && r.top()>=last && r.right()<size[0] as f32*0.36,
                    "{tag} invalid side tab {r:?}");
                last=r.bottom();
            }
            assert_eq!(ui.rendered_scale,scale);
            ui.capture(&format!("prefs-{tag}-sidebar-{label}.png"));
        }
        ui.frame(vec![key(egui::Key::ArrowLeft,egui::Modifiers::ALT)]);
        ui.settle_prefs();
        assert_eq!(ui.h.app.settings_tab,POSITION);
        ui.frame(vec![key(egui::Key::ArrowRight,egui::Modifiers::ALT)]);
        ui.settle_prefs();
        assert_eq!(ui.h.app.settings_tab,0);
        ui.click_at(ui.pref_hit(egui::Id::new("island-open-search")).center());
        ui.frame(vec![]);
        ui.frame(vec![egui::Event::Text(heading.into())]);
        ui.settle_prefs();
        assert_eq!(ui.h.app.settings_search,heading);
        ui.frame(vec![key(egui::Key::Enter,egui::Modifiers::NONE)]);
        ui.settle_prefs();
        assert!(ui.h.app.settings_search.is_empty() && ui.h.app.settings_tab==APPEARANCE);
        assert!(ui.pref_label(heading).is_some());
        ui.capture(&format!("prefs-{tag}-layout-search.png"));
        let top=ui.pref_hit(layout(0));
        ui.click_at(top.center());
        ui.settle_prefs();
        let restored=Settings::load();
        assert!(!ui.h.app.settings.player.settings_sidebar && !restored.player.settings_sidebar);
        assert!(restored.dock==dock && restored.player.capsule_width()==324 && restored.player.bar_width==304);
        assert_eq!(ui.h.app.settings_tab,APPEARANCE);
        // Verify the one-click switches, not just the appearance preference.
        ui.pref_tab(1);
        for (sidebar,name) in [(false,"top"),(true,"left")] {
            let switch=ui.pref_hit(egui::Id::new("island-layout-toggle"));
            let search=ui.pref_hit(egui::Id::new("island-open-search"));
            assert!(switch.width()>=26. && switch.height()>=26.);
            assert!(!switch.shrink(0.5).intersects(search));
            for id in [1,APPEARANCE,POSITION,0].map(tab).into_iter()
                .chain([false,true].map(|b|egui::Id::new(("history-arrow",b)))) {
                let r=ui.pref_hit(id);
                assert!(!switch.shrink(0.5).intersects(r) && !r.shrink(0.5).intersects(search),
                    "{tag} {name} navigation overlap {switch:?} {r:?} {search:?}");
            }
            if !sidebar {assert!(switch.right()<=ui.pref_hit(tab(1)).left()+0.1);}
            else {assert!(switch.bottom()<=ui.pref_hit(tab(1)).top()+0.1);}
            ui.capture(&format!("nav-{tag}-{name}.png"));
            ui.click_at(switch.center());
            ui.settle_prefs();
            assert_eq!(ui.h.app.settings_tab,1);
            assert_eq!(ui.h.app.settings.player.settings_sidebar,!sidebar);
            assert_eq!(Settings::load().player.settings_sidebar,!sidebar);
            if !sidebar {
                ui.close_requested=true;
                ui.frame(vec![]);
                assert!(!ui.h.app.settings_open);
                ui.frame(vec![]);
                ui.h.app.open_settings();
                ui.settle_prefs();
                ui.pref_tab(1);
                assert!(ui.h.app.settings.player.settings_sidebar);
            }
        }
        assert!((ui.pref_hit(tab(1)).center().y-ui.pref_hit(tab(0)).center().y).abs()<2.);
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_settings_gallery_and_navigation_responsive() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    use crate::extras::{SETTINGS_TAB_APPEARANCE as APPEARANCE,SETTINGS_TAB_POSITION as POSITION};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let cover=super::music_island::sample_album();
    for (lang,theme,size,scale,tag) in [
        (Chinese,Light,[774,590],1.5,"day"),
        (Chinese,Dark,[880,640],1.5,"night"),
        (English,Dark,[600,450],1.25,"compact"),
        (English,Light,[720,520],1.0,"boundary"),
    ] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,size);
        ui.h.app.settings_tab=1;
        ui.h.app.settings.player.enabled=true;
        ui.h.app.media.title="晚风经过的海岸".into();
        ui.h.app.media.artist="林屿".into();
        let texture=ui.h.ctx.load_texture("demo-artwork",cover.clone(),egui::TextureOptions::LINEAR);
        ui.h.app.music_artwork=Some((cover.clone(),texture));
        ui.scale=scale;
        ui.settle_prefs();
        let mut previous=None;
        for (tab,name) in [(1_usize,"music"),(APPEARANCE,"appearance"),(POSITION,"position"),(0,"general")] {
            ui.pref_tab(tab);
            assert_eq!(ui.rendered_scale,scale);
            let mut slots=Vec::new();
            for id in [1_usize,APPEARANCE,POSITION,0].map(|n|egui::Id::new(("island-tab",n))).into_iter()
                .chain([egui::Id::new("island-open-search")]){
                let hit=ui.pref_hit(id);
                for other in &slots {assert!(!hit.shrink(0.5).intersects(*other),"{tag} overlapping tabs on {name}");}
                slots.push(hit);
            }
            let top=slots[0].top();
            if let Some(old)=previous {assert_eq!(old,top,"{tag} unstable header");}
            previous=Some(top);
            ui.capture(&format!("prefs-{tag}-{name}.png"));
        }
        let key=|key,modifiers|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers};
        ui.frame(vec![key(egui::Key::F,egui::Modifiers::COMMAND)]);
        ui.frame(vec![]);
        let term=if lang==English{"timing"}else{"时间偏移"};
        ui.frame(vec![egui::Event::Text(term.into())]);
        ui.settle_prefs();
        assert_eq!(ui.h.app.settings_search,term);
        ui.capture(&format!("prefs-{tag}-search.png"));
        ui.frame(vec![key(egui::Key::Escape,egui::Modifiers::NONE)]);
        ui.settle_prefs();
        assert!(ui.h.app.settings_search.is_empty());
        assert_eq!(ui.h.app.settings_tab,0);
        ui.frame(vec![key(egui::Key::F,egui::Modifiers::COMMAND)]);
        ui.frame(vec![]);
        ui.frame(vec![egui::Event::Text(term.into())]);
        ui.settle_prefs();
        ui.frame(vec![key(egui::Key::Enter,egui::Modifiers::NONE)]);
        ui.settle_prefs();
        assert!(ui.h.app.settings_search.is_empty());
        assert_eq!(ui.h.app.settings_tab,1);
        let row=if lang==English{"Timing offset"}else{"时间偏移"};
        ui.capture(&format!("prefs-{tag}-jump.png"));
        assert!(ui.pref_label(row).is_some(),"{tag}: Enter must reveal {row}");
        if tag=="compact" {
            // Keep the first match in sight even if a previous search was
            // scrolled to the bottom of the smallest supported viewport.
            ui.click_at(ui.pref_hit(egui::Id::new("island-open-search")).center());
            ui.frame(vec![egui::Event::Text("a".into())]);
            ui.settle_prefs();
            let first="Show music on the island";
            assert!(ui.pref_label(first).is_some());
            let focus=egui::pos2(300.0,300.0);
            ui.frame(vec![egui::Event::PointerMoved(focus),egui::Event::MouseWheel{
                unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-1500.0),modifiers:egui::Modifiers::NONE}]);
            for _ in 0..48 {ui.frame(vec![]);}
            assert!(ui.pref_label(first).is_none(),"manual scroll must remain usable");
            ui.frame(vec![key(egui::Key::Backspace,egui::Modifiers::NONE),egui::Event::Text("e".into())]);
            for _ in 0..48 {ui.frame(vec![]);}
            assert_eq!(ui.h.app.settings_search,"e");
            assert!(ui.pref_label(first).is_some(),"a new query must reveal its selected match");
            ui.close_requested=true;
            ui.frame(vec![]);
            assert!(!ui.h.app.settings_open);
            ui.frame(vec![]);
            ui.h.app.open_settings();
            ui.settle_prefs();
            assert!(ui.h.app.settings_search.is_empty());
            ui.pref_hit(egui::Id::new("island-open-search"));
        }
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_bold_lyrics_independent_toggle_and_preview() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (lang,theme,label,tag) in [(Chinese,Dark,"歌词加粗","dark"),(English,Light,"Bold lyrics","light")] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,[690,560]);
        ui.h.app.settings_tab=1;
        ui.h.app.settings.player.enabled=true;
        ui.h.app.settings.player.highlight=false;
        ui.h.app.settings.island_lyrics=true;
        ui.settle_prefs();
        ui.pref_scroll(label);
        let before=ui.h.app.settings.player.bold_lyrics;
        for bold in [!before,before] {
            let at=ui.pref_toggle(label).center();
            ui.click_at(at);
            ui.settle_prefs();
            let player=crate::model::Settings::load().player;
            assert_eq!(player.bold_lyrics,bold);
            assert!(!player.highlight);
            ui.capture(&format!("weight-switch-{tag}-{bold}.png"));
        }
    }
}

#[test]
fn music_island_auto_sync_toggle_independent_of_highlight_and_manual_value() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Dark,Light};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (lang,theme,label,time,tag) in [
        (Chinese,Light,"自动校准歌词","时间偏移","zh"),
        (English,Dark,"Auto-sync lyrics","Timing offset","en")
    ] {
        let mut ui=SettingsSearchUi::at_size(lang,theme,[690,560]);
        ui.h.app.settings_tab=1;
        ui.h.app.settings.player.enabled=true;
        ui.h.app.settings.player.highlight=false;
        ui.h.app.settings.player.auto_lyric_sync=true;
        ui.h.app.settings.island_lyrics=true;
        ui.h.app.settings.lyric_delay_ms=-50;
        ui.settle_prefs();
        ui.pref_scroll(time);
        ui.settle_prefs();
        for correction in [None,Some(-160),Some(190)] {
            ui.h.app.ly.sync.correction=correction;
            ui.settle_prefs();
            let row=ui.pref_toggle(label);
            assert!(row.bottom()<ui.pref_label(time).unwrap().y);
            if let Some(correction)=correction {
                let number=format!("{:.2}",f64::from(correction.abs())/1000.);
                assert!(ui.h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(&number))));
            }
            ui.capture(&format!("auto-sync-{tag}-{}.png",correction.unwrap_or(0)));
        }
        for on in [false,true] {
            let at=ui.pref_toggle(label).center();
            ui.click_at(at);
            ui.settle_prefs();
            let settings=crate::model::Settings::load();
            assert_eq!(settings.player.auto_lyric_sync,on);
            assert!(!settings.player.highlight);
            assert_eq!(settings.lyric_delay_ms,-50);
            if !on {assert_eq!(ui.h.app.lyric_sync_adjustment_ms(),None);}
        }
    }
    crate::locale::set(Chinese);
}

#[test]
fn music_island_real_dual_display_map_drags_across_negative_coordinates_and_mixed_dpi(){
    use crate::display_layout::{Bounds,Display};
    use crate::model::{Settings,Dock};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut prefs=SettingsSearchUi::at_size(crate::locale::Language::Chinese,crate::settings_theme::SettingsTheme::Light,[770,625]);
    let display=|id:&str,primary:bool,b:Bounds,dpi:u32|Display{id:id.into(),label:id.into(),primary,dpi,bounds:b,
        work:Bounds{bottom:b.bottom-60,..b},auto_bottom:0,refresh_millihertz:60000};
    let main=Bounds{left:0,top:0,right:2560,bottom:1600};
    for (b,file) in [
        (Bounds{left:-1440,top:-320,right:0,bottom:2240},"two-monitors.png"),
        (Bounds{left:320,top:-1080,right:2240,bottom:0},"stacked-monitors.png")] {
        prefs.h.app.displays=vec![display("main",true,main,144),display("other",false,b,96)];
        prefs.h.app.settings.display_id=crate::follow_display::FOLLOW_CURSOR.into();
        prefs.pref_tab(crate::extras::SETTINGS_TAB_POSITION);
        prefs.settle_prefs();
        let one=prefs.pref_hit(egui::Id::new(("island-display",0usize)));
        let two=prefs.pref_hit(egui::Id::new(("island-display",1usize)));
        assert!(one.is_positive() && two.is_positive());
        if b.left<0 {assert!(two.center().x<one.left());}else{assert!(two.center().y<one.top());}
        let from=one.center_top()+egui::vec2(0.,6.);
        let dest=two.left_center()+egui::vec2(5.,0.);
        let press=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        prefs.frame(vec![egui::Event::PointerMoved(from),press(from,true)]);
        prefs.frame(vec![egui::Event::PointerMoved(from+egui::vec2(14.,0.))]);
        prefs.frame(vec![egui::Event::PointerMoved(dest)]);
        prefs.frame(vec![egui::Event::PointerMoved(dest),press(dest,false)]);
        prefs.settle_prefs();
        assert_eq!(prefs.h.app.settings.display_id,"other");
        assert_eq!(Settings::load().display_id,"other");
        assert_eq!(prefs.h.app.settings.dock,Dock::Left);
        prefs.capture(file);
        prefs.click_at(one.center_bottom()-egui::vec2(0.,5.));
        prefs.settle_prefs();
        let restored=Settings::load();
        assert!(restored.in_taskbar() && restored.display_id=="main");
        assert!((restored.taskbar_spot.fraction().unwrap()-0.5).abs()<0.03);
    }
}

#[test]
fn music_island_preview_follows_taskbar_grab_and_cover_setting(){
    use crate::model::{Settings,Dock,TaskbarSpot};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (theme,size,tag) in [(crate::settings_theme::SettingsTheme::Light,[760,630],"light"),
            (crate::settings_theme::SettingsTheme::Dark,[600,450],"dark")] {
        let mut ui=SettingsSearchUi::at_size(crate::locale::Language::Chinese,theme,size);
        ui.h.app.settings.dock=Dock::Bottom;
        ui.h.app.settings.taskbar=true;
        ui.h.app.settings.taskbar_pill=true;
        ui.h.app.settings.taskbar_spot=TaskbarSpot::Left;
        ui.h.app.settings.player.hide_cover=false;
        ui.h.app.settings_tab=crate::extras::SETTINGS_TAB_POSITION;
        ui.settle_prefs();
        let id=egui::Id::new("island-taskbar-drag");
        let start=ui.pref_hit(id).center();
        ui.click_at(start);
        ui.settle_prefs();
        assert!(ui.h.app.settings.taskbar_spot==TaskbarSpot::Left);
        let down=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let grab=start+egui::vec2(10.,0.);
        let end=grab+egui::vec2(74.,0.);
        ui.frame(vec![egui::Event::PointerMoved(grab),down(grab,true)]);
        ui.frame(vec![egui::Event::PointerMoved(grab+egui::vec2(14.,0.))]);
        ui.frame(vec![egui::Event::PointerMoved(end),down(end,false)]);
        ui.settle_prefs();
        let moved=ui.pref_hit(id).center();
        assert!((moved.x-start.x-74.).abs()<2.,"marker {start:?} -> {moved:?}");
        assert!(Settings::load().taskbar_spot.fraction().is_some());
        ui.capture(&format!("taskbar-drag-{tag}.png"));
        ui.pref_tab(crate::extras::SETTINGS_TAB_APPEARANCE);
        ui.h.app.settings.player.hide_cover=true;
        ui.settle_prefs();
        let y=ui.pref_label("正在播放").unwrap().y;
        let tint=ui.pref_toggle("进度条跟随封面").center();
        assert!(y<tint.y && tint.y<size[1] as f32);
        let before=ui.h.app.settings.player.progress_album_color;
        ui.click_at(tint);
        ui.settle_prefs();
        let s=Settings::load();
        assert!(s.player.hide_cover && s.player.progress_album_color!=before);
        assert_eq!(s.taskbar_spot.fraction(),ui.h.app.settings.taskbar_spot.fraction());
        ui.capture(&format!("appearance-hidden-{tag}.png"));
    }
}

#[test]
fn floating_settings_map_tracks_grip_and_returns_to_the_selected_edge() {
    use crate::model::{Dock, Settings};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (theme,size,tag) in [(crate::settings_theme::SettingsTheme::Light,[760,630],"light"),
            (crate::settings_theme::SettingsTheme::Dark,[600,450],"dark")] {
        let mut ui=SettingsSearchUi::at_size(crate::locale::Language::Chinese,theme,size);
        ui.h.app.settings.dock=Dock::Top;
        ui.h.app.settings.taskbar=false;
        ui.h.app.settings.island_offset=0;
        let saved=Some([4300,5700]);
        ui.h.app.settings.player.floating_position=saved;
        ui.h.app.settings_tab=crate::extras::SETTINGS_TAB_POSITION;
        ui.settle_prefs();
        let id=egui::Id::new("island-floating-drag");
        let start=ui.pref_hit(id).center();
        let grab=start+egui::vec2(7.,2.);
        ui.click_at(grab);
        ui.settle_prefs();
        assert_eq!(ui.h.app.settings.player.floating_position,saved);
        let down=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let move_by=egui::vec2(24.,-13.);
        ui.frame(vec![egui::Event::PointerMoved(grab),down(grab,true)]);
        ui.frame(vec![egui::Event::PointerMoved(grab+move_by*0.5)]);
        ui.frame(vec![egui::Event::PointerMoved(grab+move_by),down(grab+move_by,false)]);
        ui.settle_prefs();
        let moved=ui.pref_hit(id).center();
        assert!((moved-start-move_by).length()<1.5,"{start:?} -> {moved:?}");
        assert!(ui.h.app.floating());
        assert_eq!(Settings::load().player.floating_position,ui.h.app.settings.player.floating_position);
        ui.capture(&format!("floating-position-{tag}.png"));
        for (n,dock,bar) in [(0_usize,Dock::Top,false),(1,Dock::Bottom,false),(2,Dock::Bottom,true)] {
            ui.h.app.settings.dock=Dock::Top;
            ui.h.app.settings.taskbar=false;
            ui.h.app.settings.player.floating_position=saved;
            ui.settle_prefs();
            assert!(ui.h.app.floating());
            let at=ui.pref_hit(egui::Id::new(("preview",1_u8,n))).center();
            ui.click_at(at);
            ui.settle_prefs();
            assert!(!ui.h.app.floating() && ui.h.app.settings.dock==dock);
            assert_eq!(ui.h.app.settings.in_taskbar(),bar);
            assert!(Settings::load().player.floating_position.is_none());
        }
    }
}

#[path = "music_source_ui_tests.rs"]
mod music_sources;


#[cfg(windows)]
#[test]
fn music_settings_caption_and_navigation_share_the_original_palette_at_every_scale() {
    use crate::locale::Language::{Chinese,English};
    use crate::settings_theme::SettingsTheme::{Light,Dark};
    use egui::Color32;
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (theme,tag,edge,base) in [
        (Light,"light",Color32::from_rgb(0xd3,0xd9,0xe3),Color32::from_rgb(0xf3,0xf4,0xf6)),
        (Dark,"dark",Color32::from_rgb(0x32,0x36,0x3d),Color32::from_rgb(0x17,0x19,0x1d)),
    ] {
        let chrome=crate::settings_theme::chrome(theme==Dark);
        for scale in [1.0,1.25,1.5,1.75,2.0] {
            let narrow=scale==1.25 || scale==2.0;
            let size=if narrow {[600,450]} else {[774,590]};
            let mut ui=SettingsSearchUi::at_size(if narrow {English}else{Chinese},theme,size);
            ui.scale=scale;
            ui.h.app.settings_tab=crate::extras::SETTINGS_TAB_POSITION;
            let far=egui::pos2(size[0] as f32,size[1] as f32);
            // Switch back and forth on the same viewport, including the icon-only rail.
            for side in [true,false] {
                ui.h.app.settings.player.settings_sidebar=side;
                for _ in 0..4 {ui.frame(Vec::new());}
                assert_eq!(ui.rendered_scale,scale);
                let full=ui.h.shapes.iter().filter_map(|s|match &s.shape {
                    egui::Shape::Rect(r) if r.rect.max==far => Some(r),
                    _=>None,
                }).collect::<Vec<_>>();
                let layer=|colour| *full.iter().find(|r|r.fill==colour)
                    .unwrap_or_else(||panic!("Missing {colour:?} at {scale}x, side={side}, theme={tag}"));
                let rail=layer(chrome);
                assert_eq!(rail.rect.min,Pos2::ZERO);
                let outer=layer(edge);
                let inner=layer(base);
                let boundary=if side {if narrow {72.0} else {194.0}} else {0.0};
                let expected_x=(boundary*scale).round();
                assert!((outer.rect.left()*scale-expected_x).abs()<0.01);
                assert_eq!(outer.rect.top()==0.0,side);
                let inset=(inner.rect.min-outer.rect.min)*scale;
                assert!((inset.x-if side{1.0}else{0.0}).abs()<0.01 && (inset.y-1.0).abs()<0.01);
                let radius=if side {12} else {0};
                assert_eq!(outer.corner_radius,egui::CornerRadius{nw:radius,sw:radius,ne:0,se:0});
                if scale==1.5 {
                    let layout=if side {"sidebar"} else {"top"};
                    ui.capture(&format!("settings-{tag}-{layout}.png"));
                }
            }
        }
    }
}
