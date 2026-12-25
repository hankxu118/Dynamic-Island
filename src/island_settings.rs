//! Music-only preferences: the settings viewport is independent of the island.
use super::*;
use crate::model::{AutostartState,Dock,IslandShape,Skin,TaskbarSpot};
use crate::settings_theme::SettingsTheme;
#[path="mac_controls.rs"] mod mac;
#[path="mac_window.rs"] mod window;
#[path="mac_previews.rs"] mod previews;
use self::mac::{group,divider,caption,row,toggle_row,button,segmented,segments,title};
use self::previews::{cover_art,lyric_sample,monitors,screen,shapes,stage,swatches,themes,Capsule,Cover,Place};
use egui::{Ui,pos2,vec2};

fn version_label() -> String {
    crate::tr!("版本 {}","Version {}"; crate::APP_VERSION)
}

/// Icon, name and version, followed by the credits.
fn identity(ui:&mut Ui) {
    group(ui,|ui|{
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),76.0),egui::Sense::hover());
        mac::reveal(ui,r,crate::tr!("关于","About"));
        let icon=Rect::from_center_size(pos2(r.left()+24.0,r.center().y),vec2(48.0,48.0));
        egui::Image::new(egui::include_image!("../assets/music-island.png")).paint_at(ui,icon);
        let x=icon.right()+14.0;
        mac::label_at(ui,pos2(x,r.center().y-10.0),crate::APP_NAME,14.0,W::Regular,mac::ink(ui),false);
        mac::label_at(ui,pos2(x,r.center().y+11.0),&version_label(),12.5,W::Regular,mac::secondary(ui),false);
    });
    caption(ui,crate::tr!("岛仔 v0.6.80  ·  Melos v2.0.20","Daozai v0.6.80  ·  Melos v2.0.20"));
}

/// Automatic sizing: 100% gives the 320 pt capsule one sixth of a 1920×1080
/// desktop. Larger desktops grow it more slowly than the screen itself.
const AUTO_CURVE:f32=0.6;
const AUTO_LARGEST:f32=150.0;

impl App {
    /// The automatic size for the display that shows the island, in percent.
    /// Uses logical points, so Windows display scaling is not counted twice.
    fn display_size_percent(&self)->Option<u32> {
        let display=crate::display_layout::selected(&self.displays,self.island_display_id())?;
        let zoom=(display.dpi as f32/96.0).max(0.5);
        let width=(display.bounds.right-display.bounds.left) as f32/zoom;
        let height=(display.bounds.bottom-display.bounds.top) as f32/zoom;
        if width<1.0 || height<1.0 {return None;}
        let percent=100.0*(width/1920.0).min(height/1080.0).powf(AUTO_CURVE);
        // Round to 5% first, then apply the limits of the setting.
        let percent=((percent/5.0).round()*5.0).min(AUTO_LARGEST)
            .clamp(crate::model::ISLAND_SIZE_MIN as f32,crate::model::ISLAND_SIZE_MAX as f32);
        Some(crate::model::island_size_value(percent as u32))
    }

    /// Keeps an automatic size in step with the display. Manual sizes and a
    /// missing display list leave the setting alone, and it is only written
    /// when the value differs. Never changes `island_size_auto` itself.
    pub(crate) fn follow_display_size(&mut self,ctx:&egui::Context) {
        if !self.settings.island_size_auto {return;}
        let Some(percent)=self.display_size_percent() else {return;};
        if self.settings.island_size!=percent {
            self.settings.island_size=percent;
            // The island is drawn by the root viewport, not by this window.
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    /// Width of the island in its current shape. Only the floating capsule has
    /// the extra length of the round ends.
    fn shown_width(&self)->u32 {
        let round=if self.settings.in_taskbar(){self.settings.taskbar_pill}
            else{self.settings.island_shape!=IslandShape::Notch};
        if round{self.settings.player.capsule_width()}else{self.settings.player.bar_width}
    }

    /// Texture and centred square crop of the current album cover.
    fn album_cover(&self)->Cover {
        self.music_artwork.as_ref().filter(|_|self.settings.player.enabled).map(|(image,texture)|{
            let [w,h]=image.size;
            let edge=w.min(h) as f32;
            (texture.id(),Rect::from_center_size(pos2(0.5,0.5),vec2(edge/w.max(1)as f32,edge/h.max(1)as f32)))
        })
    }

    pub(super) fn island_settings(&mut self,ctx:&egui::Context,startup:AutostartState) {
        self.follow_display_size(ctx);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
            mac::style(ui);
            self.preferences_window(ui,startup);
        });
        if self.settings_tab==1 && self.settings.player.enabled && self.settings_open {
            self.music_picker.dialog_for(ctx,&mut self.settings,Some(&mut self.music_launcher));
        }else{self.music_picker.open=false;}
    }

    fn settings_playback(&mut self,ui:&mut Ui) {
        let enabled=self.settings.player.enabled;
        // Negative values show the lyrics earlier. Nothing is shown while off.
        let adjustment=self.lyric_sync_adjustment_ms().filter(|_|self.settings.player.auto_lyric_sync);
        let seconds=format!("{:.2}",adjustment.unwrap_or(0).unsigned_abs() as f32/1000.0);
        let sync_hint:String=match adjustment {
            Some(ms) if ms<=-10=>crate::tr!("本曲已提前 {} 秒，仍可手动微调。","This song is shifted {} s earlier. You can still fine-tune it."; seconds),
            Some(ms) if ms>=10=>crate::tr!("本曲已延后 {} 秒，仍可手动微调。","This song is shifted {} s later. You can still fine-tune it."; seconds),
            _=>crate::tr!("仅补偿当前曲目，仍可手动微调。无可靠参照时保持手动值。","Corrects this song only. You can still fine-tune, and your offset stays without a reliable match.").to_owned(),
        };
        lyric_sample(ui,enabled && (self.settings.island_lyrics || self.settings.lyrics_enabled),
            self.settings.player.highlight,self.settings.player.bold_lyrics);
        let mut open=false;
        title(ui,crate::tr!("音乐","Music"));
        group(ui,|ui|{
            let (lead,extra)=if !enabled {
                    (crate::tr!("已关闭","Off").to_owned(),crate::tr!("可从开始菜单重新开启","Reopen from the Start menu").to_owned())
                }else if self.media.title.is_empty() {
                    (crate::tr!("暂无播放","Nothing playing").to_owned(),crate::tr!("显示封面、播放控制和同步歌词","Artwork, playback controls and lyrics").to_owned())
                }else{(self.media.title.clone(),self.media.artist.clone())};
            let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),76.0),egui::Sense::hover());
            let art=Rect::from_min_size(pos2(r.left(),r.center().y-26.0),vec2(52.0,52.0));
            cover_art(ui,art,8.0,self.album_cover());
            let region=Rect::from_min_max(pos2(r.center().x,r.top()),r.max);
            let mut action=ui.new_child(egui::UiBuilder::new().id_salt("master-open").max_rect(region)
                .layout(egui::Layout::right_to_left(egui::Align::Center)));
            let edge=action.add_enabled_ui(enabled,|ui|{
                let expand=button(ui,crate::tr!("展开播放器","Expand player"),96.0);
                open=expand.clicked();
                expand.rect.left()
            }).inner;
            let x=art.right()+14.0;
            let space=(edge-16.0-x).max(24.0);
            let single=extra.is_empty();
            let y=r.center().y-if single{0.0}else{10.0};
            mac::label_fit(ui,pos2(x,y),&crate::rtl_text::display(&lead),14.0,mac::ink(ui),space);
            if !single {
                mac::label_fit(ui,pos2(x,r.center().y+11.0),&crate::rtl_text::display(&extra),12.5,mac::secondary(ui),space);
            }
            divider(ui);
            toggle_row(ui,crate::tr!("在灵动岛显示音乐","Show music on the island"),"",&mut self.settings.player.enabled);
        });
        if open {
            self.settings_open=false;
            self.show_page(crate::app::MUSIC_PAGE);
        }
        ui.add_enabled_ui(self.settings.player.enabled,|ui|{
            title(ui,crate::tr!("歌词","Lyrics"));
            group(ui,|ui|{
                toggle_row(ui,crate::tr!("岛上歌词","Capsule lyrics"),
                    crate::tr!("播放时显示当前句，暂停时只显示时间。","Show the current line while playing and only the time when paused."),
                    &mut self.settings.island_lyrics);
                divider(ui);
                toggle_row(ui,crate::tr!("展开时显示歌词","Expanded lyrics"),
                    crate::tr!("点封面固定展开，再点解除。点歌名打开播放器。","Click the cover to keep it open, again to release. Click the title to open the player."),
                    &mut self.settings.lyrics_enabled);
                self.show_lyrics=self.settings.lyrics_enabled;
                divider(ui);
                // Both lyric views use the highlight, so either one enables it.
                ui.add_enabled_ui(self.settings.island_lyrics || self.settings.lyrics_enabled,|ui| {
                    toggle_row(ui,crate::tr!("逐字高亮","Karaoke highlight"),
                        crate::tr!("优先按逐字时间点亮，只有整句时间时估算进度。","Uses word timings, or estimates progress from line timings."),
                        &mut self.settings.player.highlight);
                });
                divider(ui);
                // The weight works with and without the highlight.
                ui.add_enabled_ui(self.settings.island_lyrics || self.settings.lyrics_enabled,|ui| {
                    toggle_row(ui,crate::tr!("歌词加粗","Bold lyrics"),
                        crate::tr!("关闭时使用常规字重。","Uses regular weight when off."),
                        &mut self.settings.player.bold_lyrics);
                });
                divider(ui);
                // Adds to the manual offset below, which always stays adjustable.
                ui.add_enabled_ui(self.settings.island_lyrics || self.settings.lyrics_enabled,|ui| {
                    toggle_row(ui,crate::tr!("自动校准歌词","Auto-sync lyrics"),&sync_hint,
                        &mut self.settings.player.auto_lyric_sync);
                });
                divider(ui);
                row(ui,crate::tr!("时间偏移","Timing offset"),
                    crate::tr!("歌词慢了就调大，快了就调小。","Increase if lyrics lag, decrease if early."),150.0,|ui|{
                    mac::time_control(ui,&mut self.settings.lyric_delay_ms);
                });
            });
            title(ui,crate::tr!("播放来源","Playback sources"));
            group(ui,|ui|{
                toggle_row(ui,crate::tr!("浏览器音乐","Browser music"),
                    crate::tr!("开启后才读取浏览器的播放信息，只有歌名时不查询歌词。","Reads browser playback only when on. Skips lyrics if only a title is available."),&mut self.settings.browser_audio);
                divider(ui);
                // Detection only runs while music is on. Up to three names are
                // listed, the rest are counted to keep the row short.
                let detected=if self.settings.player.enabled {
                        Some(self.music_launcher.detected_names(ui.ctx()))
                    }else{None};
                let apps_hint:String=match detected {
                    None=>String::new(),
                    Some(None)=>crate::tr!("正在识别播放器…","Looking for players…").to_owned(),
                    Some(Some(names)) if names.is_empty()=>
                        crate::tr!("未识别到播放器，可手动添加。","No players detected. You can add one manually.").to_owned(),
                    Some(Some(names))=>{
                        let shown=names.len().min(3);
                        let rest=names.len()-shown;
                        let mut list=names[..shown].join(crate::tr!("、",", "));
                        if rest>0 {list.push_str(&crate::tr!("，另有 {} 款"," and {} more"; rest));}
                        crate::tr!("已识别：{}","Detected: {}"; list)
                    }
                };
                row(ui,crate::tr!("音乐应用","Music apps"),&apps_hint,130.0,|ui|{
                    if button(ui,crate::tr!("添加应用…","Add App…"),94.0).clicked(){self.music_picker.show(ui.ctx());}
                });
                let mut remove=None;
                for (i,(path,name)) in self.settings.music_apps.iter().enumerate(){
                    divider(ui);
                    ui.push_id(i,|ui|{
                        row(ui,name,"",72.0,|ui|{
                            if button(ui,crate::tr!("移除","Remove"),52.0).on_hover_text(path).clicked(){remove=Some(i);}
                        });
                    });
                }
                if let Some(i)=remove{self.settings.music_apps.remove(i);}
            });
            caption(ui,crate::tr!("没有播放音乐时，可从灵动岛打开已识别或手动添加的播放器。缺少的可手动补充，同款优先使用手动添加的。","When nothing is playing, open a detected or manually added player from the island. Add any that are missing. Manually added apps take priority."));
        });
    }

    fn settings_music_appearance(&mut self,ui:&mut Ui) {
        let mode=if self.settings.player.album_color {0}else if self.settings.skin==Skin::Cream {2}else{1};
        let cover=self.album_cover();
        // No song details anywhere while the music island is off.
        let playing=if !self.settings.player.enabled || self.media.title.is_empty(){crate::tr!("正在播放","Now Playing").to_owned()}
            else{crate::rtl_text::display(&self.media.title).into_owned()};
        // The stage shows the shape. Its place belongs to the position page, so
        // only an attached island leaves the middle for its edge.
        let notch=!self.settings.in_taskbar() && self.settings.island_shape==IslandShape::Notch;
        stage(ui,&Capsule{
            width:self.shown_width() as f32,
            size:self.settings.island_size as f32,
            color:mode,cover,text:&playing,
            hide_cover:self.settings.player.hide_cover,
            anchor:if !notch{0.5}else if self.settings.dock==Dock::Bottom{1.0}else{0.0},
            notch,
            progress:self.settings.player.progress,
            progress_color:self.music_progress_color(),
        });
        ui.add_space(12.0);
        group(ui,|ui|{
            // Independent of the background and of whether the bar shows.
            toggle_row(ui,crate::tr!("进度条跟随封面","Match progress to artwork"),
                crate::tr!("关闭时使用中性色。","Uses a neutral color when off."),
                &mut self.settings.player.progress_album_color);
            divider(ui);
            toggle_row(ui,crate::tr!("播放进度","Progress bar"),crate::tr!("拖动歌词下方的进度条可跳转。","Drag below the lyrics to seek."),&mut self.settings.player.progress);
        });
        ui.add_space(14.0);
        group(ui,|ui|{
            let hint=if !self.settings.island_size_auto {String::new()}
                else{crate::tr!("已适配当前显示屏，现为 {}%。","Fits this display, now {}%."; self.settings.island_size)};
            row(ui,crate::tr!("整体大小","Size"),&hint,170.0,|ui|{
                segmented(ui,&mut self.settings.island_size_auto,&[(true,crate::tr!("自动","Auto")),(false,crate::tr!("自定义","Custom"))],80.0);
            });
            if self.settings.island_size_auto {self.follow_display_size(ui.ctx());}
            else{
                divider(ui);
                // Starts from the size in use, so switching never makes it jump.
                row(ui,crate::tr!("比例","Scale"),"",196.0,|ui|{
                    let mut size=self.settings.island_size as i32;
                    mac::slide(ui,&mut size,crate::model::ISLAND_SIZE_MIN as i32,crate::model::ISLAND_SIZE_MAX as i32,crate::model::ISLAND_SIZE_STEP as i32,"%");
                    self.settings.island_size=crate::model::island_size_value(size as u32);
                });
            }
            divider(ui);
            row(ui,crate::tr!("胶囊宽度","Capsule width"),"",196.0,|ui|{
                // Shows the real width. The stored base width leaves out the
                // extra length of the round shape.
                let base=self.settings.player.bar_width as i32;
                let extra=self.shown_width() as i32-base;
                let mut width=base+extra;
                mac::slide(ui,&mut width,200+extra,400+extra,10,"");
                self.settings.player.bar_width=(width-extra) as u32;
            });
        });
        title(ui,crate::tr!("外形与配色","Shape & color"));
        group(ui,|ui|{
            // The taskbar keeps its own choice, apart from the screen edges.
            let taskbar=self.settings.in_taskbar();
            let plain=if taskbar{!self.settings.taskbar_pill}else{self.settings.island_shape==IslandShape::Notch};
            let other=if taskbar{crate::tr!("嵌入","Embedded")}else{crate::tr!("贴边","Notch")};
            if let Some(next)=shapes(ui,[crate::tr!("胶囊","Pill"),other],usize::from(plain),taskbar,cover){
                if taskbar {self.settings.taskbar_pill=next==0;}
                else{self.settings.island_shape=if next==0{IslandShape::Pill}else{IslandShape::Notch};}
            }
            divider(ui);
            if let Some(color)=swatches(ui,[crate::tr!("跟随封面","Album color"),crate::tr!("纯黑","Black"),crate::tr!("纯白","White")],mode,cover){
                self.settings.player.album_color=color==0;
                // The stored key of the light skin predates its white palette.
                self.settings.skin=if color==2{Skin::Cream}else{Skin::Classic};
            }
        });
        title(ui,crate::tr!("收起时","When collapsed"));
        group(ui,|ui|{
            toggle_row(ui,crate::tr!("快捷控制","Quick controls"),crate::tr!("悬停时显示上一首、播放和下一首。","Show transport controls on hover."),&mut self.settings.player.controls);
            divider(ui);
            toggle_row(ui,crate::tr!("空闲时隐藏","Hide when idle"),crate::tr!("没有播放会话时隐藏，暂停时仍显示时间。","Hide when no player is active. The time stays while paused."),&mut self.settings.player.hide_idle);
        });
        // About this window rather than the island, so it stands on its own.
        title(ui,crate::tr!("设置窗口外观","Settings appearance"));
        group(ui,|ui|{
            row(ui,crate::tr!("导航布局","Navigation layout"),"",185.0,|ui|{
                let mut index=usize::from(self.settings.player.settings_sidebar);
                if segments(ui,&mut index,&[(0,crate::tr!("顶部栏","Top bar")),(1,crate::tr!("左侧栏","Sidebar"))],90.0,
                    |i|egui::Id::new(("island-settings-layout",i))) {
                    self.settings.player.settings_sidebar=index==1;
                    ui.ctx().request_repaint();
                }
            });
            divider(ui);
            let order=[SettingsTheme::Light,SettingsTheme::Dark,SettingsTheme::System];
            let current=order.iter().position(|theme|*theme==self.settings.settings_theme).unwrap_or(2);
            if let Some(next)=themes(ui,[crate::tr!("浅色","Light"),crate::tr!("深色","Dark"),crate::tr!("自动","Auto")],current){
                self.settings.settings_theme=order[next];
            }
        });
    }

    fn settings_music_position(&mut self,ui:&mut Ui) {
        let floating=self.floating();
        let place=if let Some([x,y])=self.settings.player.floating_position.filter(|_|floating) {
                Place::Floating(x as f32/10000.0,y as f32/10000.0)
            }else if self.settings.in_taskbar() {
                let spot=self.settings.taskbar_spot;
                Place::Taskbar(spot.fraction().unwrap_or(if spot==TaskbarSpot::Tray{0.83}else{0.17}))
            }else if self.settings.dock==Dock::Left {Place::Left}
            else if self.settings.dock==Dock::Right {Place::Right}
            else if self.settings.dock==Dock::Bottom {Place::Bottom}
            else{Place::Top};
        let notch=self.settings.island_shape==IslandShape::Notch;
        if self.displays.len()>1 {
            let target=monitors(ui,place,notch,self.settings.island_offset,|area|self.display_preview(area));
            if let Some((area,point))=target {self.place_on_display(area,point);}
            caption(ui,crate::tr!("点按或拖动，可选择显示屏和停靠边。","Click or drag to choose a display and an edge."));
        }else{
            match screen(ui,place,notch,&mut self.settings.island_offset) {
                None=>{}
                Some(Place::Taskbar(x))=>{self.settings.taskbar_spot=TaskbarSpot::from_fraction(x);}
                Some(Place::Floating(x,y))=>{
                    self.settings.player.floating_position=Some([x,y].map(|v|(v*10000.0).round() as u16));
                }
                // Dropped on an edge, the offset is already set.
                Some(edge)=>{
                    self.settings.dock=match edge {
                        Place::Bottom=>Dock::Bottom,
                        Place::Left=>Dock::Left,
                        Place::Right=>Dock::Right,
                        _=>Dock::Top,
                    };
                    self.settings.taskbar=false;
                    self.settings.player.floating_position=None;
                }
            }
        }
        ui.add_space(12.0);
        group(ui,|ui|{
            // 3 selects no segment: floating, or a side edge set in the row below.
            let current:usize=if floating{3}else if self.settings.in_taskbar(){2}else if self.settings.dock.is_side(){3}
                else if self.settings.dock==Dock::Bottom{1}else{0};
            let mut pos=current;
            row(ui,crate::tr!("停靠位置","Dock position"),"",240.0,|ui|{
                segments(ui,&mut pos,&[(0,crate::tr!("顶部","Top")),(1,crate::tr!("底部","Bottom")),(2,crate::tr!("任务栏","Taskbar"))],80.0,
                    |i|egui::Id::new(("preview",1_u8,i)));
            });
            if pos!=current {
                self.settings.dock=if pos==0 {Dock::Top}else{Dock::Bottom};
                self.settings.taskbar=pos==2;
                self.settings.player.floating_position=None;
                self.settings.island_offset=0;
            }
            divider(ui);
            row(ui,crate::tr!("左右两侧","Side edges"),"",185.0,|ui|{
                // None while the island floats or is at the top, bottom or taskbar.
                let was_side=!floating && !self.settings.in_taskbar() && self.settings.dock.is_side();
                let mut left=was_side.then(||self.settings.dock==Dock::Left);
                if segmented(ui,&mut left,&[(Some(true),crate::tr!("左侧","Left")),(Some(false),crate::tr!("右侧","Right"))],82.0) {
                    self.settings.dock=if left==Some(true) {Dock::Left}else{Dock::Right};
                    self.settings.taskbar=false;
                    self.settings.player.floating_position=None;
                    // Both sides share the vertical axis, so the height is kept.
                    if !was_side {self.settings.island_offset=0;}
                }
            });
        });
        caption(ui,if self.settings.in_taskbar() {
            crate::tr!("右键灵动岛选「取消固定」后，可沿任务栏左右拖动，用力上拉即可离开。","Right-click the island and choose Unpin, then drag it along the taskbar. Pull up firmly to leave.")
        }else{
            crate::tr!("也可右键灵动岛选「取消固定」，再按住封面或空白处拖动贴边，按 Esc 可取消。","Or right-click the island and choose Unpin, then drag its cover or an empty area to an edge. Press Esc to cancel.")
        });
        ui.add_space(14.0);
        group(ui,|ui|{
            let follow=self.follows_cursor();
            let selected=self.displays.iter().find(|d|d.id==self.settings.display_id);
            let label=if self.settings.display_id.is_empty(){crate::tr!("跟随主屏","Primary display")}
                else if follow{crate::tr!("跟随鼠标","Follow pointer")}
                else{selected.map_or(crate::tr!("显示屏未连接","Display disconnected"),|d|d.label.as_str())};
            row(ui,crate::tr!("显示屏","Display"),"",234.0,|ui|{
                ui.spacing_mut().button_padding.x=8.0;
                let combo=egui::ComboBox::from_id_salt("music-display").selected_text(label).width(ui.available_width().min(228.0)).truncate().show_ui(ui,|ui|{
                    mac::menu(ui);
                    ui.selectable_value(&mut self.settings.display_id,String::new(),crate::tr!("跟随主屏","Primary display"));
                    if self.displays.len()>1 || follow {
                        ui.selectable_value(&mut self.settings.display_id,crate::follow_display::FOLLOW_CURSOR.to_owned(),crate::tr!("跟随鼠标","Follow pointer"));
                    }
                    for d in &self.displays{ui.selectable_value(&mut self.settings.display_id,d.id.clone(),&d.label);}
                });
                mac::popup_mark(ui,combo.response.rect);
            });
        });
        title(ui,crate::tr!("微调","Fine-tune"));
        // These values belong to a docked island.
        ui.add_enabled_ui(!floating,|ui|group(ui,|ui|{
            if self.settings.in_taskbar() {
                // A dragged position selects no segment, the hint names it.
                let hint=if self.settings.taskbar_spot.fraction().is_some(){crate::tr!("自定义位置","Custom position")}else{""};
                row(ui,crate::tr!("任务栏位置","Taskbar"),hint,249.0,|ui|{
                    let spots=TaskbarSpot::ALL.map(|spot|(spot,spot.label()));
                    segmented(ui,&mut self.settings.taskbar_spot,&spots,77.0);
                });
            }else{
                let side=self.settings.dock.is_side();
                let offset_name=if side{crate::tr!("垂直位置","Vertical offset")}else{crate::tr!("水平位置","Offset")};
                row(ui,offset_name,"",262.0,|ui|{
                    mac::slide(ui,&mut self.settings.island_offset,-100,100,1,"");
                    if self.settings.island_offset!=0 && button(ui,crate::tr!("居中","Center"),52.0).clicked(){self.settings.island_offset=0;}
                });
            }
        }));
        if self.settings.in_taskbar(){
            caption(ui,crate::tr!("空位不足时，灵动岛会自动移到任务栏上方。","If space is limited, the island moves above the taskbar."));
        }
        title(ui,crate::tr!("交互","Interaction"));
        group(ui,|ui|{
            row(ui,crate::tr!("展开方式","Open on"),"",185.0,|ui|{
                segmented(ui,&mut self.settings.expand_on_click,&[(true,crate::tr!("点击","Click")),(false,crate::tr!("悬停","Hover"))],82.0);
            });
        });
        caption(ui,crate::tr!("点封面保持展开。右键点击灵动岛可打开设置。","Click the cover to keep the player open. Right-click the island to open settings."));
    }

    fn settings_music_general(&mut self,ui:&mut Ui,startup:AutostartState) {
        title(ui,crate::tr!("启动与全屏","Startup & full screen"));
        group(ui,|ui|{
            let mut enabled=startup==AutostartState::On;
            let hint=if startup==AutostartState::DisabledByWindows{crate::tr!("请在 Windows 启动应用中允许 Dynamic Island 启动。","Enable Dynamic Island in Windows Startup apps.")}else{""};
            if toggle_row(ui,crate::tr!("开机启动","Start with Windows"),hint,&mut enabled) {self.pending.push(Cmd::SetAutostart(enabled));}
            divider(ui);
            toggle_row(ui,crate::tr!("全屏时隐藏","Hide in full screen"),crate::tr!("退出全屏后自动恢复。","Reappear after leaving full screen."),&mut self.settings.hide_fullscreen);
            divider(ui);
            toggle_row(ui,crate::tr!("游戏全屏防误触","Protect full-screen games"),crate::tr!("游戏全屏时暂停悬停展开。","Disable hover while a game is full screen."),&mut self.settings.fullscreen_game_guard);
        });
        // The row names itself, a section title would only repeat it.
        ui.add_space(14.0);
        group(ui,|ui|{
            use crate::locale::Language;
            row(ui,crate::tr!("界面语言","Language"),"",188.0,|ui|{
                if segmented(ui,&mut self.settings.language,&[(Language::Chinese,"简体中文"),(Language::English,"English")],90.0){
                    crate::locale::set(self.settings.language);
                }
            });
        });
        title(ui,crate::tr!("关于","About"));
        identity(ui);
    }
}
