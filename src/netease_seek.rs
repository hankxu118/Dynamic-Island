//! NetEase's desktop web view has no writable UIA range in the verified
//! 3.1.45 build. Only the matching full-player client can receive a seek.
//! No foreground change, window restore, global input, or live-audio tests.
use super::{music_log, player_process, player_seek::DpiContext};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        UI::{
            HiDpi::{
                GetDpiForWindow, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::*,
        },
    },
};

const PROFILE: &str = "3.1.45.9072";

#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    width: i32,
    height: i32,
    dpi: u32,
}

impl Geometry {
    fn location(self, seconds: f64, duration: f64) -> Option<POINT> {
        let scale = f64::from(self.dpi) / 96.;
        if !(96..=384).contains(&self.dpi)
            || !(1..=32767).contains(&self.width)
            || !(1..=32767).contains(&self.height)
            || f64::from(self.width) < 960. * scale
            || f64::from(self.height) < 560. * scale
            || !seconds.is_finite()
            || !duration.is_finite()
            || !(0.0..=duration).contains(&seconds)
            || !(1.0..=86400.).contains(&duration)
        {
            return None;
        }
        // Full-width timeline directly above the 82 DIP playback footer.
        // Leave the first and last physical pixel clear of resize edges.
        let x = (f64::from(self.width) * seconds / duration).round() as i32;
        Some(POINT {
            x: x.clamp(2, self.width - 3),
            y: self.height - (82. * scale).round() as i32,
        })
    }
}

#[derive(PartialEq)]
struct Target {
    root: HWND,
    render: HWND,
    pid: u32,
    layout: Geometry,
}

unsafe fn process(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    (pid != 0).then_some(pid)
}

fn detect() -> Option<Target> {
    unsafe {
        let root = FindWindowW(w!("OrpheusBrowserHost"), PCWSTR::null()).ok()?;
        if IsIconic(root).as_bool()
            || !IsWindowEnabled(root).as_bool()
            || GetWindow(root, GW_OWNER).is_ok()
            || GetWindow(root, GW_ENABLEDPOPUP).is_ok_and(|popup| popup != root)
        {
            return None;
        }
        let pid = process(root)?;
        let path = player_process::image_path(pid)?;
        if !path
            .rsplit('\\')
            .next()?
            .eq_ignore_ascii_case("cloudmusic.exe")
            || music_log::file_version(&path) != PROFILE
        {
            return None;
        }
        let mut bounds = RECT::default();
        GetClientRect(root, &mut bounds).ok()?;
        let layout = Geometry {
            width: bounds.right,
            height: bounds.bottom,
            dpi: GetDpiForWindow(root),
        };
        layout.location(0., 180.)?;
        let mut parent = root;
        for class in [
            w!("CefBrowserWindow"),
            w!("Chrome_WidgetWin_0"),
            w!("Chrome_RenderWidgetHostHWND"),
        ] {
            let child = FindWindowExW(parent, HWND::default(), class, PCWSTR::null()).ok()?;
            if process(child)? != pid || !IsWindowEnabled(child).as_bool() {
                return None;
            }
            // Reject alternate layouts, mini players, resized or ambiguous web views.
            if FindWindowExW(parent, child, class, PCWSTR::null()).is_ok() {
                return None;
            }
            let mut rect = RECT::default();
            GetClientRect(child, &mut rect).ok()?;
            if rect != bounds || GetDpiForWindow(child) != layout.dpi {
                return None;
            }
            parent = child;
        }
        Some(Target {
            root,
            render: parent,
            pid,
            layout,
        })
    }
}

// A successful window delivery is only an attempt. The worker checks the next
// independent player clock sample before reporting success to the island.
fn timeline_gesture(p: POINT, send: impl Fn(u32, usize, LPARAM) -> bool) -> bool {
    let lp = LPARAM((((p.y as u32) << 16) | p.x as u32) as isize);
    if !send(WM_MOUSEMOVE, 0, lp) {
        return false;
    }
    let down = send(WM_LBUTTONDOWN, 1, lp);
    // Always balance a potentially delivered down even if the synchronous call timed out.
    let up = send(WM_LBUTTONUP, 0, lp);
    down && up
}

pub(super) fn request(seconds: f64, duration: f64, current: impl Fn() -> bool) -> bool {
    let _dpi = DpiContext(unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    });
    let Some(target) = detect() else {
        return false;
    };
    let Some(p) = target.layout.location(seconds, duration) else {
        return false;
    };
    if !current() {
        return false;
    }
    timeline_gesture(p, |msg, buttons, lp| unsafe {
        if process(target.render) != Some(target.pid) {
            return false;
        }
        if msg == WM_LBUTTONDOWN && (!current() || detect().as_ref() != Some(&target)) {
            return false;
        }
        SendMessageTimeoutW(
            target.render,
            msg,
            WPARAM(buttons),
            lp,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            180,
            None,
        )
        .0 != 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn netease_geometry_scales_and_rejects_unknown_layouts() {
        let normal = Geometry {
            width: 2560,
            height: 1392,
            dpi: 96,
        };
        let p = normal.location(60., 240.).unwrap();
        assert_eq!((p.x, p.y), (640, 1310));
        assert_eq!(normal.location(0., 240.).unwrap().x, 2);
        assert_eq!(normal.location(240., 240.).unwrap().x, 2557);
        let retina = Geometry {
            width: 2880,
            height: 1620,
            dpi: 144,
        };
        let p = retina.location(120., 240.).unwrap();
        assert_eq!((p.x, p.y), (1440, 1497));
        for g in [
            Geometry {
                width: 400,
                ..normal
            },
            Geometry {
                height: 120,
                ..normal
            },
            Geometry { dpi: 0, ..normal },
        ] {
            assert!(g.location(0., 1.).is_none());
        }
        for (p, d) in [
            (0., 0.),
            (-1., 5.),
            (5.1, 5.),
            (f64::INFINITY, 10.),
            (2., f64::NAN),
        ] {
            assert!(normal.location(p, d).is_none());
        }
    }

    #[test]
    fn netease_gesture_balances_a_failed_press_and_never_moves_the_pointer() {
        let records = std::cell::RefCell::new(Vec::new());
        let p = POINT { x: 640, y: 1310 };
        assert!(!timeline_gesture(p, |msg, key, lp| {
            records
                .borrow_mut()
                .push((msg, key, lp.0 & 0xffff, lp.0 >> 16));
            msg != WM_LBUTTONDOWN
        }));
        assert_eq!(
            records.into_inner(),
            vec![
                (WM_MOUSEMOVE, 0, 640, 1310),
                (WM_LBUTTONDOWN, 1, 640, 1310),
                (WM_LBUTTONUP, 0, 640, 1310)
            ]
        );
        assert!(!timeline_gesture(p, |msg, _, _| {
            assert_eq!(msg, WM_MOUSEMOVE);
            false
        }));
    }

    #[test]
    #[ignore = "Read-only geometry check. Does not dispatch window input or change the player."]
    fn netease_read_only_layout() {
        let _dpi = DpiContext(unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        });
        let target = detect().expect("verified player layout");
        println!(
            "matched {} at {:?} visible={}",
            PROFILE,
            target.layout,
            unsafe { IsWindowVisible(target.root).as_bool() }
        );
    }
}
