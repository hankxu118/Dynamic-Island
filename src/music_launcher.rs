//! 唤起当前播放器，空闲时分页显示本机识别到的播放器和手动添加的应用。
use crate::app::Cmd;
use crate::paint::{self, Card, H};
use crate::theme::{self, W};
use eframe::egui::{self, Color32};
use std::path::{Path,PathBuf};
use crate::{avoidance::{Candidate,Picker}, model::Settings};

use std::sync::mpsc;
use std::time::Instant;

#[cfg(windows)]
mod window;

const PAGE_SIZE:usize=8;

pub(crate) fn can_open(source:&str)->bool {
    !source.contains(['\\','/',':','\0']) && (crate::music_volume::executable(source).is_some()
        || source.split_once('!').is_some_and(|(package,app)|!package.is_empty() && !app.is_empty()))
}

pub(crate) const PLAYERS: [&str; 8] = [
    "网易云音乐", "QQ音乐", "汽水音乐", "酷狗音乐", "酷我音乐", "波点音乐", "Apple Music", "Spotify",
];

fn player_index(id: &str) -> Option<usize> {
    // 只认完整应用标识或主程序文件名，避免把卸载器、更新器当成播放器。
    let name = id.rsplit(['\\','/']).next()?.to_ascii_lowercase();
    Some(match name.as_str() {
        "cloudmusic.exe" => 0,
        "tencent.qqmusic" | "qqmusic.exe" => 1,
        "com.soda.music" | "sodamusic.exe" | "sodamusiclauncher.exe" => 2,
        "kugou" | "kugou.exe" => 3,
        "kwmusic.exe" => 4,
        "bodian_pc.exe" => 5,
        "appleinc.applemusicwin_nzyj5cx40ttqa!app" | "applemusic.exe" => 6,
        "spotify" | "spotifymusic" | "spotify.exe" | "spotifyab.spotifymusic_zpdnekdrzrea0!spotify" => 7,
        _ => return None,
    })
}

struct Player {
    index: usize,
    target: PathBuf,
    icon: Option<egui::TextureHandle>,
}

impl Player {
    // Only check the filesystem on click. A manually selected desktop program
    // may move or disappear between launches. Keep the registered fallback.
    fn launch_target<'a>(&'a self, apps:&'a [(String,String)], exists:impl Fn(&Path)->bool) -> &'a Path {
        if crate::MUSIC_ISLAND {
            for (path,_) in apps.iter().rev() {
                if player_index(path)!=Some(self.index) {continue;}
                let path=Path::new(path);
                if executable(path) && exists(path) {return path;}
            }
        }
        &self.target
    }
}

#[derive(Default)]
pub(crate) struct Launcher {
    players: Vec<Player>,
    page: usize,
    icons: crate::icons::Cache,
    pending: Option<mpsc::Receiver<Vec<Player>>>,
    #[cfg(windows)]
    opening: Option<(String,mpsc::Receiver<bool>)>,
    scanned: Option<Instant>,
}

#[cfg(windows)]
impl crate::app::App {
    pub fn open_music_player(&mut self,ctx:&egui::Context,source:String) {
        if self.media.source!=source || self.music_launcher.opening.is_some(){return;}
        let (tx,rx)=mpsc::channel();
        self.music_launcher.opening=Some((source.clone(),rx));
        let ctx=ctx.clone();
        let _=std::thread::Builder::new().name("music-window".into()).spawn(move||{
            let _=tx.send(window::open(&source));
            ctx.request_repaint();
        });
    }
}

/// AppsFolder can return either an application ID or an absolute desktop
/// executable. An absolute path must not be prefixed with the shell namespace.
#[cfg(windows)]
fn registered_player(id:&str,exists:impl FnOnce(&Path)->bool)->Option<(usize,PathBuf)> {
    let index=player_index(id)?;
    let path=Path::new(id);
    if executable(path) {
        if id.contains(['"','\0']) || id.chars().skip(2).any(|c|c==':') || !exists(path) {return None;}
        return Some((index,path.to_owned()));
    }
    if id.contains(['\\','/',':','"','\0']) {return None;}
    Some((index,PathBuf::from(format!(r"shell:AppsFolder\{id}"))))
}

#[cfg(windows)]
fn discover(ctx: &egui::Context) -> Vec<Player> {
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem,
        KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_PARENTRELATIVEPARSING};

    unsafe fn enumerate(ctx: &egui::Context) -> windows::core::Result<Vec<Player>> {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut players = Vec::new();
        loop {
            let mut slot = [None];
            items.Next(&mut slot, None)?;
            let Some(item) = slot[0].take() else { break };
            let Ok(raw) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
            let id = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            let Ok(id) = id else { continue };
            let Some((index,target)) = registered_player(&id,Path::is_file) else { continue };
            if players.iter().any(|p: &Player| p.index == index) { continue; }
            let icon = crate::icons::app_icon(&target).map(|image| {
                ctx.load_texture(PLAYERS[index], image, egui::TextureOptions::LINEAR)
            });
            players.push(Player { index, target, icon });
        }
        players.sort_by_key(|p| p.index);
        Ok(players)
    }

    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() { return Vec::new(); }
        let players = enumerate(ctx).unwrap_or_default();
        CoUninitialize();
        players
    }
}

fn executable(path:&Path)->bool {
    path.is_absolute() && !path.to_string_lossy().starts_with(['\\','/'])
        && path.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("exe"))
}

pub(crate) fn saved_apps(json:&str)->Vec<(String,String)> {
    let mut saved=Vec::new();
    for (path,name) in serde_json::from_str::<Vec<(String,String)>>(json).unwrap_or_default() {
        if executable(Path::new(&path)) && !name.trim().is_empty() && !crate::avoidance::contains_app(&saved,&path) {
            saved.push((path,name));
        }
    }
    saved
}

#[cfg(windows)]
fn from_file(path:PathBuf)->Result<Candidate,&'static str>{
    let shortcut=path.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("lnk"));
    let target=if shortcut {
        crate::system::shortcut_target(&path).map_err(|_|crate::tr!("请选择指向播放器的无参数快捷方式，或直接选择 .exe 程序。","Choose a shortcut without launch arguments or select the .exe directly."))?
    }else{path.clone()};
    if !executable(&target) || !target.is_file(){
        return Err(crate::tr!("请选择本机播放器的 .exe 程序或桌面快捷方式（.lnk）。","Select a local .exe or its desktop shortcut (.lnk)."));
    }
    let target=target.to_string_lossy().into_owned();
    let name=if shortcut {None}else{crate::system::executable_description(&target)}
        .unwrap_or_else(||path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    Ok(Candidate{path:target.clone(),title:target,name,browser:false})
}

pub(crate) fn browse()->Result<Option<Candidate>,&'static str>{
    #[cfg(windows)]
    return crate::system::pick_plugin_app().map_err(|_|crate::tr!("无法打开文件选择窗口","Could not open the file picker"))?.map(from_file).transpose();
    #[cfg(not(windows))]
    Err("仅支持 Windows")
}

impl Launcher {
    #[cfg(windows)]
    pub(crate) fn take_open_failure(&mut self,current:&str)->bool {
        let Some((source,rx))=&self.opening else{return false;};
        let failed=match rx.try_recv(){
            Err(mpsc::TryRecvError::Empty)=>return false,
            result=>result!=Ok(true) && source==current,
        };
        self.opening=None;
        failed
    }

    #[cfg(windows)]
    fn update(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(players) => self.players = players,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
        }
        if self.scanned.is_some_and(|t| t.elapsed().as_secs() < 300) { return; }
        self.scanned = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.pending = Some(rx);
        let _ = std::thread::Builder::new().name("music-apps".into()).spawn(move || {
            let _ = tx.send(discover(&ctx));
            ctx.request_repaint();
        });
    }

    fn detected(&self,path:&str)->bool {
        player_index(path).is_some_and(|index|self.players.iter().any(|player|player.index==index))
    }

    pub(crate) fn reason(&self,settings:&Settings,path:&str)->Option<&'static str>{
        if crate::avoidance::contains_app(&settings.music_apps,path) {
            return Some(crate::tr!("已添加","Added"));
        }
        if let Some(index)=player_index(path) {
            if self.players.iter().any(|p| p.index==index &&
                (!crate::MUSIC_ISLAND || crate::avoidance::same_app(&p.target.to_string_lossy(),path))) {
                return Some(crate::tr!("已自动识别","Detected"));
            }
        }
        None
    }

    pub(crate) fn add(&mut self,settings:&mut Settings,app:Candidate)->Result<(),&'static str>{
        if let Some(reason)=self.reason(settings,&app.path){return Err(reason);}
        let path=Path::new(&app.path);
        if !executable(path) || !path.is_file(){
            return Err(crate::tr!("找不到播放器，请重新选择本机 .exe 程序。","Player not found. Select a local .exe file."));
        }
        self.icons.remove(path);
        settings.music_apps.push((app.path,app.name));
        self.page=usize::MAX;
        Ok(())
    }

    pub(crate) fn settings(&mut self,ui:&mut egui::Ui,settings:&mut Settings,picker:&mut Picker){
        use crate::extras::{settings_label,settings_card,settings_control_row_right,settings_hint};
        #[cfg(windows)]
        if !cfg!(test){self.update(ui.ctx());}
        settings_label(ui,crate::tr!("音乐应用快捷入口","Music shortcuts"));
        settings_card(ui,|ui|{
            settings_control_row_right(ui,crate::tr!("手动添加","Custom apps"),|ui|{
                if ui.button(crate::tr!("＋ 添加音乐应用","+ Add music app")).clicked(){picker.show(ui.ctx());}
            });
            settings_hint(ui,crate::tr!("没有歌曲时，音乐页先显示自动识别的播放器，再按添加顺序显示下列应用。每页最多 8 款，点标题旁的箭头翻页。","When no track is active, detected players appear first, followed by your apps in the order added. Use the arrows beside the title to browse eight per page."));
            settings_hint(ui,crate::tr!("点击入口会打开播放器。是否自动播放由播放器设置决定。","Shortcuts open the player. Autoplay depends on the player’s settings."));
            let mut remove=None;
            for (i,(path,name)) in settings.music_apps.iter().enumerate(){
                ui.separator();
                ui.horizontal(|ui|{
                    let (rect,_)=ui.allocate_exact_size(egui::Vec2::splat(24.0),egui::Sense::hover());
                    if let Some(icon)=self.icons.get(ui.ctx(),Path::new(path)).and_then(|p|p.image){
                        ui.painter().image(icon.id(),rect,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
                    }
                    ui.add_sized([ui.available_width()-68.0,24.0],egui::Label::new(name).truncate()).on_hover_text(path);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if ui.button(crate::tr!("移除","Remove")).clicked(){remove=Some(i);}
                    });
                });
            }
            if let Some(i)=remove{
                let (path,_)=settings.music_apps.remove(i);
                self.icons.remove(Path::new(&path));
            }
        });
    }

    pub(crate) fn draw(&mut self, c:&Card,settings:&Settings,cmds:&mut Vec<Cmd>)->bool {
        #[cfg(windows)]
        if c.live && !cfg!(test) { self.update(c.ui.ctx()); }
        let custom:Vec<_>=settings.music_apps.iter().filter(|(path,_)|!self.detected(path)).collect();
        let total=self.players.len()+custom.len();
        let pages=total.div_ceil(PAGE_SIZE).max(1);
        self.page=self.page.min(pages-1);
        let center=crate::app::PW/2.0;
        let title=if total==0{crate::tr!("暂无音乐","No music playing")}else{crate::tr!("打开音乐应用","Open a music app")};
        let island=crate::MUSIC_ISLAND;
        let accent=if island {Color32::from_rgb(92,207,196)}else{Color32::from_rgb(255,125,160)};
        let header_y=if island{25.}else{47.};
        if island {
            c.centered_text(22.,header_y,title,16.,W::Semibold,theme::WHITE,H::Left);
        }else{
            let left=center-(c.text_w(title,14.0,W::Bold)+22.0)/2.0;
            paint::note(c,left+7.0,47.0,15.0,accent);
            c.text(left+22.0,52.0,title,14.0,W::Bold,theme::WHITE,H::Left);
        }
        if pages>1 {
            for (id,x,dir,enabled) in [("music-prev-page",308.,-1.,self.page>0),("music-next-page",367.,1.,self.page+1<pages)] {
                if enabled {
                    let r=c.hit(x-11.,header_y-12.,22.,24.,id).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let (hover,press)=c.hover_t(&r);
                    paint::chevron(c,x,header_y,dir,hover,press);
                    if r.clicked(){self.page=self.page.saturating_add_signed(dir as isize);}
                }else{paint::chevron(&c.faded(0.35),x,header_y,dir,0.,0.);}
            }
            c.text(337.5,header_y+4.,&format!("{}/{}",self.page+1,pages),10.5,W::Semibold,theme::GRAY,H::Center);
        }
        let start=self.page*PAGE_SIZE;
        let count=(total-start).min(PAGE_SIZE);
        let step=if island {(383./(count+1) as f32).min(if count==0 {383.}else{122.})}
            else{(344.0/(count+1) as f32).min(if count==0{112.0}else{80.0})};
        let (top,height)=if island{(46.,78.)}else{(62.,65.)};
        let mut add=false;
        for i in 0..=count {
            let x=center+(i as f32-count as f32/2.0)*step;
            let w=step-if island && count<5{7.}else{2.};
            let index=start+i;
            let r=if i==count{c.hit(x-w/2.,top,w,height,"music-add")}
                else if let Some(player)=self.players.get(index){c.hit(x-w/2.,top,w,height,("music-app",player.index))}
                else{c.hit(x-w/2.,top,w,height,("music-custom",&custom[index-self.players.len()].0))};
            let r=r.on_hover_cursor(egui::CursorIcon::PointingHand);
            let (hover,press)=c.hover_t(&r);
            let card=c.scaled(x,top+height*0.5,1.0-0.055*press);
            let focus=if r.has_focus(){1.0}else{hover};
            let y=if island{77.0-1.5*hover}else{85.0-1.5*hover};
            let caption=if island{110.}else{118.};
            let font=if island && count<5 {12.}else{10.5};
            let dark=Color32::from_rgb(17,18,20);
            let lit=island && focus>0.5;
            if island {
                card.fill(x-w/2.,top,w,height,14.,paint::mix(Color32::from_white_alpha(20),Color32::from_gray(245),focus));
            }else if focus>0. {
                card.faded(focus).fill(x-w/2.0,62.0,w,65.0,10.0,theme::BTN);
            }
            if i==count{
                let label=if total==0{crate::tr!("添加播放器","Add player")}else{crate::tr!("添加","Add")};
                let ink=if lit{dark}else{accent};
                if island && total==0 {
                    let left=x-(c.text_w(label,14.,W::Regular)+27.)*0.5;
                    paint::plus(&card,left+8.,top+height*0.5,16.,Color32::TRANSPARENT,ink);
                    card.centered_text(left+27.,top+height*0.5,label,14.,W::Regular,if lit{dark}else{theme::WHITE},H::Left);
                }else{
                    paint::plus(&card,x,y,if island{18.}else{14.},if island{Color32::TRANSPARENT}else{paint::mix(theme::BTN,theme::BTN_HOVER,hover)},ink);
                    card.text(x,caption,label,font,W::Regular,ink,H::Center);
                }
                r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,label));
                add=r.clicked();
                continue;
            }
            let (name,target,icon)=if let Some(player)=self.players.get(index){
                (PLAYERS[player.index],player.target.as_path(),player.icon.clone())
            }else{
                let (path,name)=custom[index-self.players.len()];
                let path=Path::new(path);
                (name.as_str(),path,self.icons.get(c.ui.ctx(),path).and_then(|p|p.image))
            };
            let size=if island && count<5{38.}else if count==PAGE_SIZE{28.0}else{32.0};
            if let Some(icon)=icon{
                card.painter.image(icon.id(),card.rect(x-size/2.,y-size/2.,size,size),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.0,1.0)),Color32::WHITE);
            }else{
                card.fill(x-14.,y-14.,28.,28.,8.,theme::BTN_HOVER);
                paint::note(&card,x,y,16.,theme::WHITE);
            }
            let label=if c.text_w(name,font,W::Regular)<=w-2.0{name}
                else if name=="Apple Music"{"Apple"}else{name.strip_suffix("音乐").unwrap_or(name)};
            card.text(x,caption,&c.fit(label,font,W::Regular,w-2.),font,W::Regular,
                if lit{dark}else if island{Color32::from_white_alpha(223)}else{paint::mix(theme::GRAY,theme::WHITE,hover)},H::Center);
            r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,name));
            if r.clicked(){
                let target=self.players.get(index).map_or(target,|p|p.launch_target(&settings.music_apps,Path::is_file));
                cmds.push(Cmd::Open(target.to_path_buf()));
            }
        }
        add
    }
}

#[cfg(test)]
impl Launcher {
    pub(crate) fn sample_registered(index:usize,target:&str) -> Self {
        Self{players:vec![Player{index,target:target.into(),icon:None}],..Default::default()}
    }

    pub(crate) fn sample(count: usize) -> Self {
        let players = (0..count).map(|index| Player {
            index, target: PathBuf::from(PLAYERS[index]), icon: None,
        }).collect();
        Self { players, ..Default::default() }
    }

    #[cfg(windows)]
    pub(crate) fn installed(ctx: &egui::Context) -> Self {
        let players = discover(ctx);
        assert!(!players.is_empty());
        Self { players, ..Default::default() }
    }
}

#[cfg(windows)]
#[test]
fn music_cover_failed_request_reports_once_and_only_for_the_current_player(){
    let mut launcher=Launcher::default();
    for (current,success,notify) in [("QQMusic.exe",true,false),("cloudmusic.exe",false,false),("QQMusic.exe",false,true)]{
        let (tx,rx)=mpsc::channel();
        launcher.opening=Some(("QQMusic.exe".into(),rx));
        assert!(!launcher.take_open_failure(current));
        tx.send(success).unwrap();
        assert_eq!(launcher.take_open_failure(current),notify);
        assert!(!launcher.take_open_failure(current));
    }
}

#[test]
fn music_launcher_matches_only_player_ids_and_main_executables() {
    assert_eq!(player_index(r"{guid}\NetEase\CloudMusic\CloudMusic.EXE"),Some(0));
    assert_eq!(player_index("Tencent.QQMusic"),Some(1));
    assert_eq!(player_index("com.soda.music"),Some(2));
    assert_eq!(player_index("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),Some(6));
    for id in [r"C:\CloudMusic\UnInstall.exe","QQMusicUpdater.exe","Spotify.exe.lnk","fake.kugou"] {
        assert_eq!(player_index(id),None);
    }
}

#[cfg(windows)]
#[test]
fn music_launcher_resolves_a_shortcut_to_the_exe_and_rejects_images_and_arguments(){
    use windows::{core::{HSTRING,Interface}, Win32::{
        System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,IPersistFile,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},
        UI::Shell::{IShellLinkW,ShellLink},
    }};
    let exe=std::env::current_exe().unwrap();
    let path=std::env::temp_dir().join(format!("播放器测试-{}.lnk",std::process::id()));
    assert!(from_file(path.with_extension("ico")).is_err());
    assert!(from_file(path.with_extension("png")).is_err());
    let initialized=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok()};
    unsafe {
        let link:IShellLinkW=CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
        let file:IPersistFile=link.cast().unwrap();
        file.Save(&HSTRING::from(path.as_os_str()),true).unwrap();
        let app=from_file(path.clone()).unwrap();
        assert!(crate::avoidance::same_app(&app.path,&from_file(exe).unwrap().path));
        assert!(app.name.starts_with("播放器测试"));
        link.SetArguments(windows::core::w!("--test")).unwrap();
        file.Save(&HSTRING::from(path.as_os_str()),true).unwrap();
        assert!(from_file(path.clone()).is_err());
    }
    if initialized {unsafe{CoUninitialize();}}
    std::fs::remove_file(path).unwrap();
}

#[cfg(all(test,windows))]
mod tests {
    use super::*;

    #[cfg(feature="music-island")]
    #[test]
    fn music_island_corrects_detected_path_without_changing_other_players(){
        let original=r"C:\Program Files\Cloud Music\cloudmusic.exe";
        let mut launcher=Launcher::sample_registered(0,original);
        let auto=&launcher.players[0];
        let mut settings=Settings::default();
        let selected=r"D:\网易云 音乐\cloudmusic.exe";
        assert!(launcher.reason(&settings,"c:/program files/cloud music/CLOUDMUSIC.EXE").is_some());
        assert!(launcher.reason(&settings,selected).is_none());
        settings.music_apps=vec![
            (selected.into(),"网易云音乐".into()),
            (r"F:\Old\CloudMusic.exe".into(),"离线磁盘".into()),
            (r"D:\QQMusic.exe".into(),"QQ音乐".into()),
            (r"\\remote\CloudMusic.exe".into(),"无效".into()),
        ];
        assert!(launcher.reason(&settings,&selected.to_uppercase()).is_some());
        assert_eq!(auto.launch_target(&settings.music_apps,|p|p==Path::new(selected)),Path::new(selected));
        assert_eq!(auto.launch_target(&settings.music_apps,|_|true),Path::new(r"F:\Old\CloudMusic.exe"));
        assert_eq!(auto.launch_target(&settings.music_apps,|_|false),Path::new(original));
        launcher.players[0].target=PathBuf::from(r"shell:AppsFolder\Tencent.QQMusic");
        launcher.players[0].index=1;
        assert_eq!(launcher.players[0].launch_target(&settings.music_apps,|_|true),Path::new(r"D:\QQMusic.exe"));
        settings.music_apps.clear();
        assert_eq!(launcher.players[0].launch_target(&settings.music_apps,|_|true),Path::new(r"shell:AppsFolder\Tencent.QQMusic"));
    }

    #[test]
    fn music_island_desktop_paths_and_store_ids_are_distinct(){
        for path in [r"C:\Program Files\NetEase\CloudMusic\cloudmusic.exe",
            r"D:\CloudMusic\cloudmusic.exe",r"E:\我的音乐\QQMusic.exe",r"D:\播放器\Spotify.exe"]{
            let (_,target)=registered_player(path,|_|true).unwrap();
            assert_eq!(target,Path::new(path));
            assert!(registered_player(path,|_|false).is_none(),"stale desktop entry");
        }
        for id in [crate::smtc::apple_music::APP_ID,"SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify","Tencent.QQMusic"]{
            let (_,target)=registered_player(id,|_|panic!("app IDs are not files")).unwrap();
            assert_eq!(target,PathBuf::from(format!(r"shell:AppsFolder\{id}")));
        }
        for invalid in [r"\\host\share\cloudmusic.exe",r".\cloudmusic.exe",r"D:cloudmusic.exe",
            r"shell:AppsFolder\D:\CloudMusic\cloudmusic.exe",r"C:\x\Uninstall.exe",
            r"D:\CloudMusic\cloudmusic.exe --launch",r"https://example.com/QQMusic.exe"]{
            assert!(registered_player(invalid,|_|true).is_none());
        }
    }

    #[test]
    #[ignore="只读 Windows 应用列表，仅核对网易云本机程序路径和图标"]
    fn live_music_island_netease_launch_target(){
        let apps=discover(&egui::Context::default());
        let netease=apps.iter().find(|p|p.index==0).expect("NetEase Music entry");
        assert!(executable(&netease.target) && netease.target.is_file());
        assert!(netease.target.file_name().unwrap().eq_ignore_ascii_case("cloudmusic.exe"));
        assert!(netease.icon.is_some());
        println!("NetEase direct executable and icon confirmed, launch skipped");
    }
}
