//! A driver can terminate its OpenGL client without unwinding or raising an
//! exception. Only an NVIDIA OpenGL window needs an out-of-process waiter.
//! Normal exit releases the waiter before the executable can be replaced.
use std::{
    ffi::OsString,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::{Child, Command, ExitCode},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, GetCurrentProcess, OpenEventW, OpenProcess, QueryFullProcessImageNameW,
            SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN},
    },
};
use windows_sys::Win32::System::EventLog::{
    EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
    EvtRenderEventXml,
};

const MODE: &str = "--display-guard";
static GUARD: OnceLock<Guard> = OnceLock::new();
struct Guard {
    finish: OwnedHandle,
    child: Child,
}

fn stop_name(pid: u32) -> Vec<u16> {
    format!(r"Local\DynamicIsland.DisplayExit.{pid}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}

fn needs_guard(vendor: &str) -> bool {
    vendor
        .split_ascii_whitespace()
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("NVIDIA"))
}

pub fn arm(vendor: &str) {
    if !needs_guard(vendor) || GUARD.get().is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let pid = std::process::id();
    let name = stop_name(pid);
    // This handle stays in the parent. The child opens a wait-only handle.
    let Ok(event) = (unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) }) else {
        return;
    };
    let finish = unsafe { OwnedHandle::from_raw_handle(event.0) };
    let mut cmd = Command::new(&exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    if let Ok(child) = cmd
        .arg(MODE)
        .arg(pid.to_string())
        .env_remove("DYNAMIC_ISLAND_TEST_CRASH")
        .spawn()
    {
        let _ = GUARD.set(Guard { finish, child });
    }
}

pub fn disarm() {
    if let Some(guard) = GUARD.get() {
        unsafe {
            let _ = SetEvent(HANDLE(guard.finish.as_raw_handle()));
            let _ = WaitForSingleObject(HANDLE(guard.child.as_raw_handle()), 750);
        }
    }
}

fn image(process: HANDLE) -> Option<Vec<u16>> {
    let mut path = vec![0u16; 32768];
    let mut n = path.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut n,
        )
    }
    .ok()?;
    path.truncate(n as usize);
    Some(path)
}

fn bind(pid: u32) -> Option<[OwnedHandle; 2]> {
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let name = stop_name(pid);
    unsafe {
        let event = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())).ok()?;
        let stop = OwnedHandle::from_raw_handle(event.0);
        let parent = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
        .ok()?;
        let owner = OwnedHandle::from_raw_handle(parent.0);
        if image(parent)? != image(GetCurrentProcess())? {
            return None;
        }
        Some([stop, owner])
    }
}

fn wait_for_loss(watch: [OwnedHandle; 2]) -> Option<Duration> {
    let handles = watch.each_ref().map(|h| HANDLE(h.as_raw_handle()));
    let started = Instant::now();
    // The orderly exit event wins even if both objects are signalled.
    let result = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
    (result.0 == WAIT_OBJECT_0.0 + 1).then(|| started.elapsed())
}

// The provider, event ID, execution PID and time are already constrained by
// the OS query. Check the payload too. In particular error 100 is not 10.
fn disconnected(xml: &str, pid: u32) -> bool {
    xml.contains(&format!("(pid={pid} ")) && xml.lines().any(|s| s.trim() == "Error code: 10")
}

fn driver_lost(pid: u32, lookback_ms: u64) -> bool {
    let filter=format!("*[System[Provider[@Name='NVIDIA OpenGL Driver'] and EventID=1 and Execution[@ProcessID={pid}] and TimeCreated[timediff(@SystemTime) <= {lookback_ms}]]]");
    let w: Vec<u16> = filter.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let query = EvtQuery(
            0,
            windows_sys::w!("Application"),
            w.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        );
        if query == 0 {
            return false;
        }
        let mut found = false;
        let mut buffer = [0u16; 4096];
        for _ in 0..4 {
            let (mut evt, mut returned) = (0, 0);
            if EvtNext(query, 1, &mut evt, 250, 0, &mut returned) == 0 || returned != 1 {
                break;
            }
            let (mut size, mut properties) = (0, 0);
            let ok = EvtRender(
                0,
                evt,
                EvtRenderEventXml,
                std::mem::size_of_val(&buffer) as u32,
                buffer.as_mut_ptr().cast(),
                &mut size,
                &mut properties,
            );
            EvtClose(evt);
            if ok != 0 && disconnected(&String::from_utf16_lossy(&buffer[..size as usize / 2]), pid)
            {
                found = true;
                break;
            }
        }
        EvtClose(query);
        found
    }
}

pub fn enter(mut args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    if args.next()? != MODE {
        return None;
    }
    let Some(pid) = args
        .next()
        .and_then(|s| s.to_str()?.parse::<u32>().ok())
        .filter(|id| *id > 0)
    else {
        return Some(ExitCode::FAILURE);
    };
    if args.next().is_some() {
        return Some(ExitCode::FAILURE);
    }
    if let Some(uptime) = bind(pid).and_then(wait_for_loss) {
        // Let Windows settle the new primary monitor and flush the driver event.
        std::thread::sleep(Duration::from_millis(950));
        let recent = (uptime.as_millis().min(14_000) as u64) + 1_000;
        if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } == 0 && driver_lost(pid, recent) {
            crate::diagnostics::recover_display(uptime);
        }
    }
    Some(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_guard_belongs_only_to_nvidia_gl() {
        assert!(needs_guard("NVIDIA Corporation"));
        for other in [
            "ATI Technologies Inc.",
            "Intel",
            "Mesa",
            "Microsoft Corporation",
            "",
        ] {
            assert!(!needs_guard(other));
        }
        assert_eq!(enter(["--settings".into()].into_iter()), None);
        assert_eq!(
            enter([MODE.into(), "0".into()].into_iter()),
            Some(ExitCode::FAILURE)
        );
        assert_eq!(
            enter([MODE.into(), "4".into(), "--settings".into()].into_iter()),
            Some(ExitCode::FAILURE)
        );
        assert!(bind(std::process::id()).is_none());
        assert!(bind(u32::MAX).is_none());
    }
    // Same-image fixture. It owns no window, device, user data or music session.
    #[test]
    #[ignore = "Private subprocess for the handle lifetime test"]
    fn display_guard_fixture() {
        use std::io::Read;
        if std::env::var_os("ISLAND_WAIT_TEST").is_some() {
            let _ = std::io::stdin().read(&mut [0u8; 1]);
        }
    }

    #[test]
    fn display_guard_ordinary_quit_wins_over_process_loss() {
        use std::{os::windows::process::CommandExt, process::Stdio};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        for orderly in [false, true] {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "display_recovery::tests::display_guard_fixture",
                ])
                .env("ISLAND_WAIT_TEST", "1")
                .creation_flags(CREATE_NO_WINDOW.0)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id();
            assert!(bind(pid).is_none());
            let name = stop_name(pid);
            let stop = unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())).unwrap() };
            let _owned = unsafe { OwnedHandle::from_raw_handle(stop.0) };
            let watch = bind(pid).expect("same image and exit event");
            if orderly {
                unsafe {
                    SetEvent(stop).unwrap();
                }
            }
            drop(child.stdin.take());
            assert!(child.wait().unwrap().success());
            assert_eq!(wait_for_loss(watch).is_none(), orderly);
        }
    }

    #[test]
    fn display_guard_only_recovers_the_matching_disconnection() {
        let data="<Data>The GPU has been disconnected.\r\n\r\nError code: 10\r\n (pid=1234 tid=42 dynamicisland.exe 64bit)\r\n</Data>";
        assert!(disconnected(data, 1234));
        assert!(!disconnected(data, 123));
        assert!(!disconnected(&data.replace(": 10", ": 100"), 1234));
        assert!(!disconnected(&data.replace(": 10", ": 3"), 1234));
        assert!(!disconnected("", 1234));
    }
    #[test]
    #[ignore = "Read one identified application event. Never start or terminate a player."]
    fn display_guard_read_only_record() {
        let pid = std::env::var("ISLAND_DISCONNECT_PID")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert!(driver_lost(pid, 86400000));
        assert!(!driver_lost(pid, 1000));
        assert!(!driver_lost(std::process::id(), 86400000));
    }
}
