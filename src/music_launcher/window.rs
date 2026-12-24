//! 优先还原当前播放器的主窗口。仅允许使用预先指定的商店应用标识激活播放器。
use crate::smtc::player_process;
use windows::Win32::{Foundation::{BOOL,HWND,LPARAM},Graphics::Dwm::{DwmGetWindowAttribute,DWMWA_CLOAKED},UI::WindowsAndMessaging::*};

fn window_pid(window:HWND)->u32 {
    let mut pid=0;
    unsafe{GetWindowThreadProcessId(window,Some(&mut pid));}
    pid
}

fn matches_source(pid:u32,source:&str,exe:Option<&str>)->bool {
    match exe {
        Some(name)=>player_process::image_is(pid,name),
        None=>player_process::app_id_is(pid,source),
    }
}

unsafe fn frame(window:HWND,exe:Option<&str>,known:bool)->Option<bool> {
    let style=GetWindowLongW(window,GWL_STYLE) as u32;
    let extended=GetWindowLongW(window,GWL_EXSTYLE) as u32;
    if style&(WS_CHILD|WS_DISABLED).0!=0 || extended&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE).0!=0
        || GetWindow(window,GW_OWNER).is_ok(){return None;}
    let mut cloaked=0u32;
    let _=DwmGetWindowAttribute(window,DWMWA_CLOAKED,(&mut cloaked as *mut u32).cast(),4);
    if cloaked!=0{return None;}
    let mut placement=WINDOWPLACEMENT{length:std::mem::size_of::<WINDOWPLACEMENT>() as u32,..Default::default()};
    GetWindowPlacement(window,&mut placement).ok()?;
    let r=placement.rcNormalPosition;
    if r.right-r.left<300 || r.bottom-r.top<220{return None;}
    // 这些主窗口类也用于各自的播放控制，优先于同进程的歌词、迷你播放等独立窗口。
    let main_class=match exe {
        Some("cloudmusic.exe")=>Some("OrpheusBrowserHost"),
        Some("kugou.exe")=>Some("kugou_ui"),
        Some("kwmusic.exe")=>Some("kwmusicmaindlg"),
        Some("bodian_pc.exe")=>Some("BODIAN_FLUTTER_WIN32_WINDOW"),
        _=>None,
    };
    if let Some(expected)=main_class {
        let mut class=[0u16;128];
        let n=GetClassNameW(window,&mut class).max(0) as usize;
        if String::from_utf16_lossy(&class[..n]).eq_ignore_ascii_case(expected){return Some(true);}
    }
    if style&WS_MINIMIZEBOX.0==0 && extended&WS_EX_APPWINDOW.0==0{return None;}
    // 收到托盘后只允许已知播放器的完整主窗，未知应用只匹配可见或最小化的窗口。
    if !IsWindowVisible(window).as_bool() && (!known || style&WS_MAXIMIZEBOX.0==0){return None;}
    Some(false)
}

// The Apple Music main window is WinUI. Other hidden package windows can also
// pass the generic frame checks, especially while the real window is minimized.
unsafe fn apple_main(window:HWND)->bool {
    if !IsWindowVisible(window).as_bool(){return false;}
    let mut name=[0u16;128];
    let len=GetClassNameW(window,&mut name).max(0) as usize;
    String::from_utf16_lossy(&name[..len])=="WinUIDesktopWin32WindowClass"
}

fn find(source:&str)->Option<HWND>{
    if !super::can_open(source){return None;}
    let exe=crate::music_volume::executable(source);
    let apple=crate::MUSIC_ISLAND && crate::smtc::apple_music::is_source(source);
    let pids=if apple {Some(player_process::pids_named("AppleMusic.exe"))}else{exe.as_deref().map(player_process::pids_named)};
    if pids.as_ref().is_some_and(Vec::is_empty){return None;}
    let known=super::player_index(exe.as_deref().unwrap_or(source)).is_some();
    unsafe extern "system" fn collect(window:HWND,data:LPARAM)->BOOL {
        (*(data.0 as *mut Vec<HWND>)).push(window);
        BOOL(1)
    }
    let mut windows=Vec::<HWND>::new();
    unsafe{EnumWindows(Some(collect),LPARAM((&mut windows as *mut Vec<HWND>) as isize))}.ok()?;
    let mut candidates=Vec::new();
    for window in windows {
        let pid=window_pid(window);
        if pids.as_ref().is_some_and(|ids|!ids.contains(&pid)){continue;}
        let Some(primary)=(unsafe{frame(window,exe.as_deref(),known)})else{continue;};
        if matches_source(pid,source,exe.as_deref()){
            if apple && !unsafe{IsWindowVisible(window).as_bool()}{continue;}
            candidates.push((window,primary || apple && unsafe{apple_main(window)}));
        }
    }
    if candidates.iter().any(|(_,primary)|*primary){candidates.retain(|(_,primary)|*primary);}
    let [(window,_)]=candidates.as_slice() else{return None;};
    matches_source(window_pid(*window),source,exe.as_deref()).then_some(*window)
}

fn restore(source:&str)->bool {
    let Some(window)=find(source) else{return false;};
    unsafe {
        if IsIconic(window).as_bool(){let _=ShowWindowAsync(window,SW_RESTORE);}
        else if !IsWindowVisible(window).as_bool(){let _=ShowWindowAsync(window,SW_SHOW);}
        // ShowWindowAsync may still be restoring the app. Request focus only after it is visible.
        let mut requested=false;
        for _ in 0..25 {
            if IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() {
                if GetForegroundWindow()==window{return true;}
                if !requested {
                    if !matches_source(window_pid(window),source,crate::music_volume::executable(source).as_deref()) {return false;}
                    requested=true;
                    let _=SetForegroundWindow(window);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        false
    }
}

#[cfg(feature="music-island")]
fn activate_apple() -> bool {
    use windows::{core::{HSTRING,PCWSTR},Win32::{
        System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CoAllowSetForegroundWindow,CLSCTX_LOCAL_SERVER,COINIT_APARTMENTTHREADED},
        UI::Shell::{IApplicationActivationManager,ApplicationActivationManager,AO_NOERRORUI,
            ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_FLAG_NO_UI,SEE_MASK_NOASYNC},
    }};
    // Never accept an executable path, URI, or command-line arguments from the media session.
    let id=crate::smtc::apple_music::APP_ID;
    unsafe {
        if CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_err(){return false;}
        let result={
            let manager:windows::core::Result<IApplicationActivationManager>=
                CoCreateInstance(&ApplicationActivationManager,None,CLSCTX_LOCAL_SERVER);
            manager.is_ok_and(|manager|{
                let _=CoAllowSetForegroundWindow(&manager,None);
                manager.ActivateApplication(&HSTRING::from(id),PCWSTR::null(),AO_NOERRORUI).is_ok()
            })
        };
        let launched=result || {
            let path=HSTRING::from(format!(r"shell:AppsFolder\{id}"));
            let mut info=SHELLEXECUTEINFOW{
                cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask:SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,lpVerb:windows::core::w!("open"),
                lpFile:PCWSTR(path.as_ptr()),nShow:SW_SHOWNORMAL.0,..Default::default()
            };
            ShellExecuteExW(&mut info).is_ok()
        };
        CoUninitialize();
        launched
    }
}

#[cfg(feature="music-island")]
fn open_with(source:&str,restore:impl FnOnce(&str)->bool,activate:impl FnOnce()->bool)->bool {
    if !super::can_open(source){return false;}
    let apple=crate::smtc::apple_music::is_source(source);
    let target=if apple {crate::smtc::apple_music::APP_ID}else{source};
    restore(target) || (apple && activate())
}

pub(super) fn open(source:&str)->bool {
    #[cfg(feature="music-island")]
    {open_with(source,restore,activate_apple)}
    #[cfg(not(feature="music-island"))]
    {restore(source)}
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[cfg(feature="music-island")]
    #[test]
    fn music_island_only_apple_can_use_the_registered_fallback() {
        let app=crate::smtc::apple_music::APP_ID;
        for source in [app,"AppleMusic.exe","applemusic.exe"] {
            assert!(open_with(source,|id|id==app,||panic!("do not launch again")));
            assert!(open_with(source,|id|{assert_eq!(id,app);false},||true));
            assert!(!open_with(source,|_|false,||false));
        }
        for source in ["spotify.exe","fake!App","AppleInc.AppleMusicWin_nzyj5cx40ttqa!App.other","file:///AppleMusic.exe",r"C:\AppleMusic.exe"] {
            assert!(!open_with(source,|_|false,||panic!("unexpected shell launch")));
        }
    }

    #[cfg(feature="music-island")]
    #[test]
    #[ignore="只读核实 Apple Music 窗口和注册入口，不激活、不切换窗口"]
    fn live_apple_player_registration() {
        use windows::{core::HSTRING,Win32::{
            System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CLSCTX_LOCAL_SERVER,COINIT_APARTMENTTHREADED},
            UI::Shell::{IApplicationActivationManager,ApplicationActivationManager,SHCreateItemFromParsingName,IShellItem},
        }};
        let id=crate::smtc::apple_music::APP_ID;
        let matches=player_process::pids_named("AppleMusic.exe").into_iter().filter(|&pid|player_process::app_id_is(pid,id)).count();
        let found=find(id);
        println!("Apple Music verified processes={matches}, existing window={}, iconic={}",found.is_some(),
            found.is_some_and(|hwnd|unsafe{IsIconic(hwnd).as_bool()}));
        unsafe {
            CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();
            {
                let _service:IApplicationActivationManager=CoCreateInstance(&ApplicationActivationManager,None,CLSCTX_LOCAL_SERVER).unwrap();
                let path=HSTRING::from(format!(r"shell:AppsFolder\{id}"));
                let _item:IShellItem=SHCreateItemFromParsingName(&path,None).unwrap();
                println!("Windows activation manager and Apple Music AppsFolder item available");
            }
            CoUninitialize();
        }
    }

    #[test]
    fn player_window_requires_a_unique_main_frame(){
        let exe=std::env::current_exe().unwrap();
        let name=exe.file_name().unwrap().to_str().unwrap();
        unsafe {
            let create=|extended|CreateWindowExW(extended,w!("STATIC"),w!("播放器"),WS_OVERLAPPEDWINDOW,
                -10000,-10000,980,650,None,None,None,None).unwrap();
            let main=create(WINDOW_EX_STYLE(0));
            let tool=create(WS_EX_TOOLWINDOW);
            let helper=create(WS_EX_NOACTIVATE);
            assert_eq!(find(name),None,"不显示未知程序的隐藏窗口");
            for window in [main,tool,helper] {let _=ShowWindow(window,SW_SHOWNOACTIVATE);}
            assert_eq!(find(name),Some(main));
            assert_eq!(find(exe.to_str().unwrap()),None,"不接受路径");
            assert_eq!(find("其他播放器.exe"),None);
            let another=create(WINDOW_EX_STYLE(0));
            let _=ShowWindow(another,SW_SHOWNOACTIVATE);
            assert_eq!(find(name),None,"同名程序有多个主窗口时不猜测");
            for window in [main,another,tool,helper] {DestroyWindow(window).unwrap();}
        }
    }
}
