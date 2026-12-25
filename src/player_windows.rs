//! All title and class checks for the legacy playback fallbacks go through
//! this file. An unrelated window may contribute an owner ID, never text.
use super::player_process;
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId},
};

pub(super) fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn guarded<T>(
    pids: &[u32],
    owner: impl Fn() -> u32,
    verify: impl FnOnce(u32) -> bool,
    inspect: impl FnOnce(u32) -> Option<T>,
) -> Option<T> {
    let pid = owner();
    if pid == 0 || !pids.contains(&pid) || !verify(pid) || owner() != pid {
        return None;
    }
    let result = inspect(pid)?;
    (owner() == pid).then_some(result)
}

struct Search<'a> {
    pids: &'a [u32],
    candidates: Vec<HWND>,
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    let search = &mut *(data.0 as *mut Search<'_>);
    if search.pids.contains(&owner(hwnd)) {
        search.candidates.push(hwnd);
    }
    BOOL(1)
}

/// Share the owner-only pass with manual and registered player activation.
/// No HWND is kept for an unrelated process.
pub(crate) fn candidates(pids: &[u32]) -> Option<Vec<HWND>> {
    if pids.is_empty() {
        return None;
    }
    let mut search = Search {
        pids,
        candidates: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(collect),
            LPARAM(&mut search as *mut Search<'_> as isize),
        )
        .ok()?;
    }
    Some(search.candidates)
}

/// Reject arbitrary identifiers and narrow the window set before any metadata
/// request. Recheck both the process image and ownership against recycled IDs.
pub(super) fn find<T>(exe: &str, mut inspect: impl FnMut(HWND, u32) -> Option<T>) -> Option<T> {
    if !matches!(exe, "KuGou.exe" | "AppleMusic.exe" | "QQMusic.exe") {
        return None;
    }
    let pids = player_process::pids_named(exe);
    candidates(&pids)?.into_iter().find_map(|hwnd| {
        guarded(
            &pids,
            || owner(hwnd),
            |pid| player_process::image_is(pid, exe),
            |pid| inspect(hwnd, pid),
        )
    })
}

pub(super) fn kugou_title<T>(mut f: impl FnMut(u32, &str) -> Option<T>) -> Option<T> {
    find("KuGou.exe", |hwnd, pid| {
        let mut text = [0u16; 1024];
        let len = unsafe { GetWindowTextW(hwnd, &mut text) };
        if len <= 0 || len as usize >= text.len() - 1 || owner(hwnd) != pid {
            return None;
        }
        let title = String::from_utf16(&text[..len as usize]).ok()?;
        f(pid, &title)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn unrelated_players_never_reach_identity_or_title_queries() {
        assert!(candidates(&[]).is_none());
        for id in [0, 17, u32::MAX] {
            assert_eq!(
                guarded::<u8>(
                    &[41, 65],
                    || id,
                    |_| panic!("unrelated process query"),
                    |_| panic!("unrelated window query")
                ),
                None
            );
        }
        for exe in [
            "",
            "TextEditor.exe",
            "AnotherQQMusic.exe",
            "AppleMusic.Update.exe",
            "KuGou",
            "KuGou.exe ",
        ] {
            assert_eq!(find::<u8>(exe, |_, _| panic!("unapproved image")), None);
        }
    }

    #[test]
    fn window_identity_must_match_before_and_after_metadata() {
        let calls = Cell::new(0);
        for (ids, verified, count, output) in [
            ([7, 7, 7], false, 0, None),
            ([7, 6, 7], true, 0, None),
            ([7, 7, 6], true, 1, None),
            ([7, 7, 7], true, 1, Some(7)),
        ] {
            let at = Cell::new(0);
            calls.set(0);
            let hit = guarded(
                &[7],
                || {
                    let i = at.get();
                    at.set(i + 1);
                    ids[i]
                },
                |_| verified,
                |pid| {
                    calls.set(calls.get() + 1);
                    Some(pid)
                },
            );
            assert_eq!(calls.get(), count);
            assert_eq!(hit, output);
        }
    }
}
