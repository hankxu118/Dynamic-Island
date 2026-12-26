//! Windows music island, synchronized lyrics and compact idle clock.
pub const HTTP_USER_AGENT: &str = concat!("DynamicIsland/", env!("DYNAMIC_ISLAND_BUILD_LABEL"), " (Windows)");
pub const APP_VERSION: &str = env!("DYNAMIC_ISLAND_BUILD_LABEL");
pub const APP_NAME: &str = "Dynamic Island";

pub mod anim;
pub mod app;
mod avoidance;
mod bar_layout;
pub mod child_process;
#[cfg(windows)]
pub mod composition;
#[cfg(windows)]
mod crop_front_buffer;
pub mod display_layout;
mod extras;
mod fluid;
pub mod follow_display;
pub mod glass;
pub mod icons;
#[cfg(windows)]
pub mod layered;
pub mod locale;
pub mod lyrics;
mod lyrics_style;
pub mod model;
mod music_launcher;
pub mod music_volume;
#[cfg(windows)]
pub mod native;
pub mod oled_shift;
mod pages;
pub mod paint;
pub mod poll_clock;
#[cfg(test)]
#[path = "bin/record/raster.rs"]
mod preview_raster;
pub mod renderer;
pub mod resources;
pub mod rtl_text;
pub mod settings_theme;
mod settings_window;
pub mod shape;
pub mod side_dock;
pub mod skin_paint;
pub mod smtc;
#[cfg(windows)]
pub mod system;
pub mod taskbar_lane;
pub mod theme;
pub mod touch;
#[cfg(windows)]
pub mod tray;
#[cfg(test)]
mod ui_tests;
#[cfg(windows)]
mod window_bounds;
