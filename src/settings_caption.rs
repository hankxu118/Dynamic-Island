//! Only the decorated settings viewport uses an explicit Windows title-bar colour.
//! Retain the system caption, hit targets, Snap, accessibility and window menu.
use eframe::egui::{self, Color32};
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR,
        DWMWINDOWATTRIBUTE,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{
            EnumThreadWindows, GetWindowLongW, GetWindowTextW, SystemParametersInfoW, GWL_STYLE,
            SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_CAPTION,
        },
    },
};

#[derive(Clone, Copy, Default)]
pub(super) struct Caption {
    attempts: u8,
}

impl Caption {
    pub(super) fn update(&mut self, ctx: &egui::Context, dark: bool, changed: bool) {
        if changed {
            // A new viewport can run its first layout before the HWND has its title.
            self.attempts = 3;
        }
        if self.attempts == 0 {
            return;
        }
        if let Some(hwnd) = own_caption(&super::title()) {
            self.attempts = 0;
            apply(hwnd, dark, high_contrast());
        } else {
            self.attempts -= 1;
            if self.attempts > 0 {
                ctx.request_repaint();
            }
        }
    }
}

// Immediate child viewports do not share the root's native handle. Limit the
// lookup to decorated top-level windows on this UI thread, including the first
// frame before ShowWindow. Never cache handles across a close or recreation.
fn own_caption(title: &str) -> Option<HWND> {
    struct Lookup {
        expected: Vec<u16>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 {
            let lookup = &mut *(data.0 as *mut Lookup);
            let mut text = [0u16; 128];
            let n = GetWindowTextW(hwnd, &mut text);
            if n > 0 && text.get(..n as usize) == Some(lookup.expected.as_slice()) {
                lookup.found = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut lookup = Lookup {
        expected: title.encode_utf16().collect(),
        found: None,
    };
    // SAFETY: EnumThreadWindows invokes visit synchronously, on this thread.
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visit),
            LPARAM((&mut lookup as *mut Lookup) as isize),
        );
    }
    lookup.found
}

fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some(std::ptr::addr_of_mut!(info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_err() || info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn colorref(rgb: Color32) -> u32 {
    u32::from_le_bytes([rgb.r(), rgb.g(), rgb.b(), 0])
}

fn apply(hwnd: HWND, dark: bool, system_colours: bool) {
    let set = |attribute: DWMWINDOWATTRIBUTE, value: u32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute,
            std::ptr::addr_of!(value).cast(),
            std::mem::size_of_val(&value) as u32,
        )
    };
    let colour = |value| {
        if system_colours {
            DWMWA_COLOR_DEFAULT
        } else {
            colorref(value)
        }
    };
    // Windows without per-window caption support keeps the standard native theme.
    if set(
        DWMWA_CAPTION_COLOR,
        colour(crate::settings_theme::chrome(dark)),
    )
    .is_ok()
    {
        let ink = if dark {
            Color32::from_rgb(241, 242, 244)
        } else {
            Color32::from_rgb(22, 24, 29)
        };
        let _ = set(DWMWA_TEXT_COLOR, colour(ink));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        core::w,
        Win32::{
            Graphics::Dwm::DwmGetWindowAttribute,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_POPUP,
            },
        },
    };

    #[test]
    fn music_settings_caption_uses_the_rail_in_windows_byte_order() {
        assert_eq!(colorref(crate::settings_theme::chrome(false)), 0x00f3ebe6);
        assert_eq!(colorref(crate::settings_theme::chrome(true)), 0x002b231f);
    }

    #[test]
    fn music_settings_caption_only_updates_the_decorated_settings_window() {
        struct Window(HWND);
        impl Drop for Window {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        let create = |name, style| {
            Window(unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    name,
                    style,
                    0,
                    0,
                    320,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            })
        };
        let read = |hwnd, attribute| {
            let mut value = 0u32;
            unsafe {
                DwmGetWindowAttribute(hwnd, attribute, std::ptr::addr_of_mut!(value).cast(), 4)
                    .ok()?;
            }
            Some(value)
        };
        let name = w!("Island Viewport Test 设置");
        let root = create(name, WS_POPUP);
        let other = create(w!("Island Viewport Test"), WS_OVERLAPPEDWINDOW);
        let label = "Island Viewport Test 设置";
        assert!(own_caption(label).is_none());
        let settings = create(name, WS_OVERLAPPEDWINDOW);
        let target = own_caption(label).unwrap();
        assert_eq!(target, settings.0);
        let unchanged = [root.0, other.0].map(|h| read(h, DWMWA_CAPTION_COLOR));
        let supported = read(target, DWMWA_CAPTION_COLOR).is_some();
        for dark in [false, true, false] {
            apply(target, dark, false);
            if supported {
                assert_eq!(
                    read(target, DWMWA_CAPTION_COLOR),
                    Some(colorref(crate::settings_theme::chrome(dark)))
                );
            }
        }
        assert_eq!(
            [root.0, other.0].map(|h| read(h, DWMWA_CAPTION_COLOR)),
            unchanged
        );
        apply(target, false, true);
        if supported {
            assert_eq!(read(target, DWMWA_CAPTION_COLOR), Some(DWMWA_COLOR_DEFAULT));
        }
        drop(settings);
        assert!(own_caption(label).is_none());
    }
}
