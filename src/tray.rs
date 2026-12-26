//! Startup preferences and activation of a running instance. No tray icon.
use std::{
    sync::mpsc::{channel, Receiver, Sender},
    time::Duration,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HINSTANCE, HWND, LPARAM, LRESULT,
    WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::model::AutostartState;
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Dynamic Island");
const STARTUP_APPROVED_RUN: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_COMMAND_MAX: usize = 260;
const MUTEX_NAME: PCWSTR = w!("Local\\DynamicIsland.SingleInstance");
struct Ctx {
    tx: Sender<()>,
}
pub struct Activation {
    hwnd: HWND,
    events: Receiver<()>,
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ctx;
    if ctx_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let ctx = &*ctx_ptr;
    if msg == WM_APP + 4 {
        return LRESULT(ctx.tx.send(()).is_ok() as isize);
    }
    match msg {
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Activation {
    pub fn start() -> Option<Self> {
        let (event_tx, event_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let thread = std::thread::Builder::new()
            .name("island-activation".into())
            .spawn(move || unsafe {
                let Ok(module) = GetModuleHandleW(None) else {
                    let _ = ready_tx.send(Err("GetModuleHandleW 失败".to_string()));
                    return;
                };
                let hinst = HINSTANCE(module.0);
                let class = w!("DynamicIslandTray");
                let wc = WNDCLASSW {
                    style: WNDCLASS_STYLES(0),
                    lpfnWndProc: Some(wndproc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinst,
                    hIcon: HICON::default(),
                    hCursor: HCURSOR::default(),
                    hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH::default(),
                    lpszMenuName: PCWSTR::null(),
                    lpszClassName: class,
                };
                let _ = RegisterClassW(&wc);
                let hwnd = match CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class,
                    w!("Dynamic Island Activation"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    hinst,
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("创建激活窗口失败：{e}")));
                        return;
                    }
                };
                let ctx = Box::new(Ctx { tx: event_tx });
                let ctx_ptr = Box::into_raw(ctx);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
                if ready_tx.send(Ok(hwnd.0 as isize)).is_err() {
                    let _ = DestroyWindow(hwnd);
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                drop(Box::from_raw(ctx_ptr));
            });
        let thread = match thread {
            Ok(t) => t,
            Err(_) => return None,
        };
        let hwnd = match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                eprintln!("tray: {e}");
                return None;
            }
            Err(_) => {
                eprintln!("tray: 启动超时");
                return None;
            }
        };
        drop(thread);
        Some(Self {
            hwnd: HWND(hwnd as *mut _),
            events: event_rx,
        })
    }
    pub fn requested(&self) -> bool {
        self.events.try_iter().count() != 0
    }
}
impl Drop for Activation {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn single_instance() -> bool {
    unsafe {
        match CreateMutexW(None, false, MUTEX_NAME) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    false
                } else {
                    // HANDLE 没有 Drop，故意不 CloseHandle：进程存活期间一直持有互斥体
                    let _ = handle;
                    true
                }
            }
            Err(_) => true,
        }
    }
}

fn run_key(user: HKEY) -> Option<HKEY> {
    unsafe {
        let mut key = HKEY::default();
        let rc = RegCreateKeyExW(
            user,
            RUN_KEY,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        );
        (rc.0 == 0).then_some(key)
    }
}

fn registered_autostart_path(user: HKEY) -> Option<std::path::PathBuf> {
    let mut value = [0u16; RUN_COMMAND_MAX + 1];
    let mut size = std::mem::size_of_val(&value) as u32;
    unsafe {
        RegGetValueW(
            user,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let length = value.iter().position(|&unit| unit == 0)?;
    let command = String::from_utf16(&value[..length]).ok()?;
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => command,
    };
    let path = std::path::PathBuf::from(path);
    path.is_absolute().then_some(path)
}

fn autostart_status_for(user: HKEY) -> AutostartState {
    let Some(path) = registered_autostart_path(user) else {
        return AutostartState::Off;
    };
    let mut approval = [0u8; 12];
    let mut size = approval.len() as u32;
    // Windows 单独保存启动应用的启用状态。仅识别已知禁用值，交由系统设置修改。
    let rc = unsafe {
        RegGetValueW(
            user,
            STARTUP_APPROVED_RUN,
            RUN_VALUE,
            RRF_RT_REG_BINARY,
            None,
            Some(approval.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if rc.0 == 0 && size == 12 && matches!(approval[..4], [3 | 7, 0, 0, 0]) {
        AutostartState::DisabledByWindows
    } else if path.is_file() {
        AutostartState::On
    } else {
        AutostartState::Off
    }
}

pub fn autostart_status() -> AutostartState {
    autostart_status_for(HKEY_CURRENT_USER)
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    set_autostart_for(HKEY_CURRENT_USER, on)
}

fn set_autostart_for(user: HKEY, on: bool) -> Result<(), String> {
    unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            if registered_autostart_path(user).as_ref() == Some(&exe) {
                return Ok(());
            }
            let value = format!("\"{}\"", exe.display());
            let utf16 = wide(&value);
            if utf16.len() > RUN_COMMAND_MAX + 1 {
                return Err(crate::tr!(
                    "程序路径过长，无法设为开机启动",
                    "The app path is too long for Windows startup"
                )
                .into());
            }
            let bytes = std::slice::from_raw_parts(utf16.as_ptr() as *const u8, utf16.len() * 2);
            let key = run_key(user).ok_or_else(|| {
                crate::tr!(
                    "无法打开 Windows 启动项",
                    "Could not access Windows startup entries"
                )
                .to_string()
            })?;
            let rc = RegSetValueExW(key, RUN_VALUE, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(key);
            if rc.0 != 0 {
                return Err(
                    crate::tr!("无法登记 Windows 启动项（{}）", "Could not register the Windows startup entry ({})"; rc.0),
                );
            }
        } else {
            let mut key = HKEY::default();
            let mut rc = RegOpenKeyExW(user, RUN_KEY, 0, KEY_SET_VALUE, &mut key);
            if rc.0 == 0 {
                rc = RegDeleteValueW(key, RUN_VALUE);
                let _ = RegCloseKey(key);
            }
            if rc.0 != 0 && rc != ERROR_FILE_NOT_FOUND {
                return Err(
                    crate::tr!("无法移除 Windows 启动项（{}）", "Could not remove the Windows startup entry ({})"; rc.0),
                );
            }
        }
    }
    Ok(())
}
fn request_existing_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() {
            return false;
        }
        let mut reply = 0usize;
        SendMessageTimeoutW(
            hwnd,
            WM_APP + 4,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            1500,
            Some(&mut reply),
        )
        .0 != 0
            && reply == 1
    }
}

pub fn activate_existing() -> bool {
    unsafe {
        let Ok(tray) = FindWindowW(w!("DynamicIslandTray"), PCWSTR::null()) else {
            return false;
        };
        let Ok(window) = FindWindowW(PCWSTR::null(), w!("Dynamic Island")) else {
            return false;
        };
        let (mut tray_pid, mut window_pid) = (0, 0);
        GetWindowThreadProcessId(tray, Some(&mut tray_pid));
        GetWindowThreadProcessId(window, Some(&mut window_pid));
        if tray_pid == 0 || tray_pid != window_pid {
            return false;
        }
        // 托盘有独立线程，能接收消息不代表界面线程仍可响应。
        if SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            1500,
            None,
        )
        .0 == 0
        {
            return false;
        }
        // 用户再次启动时，把新进程的前台激活权限交给现有实例，无需模拟按键。
        let _ = AllowSetForegroundWindow(tray_pid);
        request_existing_window(tray)
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
