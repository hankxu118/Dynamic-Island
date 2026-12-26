//! Music preferences, window placement and compatible local storage.
use crate::locale::Language;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MousePassthroughKey(u16);

impl Default for MousePassthroughKey {
    fn default() -> Self {
        Self(0x12)
    }
}

impl MousePassthroughKey {
    pub(crate) const CHOICES: &'static [(&'static str, Self)] = &[
        ("Alt", Self(0x12)),
        ("Ctrl", Self(0x11)),
        ("Shift", Self(0x10)),
        ("F1", Self(0x70)),
        ("F2", Self(0x71)),
        ("F3", Self(0x72)),
        ("F4", Self(0x73)),
        ("F5", Self(0x74)),
        ("F6", Self(0x75)),
        ("F7", Self(0x76)),
        ("F8", Self(0x77)),
        ("F9", Self(0x78)),
        ("F10", Self(0x79)),
        ("F11", Self(0x7a)),
        ("F12", Self(0x7b)),
    ];

    #[cfg(windows)]
    pub(crate) fn virtual_key(self) -> u16 {
        self.0
    }

    pub(crate) fn name(self) -> &'static str {
        Self::CHOICES
            .iter()
            .find(|(_, key)| *key == self)
            .map_or("Alt", |(name, _)| *name)
    }

    pub(crate) fn parse(value: &str) -> Self {
        Self::CHOICES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(value.trim()))
            .map_or_else(Self::default, |(_, key)| *key)
    }
}

fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(std::env::var(key).unwrap_or_else(|_| ".".into()))
}

#[path = "upgrade.rs"]
mod upgrade;

pub fn config_dir() -> PathBuf {
    if let Some(root) = std::env::var_os("DYNAMIC_ISLAND_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(root);
    }
    env_dir("APPDATA").join("DynamicIsland")
}

fn read_kv(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(path) else { return Vec::new() };
    parse_kv(&text)
}

fn parse_kv(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Some((k, v)) = line.split_once('=') {
            out.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

fn write_kv(path: &Path, pairs: &[(String, String)]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body: String = pairs.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    atomic_write(path, body.as_bytes())
}

pub(crate) fn atomic_write(path: &Path, body: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let (tmp, mut file) = loop {
        let mut name = path
            .file_name()
            .ok_or_else(|| std::io::Error::other("缺少文件名"))?
            .to_os_string();
        name.push(format!(
            ".{}-{}.tmp",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = path.with_file_name(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = file.write_all(body).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| replace_file(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn replace_file(tmp: &Path, path: &Path) -> std::io::Result<()> {
    let result = fs::rename(tmp, path);
    #[cfg(windows)]
    if result
        .as_ref()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::CrossesDevices)
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        // Windows 目录映射可能将同目录替换报告为跨卷，交给系统复制并替换。
        let source: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        return unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(std::io::Error::other);
    }
    result
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skin {
    #[default]
    Classic,
    Cream,
}
impl Skin {
    fn key(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Cream => "cream",
        }
    }
    fn parse(value: &str) -> Self {
        if value == "cream" {
            Self::Cream
        } else {
            Self::Classic
        }
    }
}

/// 岛体形状：贴着屏幕顶边的刘海，或悬浮在顶边下方的胶囊。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandShape {
    #[default]
    Notch,
    Pill,
}

impl IslandShape {
    pub const ALL: [IslandShape; 2] = [IslandShape::Notch, IslandShape::Pill];
    pub fn key(self) -> &'static str {
        match self {
            Self::Notch => "notch",
            Self::Pill => "pill",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "pill" => Self::Pill,
            _ => Self::Notch,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Notch => crate::tr!("刘海", "Notch"),
            Self::Pill => crate::tr!("胶囊", "Pill"),
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Notch => crate::tr!(
                "贴着屏幕顶边，顶部两侧向外柔和过渡，像屏幕刘海。",
                "A notch with curved shoulders that sit flush with the screen edge."
            ),
            Self::Pill => crate::tr!(
                "悬浮在屏幕顶边下方，四角圆润，收起时是完整的胶囊。",
                "A rounded pill that floats just inside the screen edge."
            ),
        }
    }
}

/// 任务栏里的位置：最宽的空位，或固定在左侧、托盘旁。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskbarSpot {
    #[default]
    Auto,
    Left,
    Tray,
    /// Center in ten-thousandths of the target display, independent of DPI.
    Free(u16),
}

impl TaskbarSpot {
    pub const ALL: [TaskbarSpot; 3] = [TaskbarSpot::Auto, TaskbarSpot::Left, TaskbarSpot::Tray];
    pub fn key(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Left => "left".into(),
            Self::Tray => "tray".into(),
            Self::Free(x) => format!("free:{}",x.min(10000)),
        }
    }
    pub fn from_fraction(x:f32)->Self {
        Self::Free((x.clamp(0.,1.)*10000.).round() as u16)
    }
    pub fn fraction(self)->Option<f32> {
        if let Self::Free(x)=self { Some(x.min(10000) as f32/10000.) } else {None}
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "left" => Self::Left,
            "tray" => Self::Tray,
            _ => value.strip_prefix("free:").and_then(|v|v.parse::<u16>().ok())
                .filter(|v|*v<=10000).map(Self::Free).unwrap_or(Self::Auto),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::tr!("自动", "Auto"),
            Self::Left => crate::tr!("左侧", "Left"),
            Self::Tray => crate::tr!("托盘旁", "Near Tray"),
            Self::Free(_) => crate::tr!("自定义", "Custom"),
        }
    }
}

/// 岛体停靠的屏幕边缘：上下为横向刘海 / 胶囊，左右两侧为竖向排列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dock {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl Dock {
    pub const ALL: [Dock; 4] = [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right];
    pub fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "bottom" => Self::Bottom,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Top,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Top => crate::tr!("顶部", "Top"),
            Self::Bottom => crate::tr!("底部", "Bottom"),
            Self::Left => crate::tr!("左侧", "Left"),
            Self::Right => crate::tr!("右侧", "Right"),
        }
    }
    pub fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// 岛体大小（百分比）的范围与步进。
pub const ISLAND_SIZE_MIN: u32 = 80;
pub const ISLAND_SIZE_MAX: u32 = 300;
pub const ISLAND_SIZE_STEP: u32 = 5;
/// 水平位置：-100 = 最左，0 = 居中，100 = 最右（按可移动范围的百分比）。
pub const ISLAND_OFFSET_MAX: i32 = 100;

pub fn island_size_value(value: u32) -> u32 {
    let value = value.clamp(ISLAND_SIZE_MIN, ISLAND_SIZE_MAX);
    (value + ISLAND_SIZE_STEP / 2) / ISLAND_SIZE_STEP * ISLAND_SIZE_STEP
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutostartState {
    #[default]
    Off,
    On,
    DisabledByWindows,
}

impl From<bool> for AutostartState {
    fn from(enabled: bool) -> Self {
        if enabled {
            Self::On
        } else {
            Self::Off
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct IslandMusic {
    pub enabled: bool,
    pub album_color: bool,
    pub progress_album_color: bool,
    pub controls: bool,
    pub progress: bool,
    pub highlight: bool,
    pub bold_lyrics: bool,
    pub auto_lyric_sync: bool,
    pub multiline: bool,
    pub position_locked: bool,
    pub hide_cover: bool,
    /// The size of the expanded card only, as a percentage.
    pub taskbar_card_scale: u32,
    /// Optional floating centre in ten-thousandths of the monitor work area.
    #[serde(skip_serializing_if="Option::is_none")]
    pub floating_position: Option<[u16;2]>,
    /// Preferences window only. Independent of the island's screen dock.
    pub settings_sidebar: bool,
    pub bar_width: u32,
    pub hide_idle: bool,
}

impl IslandMusic {
    /// Keep the existing round pill dimensions across the style migration.
    pub fn capsule_width(&self) -> u32 {
        self.bar_width.clamp(200, 400) + 20
    }
}

impl Default for IslandMusic {
    fn default() -> Self {
        Self {
            enabled: true,
            album_color: true,
            progress_album_color: true,
            controls: true,
            progress: true,
            highlight: true,
            bold_lyrics: true,
            auto_lyric_sync: true,
            multiline: false,
            position_locked: true,
            hide_cover: false,
            taskbar_card_scale: 100,
            floating_position: None,
            settings_sidebar: false,
            bar_width: 320,
            hide_idle: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub player: IslandMusic,
    pub display_id: String,
    pub language: Language,
    pub skin: Skin,
    pub island_shape: IslandShape,
    pub island_size: u32,
    pub island_size_auto: bool,
    pub island_offset: i32,
    pub oled_shift: bool,
    pub dock: Dock,
    pub taskbar: bool,
    pub taskbar_pill: bool,
    pub taskbar_spot: TaskbarSpot,
    pub settings_theme: crate::settings_theme::SettingsTheme,
    pub mouse_passthrough_enabled: bool,
    pub mouse_passthrough_key: MousePassthroughKey,
    pub expand_on_click: bool,
    pub expand_speed: ExpandSpeed,
    pub music_apps: Vec<(String, String)>,
    pub lyrics_enabled: bool,
    pub browser_audio: bool,
    pub island_lyrics: bool,
    pub lyric_delay_ms: i32,
    pub hide_fullscreen: bool,
    pub fullscreen_game_guard: bool,
    pub exclude_from_capture: bool,
    pub avoid_top_bar: bool,
    pub top_bar_on_top: bool,
    pub render_compat: bool,
    pub render_compat_reason: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            island_size_auto: true,
            player: IslandMusic::default(),
            display_id: String::new(),
            language: Language::default(),
            skin: Skin::Classic,
            island_shape: IslandShape::Notch,
            island_size: 100,
            island_offset: 0,
            oled_shift: false,
            dock: Dock::Top,
            taskbar_spot: TaskbarSpot::default(),
            taskbar: false,
            taskbar_pill: false,
            settings_theme: Default::default(),
            mouse_passthrough_enabled: false,
            mouse_passthrough_key: Default::default(),
            expand_on_click: false,
            expand_speed: ExpandSpeed::Standard,
            music_apps: Vec::new(),
            lyrics_enabled: true,
            browser_audio: false,
            island_lyrics: false,
            lyric_delay_ms: -350,
            hide_fullscreen: true,
            fullscreen_game_guard: true,
            exclude_from_capture: false,
            avoid_top_bar: true,
            top_bar_on_top: false,
            render_compat: false,
            render_compat_reason: String::new(),
        }
    }
}
impl Settings {
    pub fn avoids_top_bar(&self) -> bool {
        self.avoid_top_bar && !self.top_bar_on_top
    }
    /// 主窗口（灵动岛）的界面缩放倍率。
    pub fn in_taskbar(&self) -> bool {
        self.taskbar && self.dock == Dock::Bottom
    }

    pub fn island_scale(&self) -> f32 {
        island_size_value(self.island_size) as f32 / 100.0
    }

    /// 水平位置，-1..=1。
    pub fn island_offset_ratio(&self) -> f32 {
        self.island_offset.clamp(-ISLAND_OFFSET_MAX, ISLAND_OFFSET_MAX) as f32 / ISLAND_OFFSET_MAX as f32
    }
    pub fn load() -> Self {
        // Only use the old profile when no new preferences exist. The normal
        // first-run save writes the validated settings to the new directory.
        let path = config_dir().join("settings.txt");
        let previous = std::env::var_os("APPDATA")
            .filter(|_| std::env::var_os("DYNAMIC_ISLAND_DATA_DIR").is_none())
            .map(PathBuf::from);
        Self::from_pairs(upgrade::preferences(&path, previous.as_deref()))
    }

    fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut s = Self::default();
        let mut has_island_lyrics = false;
        let mut size_auto = None;
        for (k, v) in pairs {
            match k.as_str() {
                "language" => s.language = Language::parse(&v),
                "island_player" => {
                    if let Ok(player) = serde_json::from_str(&v) {
                        s.player = player;
                    }
                }
                "settings_theme" => s.settings_theme = crate::settings_theme::SettingsTheme::parse(&v),
                "display_id" => s.display_id = v,
                "skin" => {
                    // 早期测试版把胶囊当作皮肤保存。
                    if v == "pill" {
                        s.island_shape = IslandShape::Pill;
                    }
                    s.skin = Skin::parse(&v);
                }
                "island_shape" => s.island_shape = IslandShape::parse(&v),
                "dock" => s.dock = Dock::parse(&v),
                "taskbar" => s.taskbar = v == "1",
                "taskbar_pill" => s.taskbar_pill = v == "1",
                "taskbar_spot" => s.taskbar_spot = TaskbarSpot::parse(&v),
                "island_size" => s.island_size = island_size_value(v.parse::<u32>().unwrap_or(100)),
                "island_size_auto" => {
                    size_auto = match v.as_str() {
                        "1" | "true" => Some(true),
                        "0" | "false" => Some(false),
                        _ => None,
                    }
                }
                "island_offset" => {
                    s.island_offset = v
                        .parse::<i32>()
                        .unwrap_or(0)
                        .clamp(-ISLAND_OFFSET_MAX, ISLAND_OFFSET_MAX)
                }
                "oled_shift" => s.oled_shift = v != "0",
                "mouse_passthrough_enabled" => s.mouse_passthrough_enabled = v == "1",
                "mouse_passthrough_key" => s.mouse_passthrough_key = MousePassthroughKey::parse(&v),
                "expand_on_click" => s.expand_on_click = v == "1",
                "expand_speed" => s.expand_speed = ExpandSpeed::from_key(&v),
                "music_apps" => s.music_apps = crate::music_launcher::saved_apps(&v),
                "lyrics_enabled" => s.lyrics_enabled = v != "0",
                "browser_audio" => s.browser_audio = v == "1",
                "island_lyrics" => {
                    has_island_lyrics = true;
                    s.island_lyrics = v == "1";
                }
                "lyric_delay_ms" => s.lyric_delay_ms = v.parse::<i32>().unwrap_or(-350).clamp(-5000, 5000),
                "hide_fullscreen" => s.hide_fullscreen = v != "0",
                "fullscreen_game_guard" => s.fullscreen_game_guard = v != "0",
                "exclude_from_capture" => s.exclude_from_capture = v == "1",
                "avoid_top_bar" => s.avoid_top_bar = v != "0",
                "top_bar_on_top" => s.top_bar_on_top = v == "1",
                "render_compat" => s.render_compat = v == "1",
                "render_compat_reason" => {
                    s.render_compat_reason = v.chars().filter(|c| !c.is_control()).take(200).collect()
                }
                _ => {}
            }
        }
        {
            s.island_size_auto = size_auto.unwrap_or(s.island_size == 100);
        }
        if !has_island_lyrics {
            s.island_lyrics = true;
        }
        s.player.bar_width = s.player.bar_width.clamp(200, 400);
        s.player.taskbar_card_scale = s.player.taskbar_card_scale.clamp(80, 200);
        s.player.floating_position=s.player.floating_position.filter(|p| {
            !s.in_taskbar() && s.dock==Dock::Top && s.island_offset==0 && p.iter().all(|v|*v<=10000)
        });
        if s.player.album_color {
            s.skin = Skin::Classic;
        }
        s
    }
    pub fn save(&self) {
        let path = config_dir().join("settings.txt");
        let mut pairs: Vec<(String, String)> = vec![
            ("language".into(), self.language.key().into()),
            (
                "island_player".into(),
                serde_json::to_string(&self.player).unwrap_or_default(),
            ),
            ("display_id".into(), self.display_id.clone()),
            ("skin".into(), self.skin.key().into()),
            ("island_shape".into(), self.island_shape.key().into()),
            ("dock".into(), self.dock.key().into()),
            ("taskbar".into(), (self.taskbar as u8).to_string()),
            ("taskbar_pill".into(), (self.taskbar_pill as u8).to_string()),
            ("taskbar_spot".into(), self.taskbar_spot.key()),
            (
                "island_size".into(),
                island_size_value(self.island_size).to_string(),
            ),
            (
                "island_size_auto".into(),
                (self.island_size_auto as u8).to_string(),
            ),
            (
                "island_offset".into(),
                self.island_offset
                    .clamp(-ISLAND_OFFSET_MAX, ISLAND_OFFSET_MAX)
                    .to_string(),
            ),
            ("oled_shift".into(), (self.oled_shift as u8).to_string()),
            ("settings_theme".into(), self.settings_theme.key().into()),
            (
                "mouse_passthrough_enabled".into(),
                u8::from(self.mouse_passthrough_enabled).to_string(),
            ),
            (
                "mouse_passthrough_key".into(),
                self.mouse_passthrough_key.name().into(),
            ),
            ("expand_speed".into(), self.expand_speed.key().into()),
            (
                "music_apps".into(),
                serde_json::to_string(&self.music_apps).unwrap_or_default(),
            ),
            (
                "expand_on_click".into(),
                u8::from(self.expand_on_click).to_string(),
            ),
            ("lyrics_enabled".into(), (self.lyrics_enabled as u8).to_string()),
            ("browser_audio".into(), (self.browser_audio as u8).to_string()),
            ("island_lyrics".into(), (self.island_lyrics as u8).to_string()),
            ("lyric_delay_ms".into(), self.lyric_delay_ms.to_string()),
            ("hide_fullscreen".into(), (self.hide_fullscreen as u8).to_string()),
            (
                "fullscreen_game_guard".into(),
                (self.fullscreen_game_guard as u8).to_string(),
            ),
            (
                "exclude_from_capture".into(),
                (self.exclude_from_capture as u8).to_string(),
            ),
            ("avoid_top_bar".into(), (self.avoid_top_bar as u8).to_string()),
            ("top_bar_on_top".into(), (self.top_bar_on_top as u8).to_string()),
            ("render_compat".into(), (self.render_compat as u8).to_string()),
            ("render_compat_reason".into(), self.render_compat_reason.clone()),
        ];
        // Preserve unknown keys for rollback without loading or invoking any old feature.
        for (key, value) in read_kv(&path) {
            if !pairs.iter().any(|(owned, _)| owned == &key) {
                pairs.push((key, value));
            }
        }
        let _ = write_kv(&path, &pairs);
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExpandSpeed {
    Fast,
    #[default]
    Standard,
    Gentle,
}

impl ExpandSpeed {
    fn from_key(key: &str) -> Self {
        match key {
            "fast" => Self::Fast,
            "gentle" => Self::Gentle,
            _ => Self::Standard,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Standard => "standard",
            Self::Gentle => "gentle",
        }
    }

    pub(crate) fn hover_delay(self, minimal: bool) -> f64 {
        match (self, minimal) {
            (Self::Fast, _) => 0.0,
            (Self::Standard, false) => 0.20,
            (Self::Standard, true) => 0.40,
            (Self::Gentle, false) => 0.45,
            (Self::Gentle, true) => 0.75,
        }
    }

    pub(crate) fn motion_rate(self) -> f32 {
        match self {
            Self::Fast => 1.4,
            Self::Standard => 1.0,
            Self::Gentle => 0.70,
        }
    }
}
