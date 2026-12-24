pub(crate) fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::{Foundation::BOOL, UI::WindowsAndMessaging::*};
        // Follow live accessibility changes. Avoid a system call for each lyric row.
        thread_local! {
            static CACHE: std::cell::Cell<Option<(std::time::Instant,bool)>>=const {std::cell::Cell::new(None)};
        }
        CACHE.with(|state| {
            if let Some((at, enabled)) = state.get() {
                if at.elapsed() < std::time::Duration::from_secs(1) {
                    return enabled;
                }
            }
            let mut enabled = BOOL(1);
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some((&mut enabled as *mut BOOL).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                );
            }
            state.set(Some((std::time::Instant::now(), enabled.as_bool())));
            enabled.as_bool()
        })
    }
    #[cfg(not(windows))]
    {
        true
    }
}
