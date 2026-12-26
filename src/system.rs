//! Foreground windows, fullscreen detection and player selection.
use std::time::{Duration, Instant};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
pub fn screen_locked() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows::Win32::System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE,
        WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
    };
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, locked)) = *cache {
        if at.elapsed() < Duration::from_secs(2) {
            return locked;
        }
    }
    let locked = unsafe {
        let mut buf = windows::core::PWSTR::null();
        let mut len = 0u32;
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut len,
        )
        .is_ok()
            && !buf.is_null()
        {
            let info = &*(buf.0 as *const WTSINFOEXW);
            let locked =
                info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
            WTSFreeMemory(buf.0 as *mut core::ffi::c_void);
            locked
        } else {
            false
        }
    };
    *cache = Some((Instant::now(), locked));
    locked
}
/// 前台窗口在全屏判定里需要的信息。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Foreground {
    hwnd: isize,
    pid: u32,
    /// 最终所有者窗口（没有所有者时是它自己）。
    root_owner: isize,
    /// 会在任务栏单独显示按钮的普通程序窗口（不是工具窗口、对话框或浮动面板）。
    app_window: bool,
}

/// 前台从全屏窗口切到别的窗口时，是否仍按原来的全屏处理（灵动岛保持隐藏）。
///
/// 3ds Max、Photoshop 这类软件全屏时，插件面板、浮动工具条、
/// 属性对话框都是同一个程序的附属窗口；每点一下前台就在它们和主窗口之间来回切，
/// 过去灵动岛会跟着「出现 → 消失」闪一次。只要原来的全屏窗口还盖着屏幕，
/// 而新的前台是它的附属窗口（被它拥有，或同一程序里不单独占任务栏的窗口），就继续隐藏。
/// 切到另一个程序、或同一程序里另开的普通窗口（如浏览器的新窗口）时照常显示。
fn keeps_fullscreen(last: Foreground, still_covers: bool, now: Option<Foreground>) -> bool {
    if !still_covers {
        return false;
    }
    match now {
        // 激活切换的瞬间前台可能是空的，不当成离开全屏。
        None => true,
        Some(now) => {
            now.hwnd == last.hwnd || now.root_owner == last.hwnd || (now.pid == last.pid && !now.app_window)
        }
    }
}

unsafe fn foreground_info(hwnd: HWND) -> Foreground {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let root = GetAncestor(hwnd, GA_ROOTOWNER);
    let root_owner = if root.0.is_null() {
        hwnd.0 as isize
    } else {
        root.0 as isize
    };
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let owned = !GetWindow(hwnd, GW_OWNER).unwrap_or_default().0.is_null();
    let app_window =
        ex & WS_EX_APPWINDOW.0 as isize != 0 || (!owned && ex & WS_EX_TOOLWINDOW.0 as isize == 0);
    Foreground {
        hwnd: hwnd.0 as isize,
        pid,
        root_owner,
        app_window,
    }
}

/// 窗口盖满它所在的整块屏幕时返回该屏幕范围。
pub(crate) unsafe fn covering_monitor(hwnd: HWND) -> Option<crate::display_layout::Bounds> {
    if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
        return None;
    }
    let covers = r.left <= info.rcMonitor.left
        && r.top <= info.rcMonitor.top
        && r.right >= info.rcMonitor.right
        && r.bottom >= info.rcMonitor.bottom;
    // 任务栏自动隐藏时，普通最大化窗口的外框也可能覆盖整屏，但标题栏占掉了客户区顶部。
    // 以客户区是否盖满整屏为准，不看样式位：有的游戏全屏时保留标题栏样式和最大化标志、
    // 实际并不画标题栏，按样式位判断会把它们当成普通最大化（0.6.65 的无畏契约回归）。
    if covers && IsZoomed(hwnd).as_bool() && !client_covers(hwnd, &info.rcMonitor) {
        #[cfg(not(test))]
        log_maximized_exclusion(hwnd, r, info.rcMonitor);
        return None;
    }
    covers.then_some(crate::display_layout::Bounds {
        left: info.rcMonitor.left,
        top: info.rcMonitor.top,
        right: info.rcMonitor.right,
        bottom: info.rcMonitor.bottom,
    })
}

/// 客户区（不含标题栏和边框）是否盖满整块屏幕。
unsafe fn client_covers(hwnd: HWND, monitor: &RECT) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let mut c = RECT::default();
    if GetClientRect(hwnd, &mut c).is_err() {
        return false;
    }
    let (mut tl, mut br) = (
        POINT { x: c.left, y: c.top },
        POINT {
            x: c.right,
            y: c.bottom,
        },
    );
    if !ClientToScreen(hwnd, &mut tl).as_bool() || !ClientToScreen(hwnd, &mut br).as_bool() {
        return false;
    }
    tl.x <= monitor.left && tl.y <= monitor.top && br.x >= monitor.right && br.y >= monitor.bottom
}

/// 诊断：盖满屏幕却按普通最大化处理（不隐藏灵动岛）的窗口，每个窗口只记一次，便于核对用户反馈。
#[cfg(not(test))]
unsafe fn log_maximized_exclusion(hwnd: HWND, window: RECT, monitor: RECT) {
    use std::sync::Mutex;
    static LOGGED: Mutex<isize> = Mutex::new(0);
    let mut logged = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    if *logged == hwnd.0 as isize {
        return;
    }
    *logged = hwnd.0 as isize;
    let mut c = RECT::default();
    let _ = GetClientRect(hwnd, &mut c);
    let line = format!(
        "{} 普通最大化不隐藏：样式=0x{:08x} 扩展=0x{:08x} 窗口={:?} 客户区={}×{} 屏幕={:?}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
        GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
        (window.left, window.top, window.right, window.bottom),
        c.right - c.left,
        c.bottom - c.top,
        (monitor.left, monitor.top, monitor.right, monitor.bottom)
    );
    crate::resources::append_log(
        &crate::model::config_dir().join("diagnostics"),
        "fullscreen.log",
        &line,
    );
}

unsafe fn is_shell_surface(hwnd: HWND) -> bool {
    if hwnd == GetShellWindow() {
        return true;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    ["Progman", "WorkerW", "Shell_TrayWnd"]
        .iter()
        .any(|name| class[..len].iter().copied().eq(name.encode_utf16()))
}

// 无边框游戏通常和全屏视频一样铺满显示器，只在窗口或进程有游戏特征时认作游戏。
fn game_window_hint(class: &str, exe: &str) -> Option<bool> {
    let exe = exe.to_ascii_lowercase();
    if is_browser_process(&exe)
        || matches!(
            exe.as_str(),
            "vlc.exe"
                | "mpv.exe"
                | "potplayermini64.exe"
                | "powerpnt.exe"
                | "unrealeditor.exe"
                | "ue4editor.exe"
                | "unity.exe"
        )
    {
        return Some(false);
    }
    let game = matches!(class, "UnrealWindow" | "UnityWndClass" | "Valve001")
        || exe.ends_with("-win64-shipping.exe")
        || exe.ends_with("-win32-shipping.exe")
        || matches!(
            exe.as_str(),
            "deltaforceclient.exe" | "deltaforce.exe" | "cs2.exe"
        );
    game.then_some(true)
}

struct FullscreenWindow {
    foreground: Foreground,
    game_hint: Option<bool>,
    exclusive: Option<(Instant, bool)>,
}

impl FullscreenWindow {
    unsafe fn new(hwnd: HWND, foreground: Foreground, detect_games: bool) -> Self {
        let game_hint = if detect_games {
            let mut class = [0u16; 128];
            let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..len]);
            owner_hint(foreground.pid, |exe| game_window_hint(&class, exe))
                .unwrap_or_else(|| game_window_hint(&class, ""))
        } else {
            Some(false)
        };
        Self {
            foreground,
            game_hint,
            exclusive: None,
        }
    }

    fn is_game(&mut self) -> bool {
        use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
        if let Some(game) = self.game_hint {
            return game;
        }
        if let Some((at, game)) = self.exclusive {
            if at.elapsed() < Duration::from_millis(500) {
                return game;
            }
        }
        let game = unsafe { SHQueryUserNotificationState() }
            .is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN);
        self.exclusive = Some((Instant::now(), game));
        game
    }

    fn last_game_state(&self) -> bool {
        self.game_hint
            .or(self.exclusive.map(|(_, game)| game))
            .unwrap_or(false)
    }
}

// 后台负责在窗口原地切换全屏时唤醒界面，前台切换事件可立即刷新同一份采样。
pub fn fullscreen(foreground_changed: bool, detect_games: bool) -> Option<crate::display_layout::Fullscreen> {
    use std::sync::Mutex;
    struct Tracker {
        detect_games: bool,
        last: Option<FullscreenWindow>,
        sample: Option<(Instant, Option<crate::display_layout::Fullscreen>)>,
    }
    static TRACKER: Mutex<Tracker> = Mutex::new(Tracker {
        detect_games: false,
        last: None,
        sample: None,
    });
    let mut tracker = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    if tracker.detect_games != detect_games {
        tracker.detect_games = detect_games;
        tracker.last = None;
        tracker.sample = None;
    }
    if !foreground_changed {
        if let Some((at, activity)) = tracker.sample {
            if at.elapsed() < Duration::from_millis(90) {
                return activity;
            }
        }
    }
    let activity = unsafe { fullscreen_for_window(GetForegroundWindow(), &mut tracker.last, detect_games) };
    tracker.sample = Some((Instant::now(), activity));
    activity
}

unsafe fn fullscreen_for_window(
    hwnd: HWND,
    last: &mut Option<FullscreenWindow>,
    detect_games: bool,
) -> Option<crate::display_layout::Fullscreen> {
    use crate::display_layout::Fullscreen;
    let now = (!hwnd.0.is_null()).then(|| foreground_info(hwnd));
    if now.is_some_and(|info| info.pid == GetCurrentProcessId() || is_shell_surface(hwnd)) {
        *last = None;
        return None;
    }
    // 附属窗口取得焦点时，沿用主窗口前台时的游戏判定，包括占满屏幕的浮层。
    if let Some(previous) = last.as_ref() {
        let owner = previous.foreground;
        if now != Some(owner) {
            let monitor = covering_monitor(HWND(owner.hwnd as *mut _));
            if keeps_fullscreen(owner, monitor.is_some(), now) {
                return monitor.map(|monitor| Fullscreen {
                    monitor,
                    game: previous.last_game_state(),
                });
            }
        }
    }
    if let Some(info) = now {
        if let Some(monitor) = covering_monitor(hwnd) {
            if last.as_ref().is_some_and(|w| w.foreground != info) {
                *last = None;
            }
            let window = last.get_or_insert_with(|| FullscreenWindow::new(hwnd, info, detect_games));
            return Some(Fullscreen {
                monitor,
                game: window.is_game(),
            });
        }
    }
    *last = None;
    None
}

#[cfg(test)]
mod fullscreen_follow_tests {
    use super::*;

    const MAX: Foreground = Foreground {
        hwnd: 100,
        pid: 7,
        root_owner: 100,
        app_window: true,
    };

    #[test]
    fn fullscreen_identity_is_scoped_to_the_requested_owner_and_can_be_skipped() {
        assert_eq!(owner_hint::<bool>(0, |_| panic!("invalid owner")), None);
        let expected = std::env::current_exe().unwrap();
        assert_eq!(owner_hint(std::process::id(), |name| {
            expected.file_name().unwrap() == name && !name.contains(['/', '\\'])
        }), Some(true));
        let mut window = unsafe { FullscreenWindow::new(HWND::default(), MAX, false) };
        assert!(!window.is_game());
        assert!(window.exclusive.is_none());
    }

    #[test]
    fn fullscreen_cs2_guard_has_no_effect_on_the_visibility_preference() {
        use crate::display_layout::{Bounds, Fullscreen};
        let monitor = Bounds { left: 0, top: 0, right: 1280, bottom: 960 };
        let settings = crate::model::Settings {
            hide_fullscreen: false,
            fullscreen_game_guard: true,
            ..Default::default()
        };
        for (class, exe) in [("SDL_app", "cs2.exe"), ("", "CS2.EXE"), ("Valve001", "")] {
            let game = game_window_hint(class, exe).expect("recognized game");
            let activity = Fullscreen { monitor, game };
            assert!(activity.guards_hover(&settings, Some(monitor)));
            assert!(!activity.hides_island(&settings, Some(monitor), false));
        }
    }

    #[test]
    fn fullscreen_game_hints_distinguish_borderless_games_from_video_and_editors() {
        assert_eq!(game_window_hint("UnrealWindow", ""), Some(true));
        assert_eq!(game_window_hint("UnityWndClass", "Example.exe"), Some(true));
        assert_eq!(
            game_window_hint("CustomWindow", "DeltaForceClient-Win64-Shipping.exe"),
            Some(true)
        );
        assert_eq!(game_window_hint("UnrealWindow", "UnrealEditor.exe"), Some(false));
        assert_eq!(game_window_hint("Chrome_WidgetWin_1", "msedge.exe"), Some(false));
        assert_eq!(game_window_hint("QtWindow", "vlc.exe"), Some(false));
        assert_eq!(game_window_hint("CustomWindow", "Viewer.exe"), None);
    }

    #[test]
    fn maximized_browser_and_borderless_fullscreen_at_the_same_bounds_are_distinct() {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_OVERLAPPEDWINDOW | WS_MAXIMIZE,
                0,
                0,
                320,
                240,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
            let r = info.rcMonitor;
            let cover = || {
                SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                )
                .unwrap()
            };
            cover();
            assert!(IsZoomed(hwnd).as_bool());
            let maximized = covering_monitor(hwnd);
            // Chromium 进入 F11 时移除标题栏和可调整大小的边框，仍可能保留最大化标志。
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                style & !((WS_CAPTION | WS_THICKFRAME).0 as isize),
            );
            cover();
            let fullscreen = covering_monitor(hwnd);
            DestroyWindow(hwnd).unwrap();
            assert!(fullscreen.is_some(), "无边框全屏仍应隐藏灵动岛");
            assert!(maximized.is_none(), "普通最大化即使盖满屏幕也应显示灵动岛");
        }
    }

    #[test]
    fn game_that_keeps_caption_style_but_draws_no_caption_still_hides_the_island() {
        use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // 不留非客户区：样式里有标题栏，但客户区就是整个窗口（自绘或无边框全屏的游戏）。
            if m == WM_NCCALCSIZE && w.0 != 0 {
                return LRESULT(0);
            }
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            let class = windows::core::w!("DynamicIslandCaptionlessGame");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                windows::core::w!(""),
                WS_OVERLAPPEDWINDOW | WS_MAXIMIZE,
                0,
                0,
                320,
                240,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
            let r = info.rcMonitor;
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            )
            .unwrap();
            let zoomed = IsZoomed(hwnd).as_bool();
            let captioned = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            let result = covering_monitor(hwnd);
            DestroyWindow(hwnd).unwrap();
            assert!(zoomed && captioned, "复现条件：最大化且保留标题栏样式");
            assert!(result.is_some(), "客户区盖满整屏的全屏游戏应隐藏灵动岛");
        }
    }

    #[test]
    fn plugin_panels_and_dialogs_of_the_fullscreen_app_keep_the_island_hidden() {
        // 被主窗口拥有的插件面板 / 对话框
        let owned = Foreground {
            hwnd: 200,
            pid: 7,
            root_owner: 100,
            app_window: false,
        };
        assert!(keeps_fullscreen(MAX, true, Some(owned)));
        // 同一程序里不占任务栏的浮动工具窗口（没有设所有者）
        let tool = Foreground {
            hwnd: 201,
            pid: 7,
            root_owner: 201,
            app_window: false,
        };
        assert!(keeps_fullscreen(MAX, true, Some(tool)));
        // 插件放在独立进程里、但窗口挂在主窗口下面
        let other_process = Foreground {
            hwnd: 202,
            pid: 9,
            root_owner: 100,
            app_window: false,
        };
        assert!(keeps_fullscreen(MAX, true, Some(other_process)));
        // 激活切换瞬间前台为空
        assert!(keeps_fullscreen(MAX, true, None));
    }

    #[test]
    fn switching_to_another_app_or_leaving_fullscreen_shows_the_island() {
        let other_app = Foreground {
            hwnd: 300,
            pid: 9,
            root_owner: 300,
            app_window: true,
        };
        assert!(
            !keeps_fullscreen(MAX, true, Some(other_app)),
            "切到别的程序时照常显示"
        );
        // 同一程序新开的普通窗口（如浏览器的第二个窗口）也照常显示
        let second_window = Foreground {
            hwnd: 301,
            pid: 7,
            root_owner: 301,
            app_window: true,
        };
        assert!(!keeps_fullscreen(MAX, true, Some(second_window)));
        // 原来的全屏窗口已经还原、最小化或关闭
        let owned = Foreground {
            hwnd: 200,
            pid: 7,
            root_owner: 100,
            app_window: false,
        };
        assert!(!keeps_fullscreen(MAX, false, Some(owned)));
        assert!(!keeps_fullscreen(MAX, false, None));
    }
}

unsafe fn visible_avoidance_rect(hwnd: HWND) -> Option<RECT> {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return None;
    }
    let mut cloaked = 0u32;
    let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
        hwnd,
        windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        4,
    );
    if cloaked != 0 {
        return None;
    }
    let mut rect = RECT::default();
    GetWindowRect(hwnd, &mut rect).ok()?;
    Some(rect)
}

// Only reached for an actual full-screen owner or an overlapping topmost
// toolbar. Use the OS snapshot for that PID only. Do not open the process,
// query its path or retain an application name.
fn owner_hint<T>(pid: u32, classify: impl FnOnce(&str) -> T) -> Option<T> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    if pid == 0 { return None; }
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok && entry.th32ProcessID != pid {
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        if !ok { return None; }
        let n = entry.szExeFile.iter().position(|&c| c==0).unwrap_or(entry.szExeFile.len());
        Some(classify(&String::from_utf16_lossy(&entry.szExeFile[..n])))
    }
}
pub(crate) fn shortcut_target(
    path: &std::path::Path,
) -> std::result::Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ},
            UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH},
        },
    };
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut target = vec![0; 32768];
    let mut arguments = [0; 2];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?
            .Load(PCWSTR(path.as_ptr()), STGM_READ)?;
        link.GetArguments(&mut arguments)?;
        if arguments[0] != 0 {
            return Err("请选择无启动参数的本机应用快捷方式".into());
        }
        link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    let end = target
        .iter()
        .position(|&code| code == 0)
        .filter(|&end| end > 0)
        .ok_or_else(|| "快捷方式没有可用的本机目标")?;
    Ok(String::from_utf16(&target[..end])?.into())
}

pub fn pick_music_app() -> Result<Option<std::path::PathBuf>> {
    use windows::Win32::UI::Shell::*;
    let title = crate::tr!("选择本机应用或快捷方式", "Choose a local app or shortcut");
    Ok(pick_items_for(title, FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS)?
        .into_iter()
        .next())
}
unsafe fn dialog_owner_for(candidate: HWND, current_pid: u32) -> Option<HWND> {
    if candidate.0.is_null() || !IsWindow(candidate).as_bool() {
        return None;
    }
    let root = GetAncestor(candidate, GA_ROOTOWNER);
    let owner = if !root.0.is_null() && IsWindow(root).as_bool() {
        root
    } else {
        candidate
    };
    let mut pid = 0u32;
    GetWindowThreadProcessId(owner, Some(&mut pid));
    if pid != current_pid || !IsWindowVisible(owner).as_bool() || IsIconic(owner).as_bool() {
        return None;
    }
    let overlay_bits = (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize;
    if GetWindowLongPtrW(owner, GWL_EXSTYLE) & overlay_bits != 0 {
        return None;
    }
    Some(owner)
}

unsafe fn dialog_owner_window() -> Option<HWND> {
    let current_pid = GetCurrentProcessId();
    dialog_owner_for(GetActiveWindow(), current_pid)
        .or_else(|| dialog_owner_for(GetForegroundWindow(), current_pid))
}

fn pick_items_for(
    title: &str,
    options: windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS,
) -> Result<Vec<std::path::PathBuf>> {
    unsafe {
        use windows::Win32::UI::Shell::*;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetOptions(FOS_FORCEFILESYSTEM | options)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        if let Err(e) = dialog.Show(dialog_owner_window().unwrap_or_default()) {
            if e.code().0 as u32 == 0x800704c7 {
                return Ok(vec![]);
            }
            return Err(e);
        }
        let items = dialog.GetResults()?;
        let mut out = vec![];
        for i in 0..items.GetCount()? {
            let ptr = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let text = ptr.to_string()?;
            windows::Win32::System::Com::CoTaskMemFree(Some(ptr.0 as _));
            out.push(text.into());
        }
        Ok(out)
    }
}
pub(crate) fn executable_description(path: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut bytes = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), 0, size, bytes.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(
            bytes.as_ptr().cast(),
            windows::core::w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return None;
        }
        let translation = std::slice::from_raw_parts(ptr as *const u16, 2);
        let key: Vec<u16> = format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
            translation[0], translation[1]
        )
        .encode_utf16()
        .chain(Some(0))
        .collect();
        if !VerQueryValueW(bytes.as_ptr().cast(), PCWSTR(key.as_ptr()), &mut ptr, &mut len).as_bool()
            || len <= 1
        {
            return None;
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize))
            .trim_end_matches('\0')
            .trim()
            .to_string();
        (!name.is_empty()).then_some(name)
    }
}

pub(crate) fn is_browser_process(name: &str) -> bool {
    [
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "brave.exe",
        "vivaldi.exe",
        "opera.exe",
        "arc.exe",
        "zen.exe",
        "chromium.exe",
        "librewolf.exe",
        "floorp.exe",
        "waterfox.exe",
        "duckduckgo.exe",
        "360se.exe",
        "360chrome.exe",
        "qqbrowser.exe",
        "sogouexplorer.exe",
        "quark.exe",
    ]
    .iter()
    .any(|browser| name.eq_ignore_ascii_case(browser))
}

pub(crate) fn is_meeting_window(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        // The overlap test already ran. Cache only the Boolean verdict, so
        // a visible toolbar does not cause per-frame process-list work.
        static TOOLBAR: std::sync::Mutex<Option<(u32, Instant, bool)>> = std::sync::Mutex::new(None);
        let mut cache = TOOLBAR.lock().unwrap_or_else(|e| e.into_inner());
        let meeting = match *cache {
            Some((id, at, result)) if id == pid && at.elapsed() < Duration::from_secs(2) => result,
            _ => {
                let result = owner_hint(pid, |name| name.eq_ignore_ascii_case("wemeetapp.exe"))
                    .unwrap_or(false);
                *cache = Some((pid, Instant::now(), result));
                result
            }
        };
        meeting && visible_avoidance_rect(hwnd).is_some()
    }
}
