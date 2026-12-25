//! The system reports the source ID for each media session. Limit subscriptions,
//! metadata and cover requests before asking a session for any playback data.
use std::path::Path;

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) struct Sources {
    pub(super) browser: bool,
    pub(super) manual: Vec<(String, String)>,
}

pub(super) fn browser(source: &str) -> bool {
    let id = source.to_ascii_lowercase();
    matches!(
        id.strip_suffix(".exe").unwrap_or(&id),
        "msedge"
            | "chrome"
            | "firefox"
            | "mozilla.firefox"
            | "brave"
            | "opera"
            | "operastable"
            | "vivaldi"
            | "arc"
            | "zen"
            | "chromium"
            | "librewolf"
            | "floorp"
            | "waterfox"
            | "duckduckgo"
            | "360se"
            | "360chrome"
            | "qqbrowser"
            | "sogouexplorer"
            | "quark"
    )
}

impl Sources {
    pub(super) fn allows(&self, source: &str) -> bool {
        if source.is_empty()
            || source.contains(['\\', '/', ':', '\0', '"'])
            || source.trim() != source
        {
            return false;
        }
        if crate::music_launcher::known_source(source) {
            return true;
        }
        if browser(source) {
            return self.browser;
        }
        // Embedded web views share an identity across unrelated programs.
        if source.eq_ignore_ascii_case("msedgewebview2.exe") {
            return false;
        }
        let exe = Path::new(source);
        if !exe
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return false;
        }
        self.manual.iter().any(|(path, _)| {
            let path = Path::new(path);
            path.is_absolute()
                && !path.as_os_str().to_string_lossy().starts_with(['\\', '/'])
                && path
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case(source))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_sources_default_to_named_players_only() {
        let sources = Sources::default();
        for name in [
            "CloudMusic.exe",
            "QQMusic.exe",
            "Tencent.QQMusic",
            "qqmusic",
            "com.soda.music",
            "汽水音乐",
            "SodaMusic.exe",
            "KuGou",
            "KWMUSIC.EXE",
            "bodian_pc.exe",
            "AppleMusic.exe",
            crate::smtc::apple_music::APP_ID,
            "Spotify",
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
        ] {
            assert!(sources.allows(name), "{name}");
        }
        for name in [
            "TextEditor.exe",
            "planner.exe",
            "ChatClient.exe",
            "player.exe",
            "AnotherSpotify.exe",
            "com.soda.music.exe",
            "AppleMusic.Update.exe",
            "Discord.exe",
            "msedgewebview2.exe",
            r"C:\fake\QQMusic.exe",
            " QQMusic.exe",
            "netease/CloudMusic.exe",
            "Game!Spotify",
            "",
            "  ",
        ] {
            assert!(!sources.allows(name), "{name}");
        }
    }

    #[test]
    fn media_sources_do_not_use_titles_and_honor_opt_in() {
        let mut sources = Sources {
            manual: vec![
                (r"D:\Music\LocalPlayer.EXE".into(), "planner.exe".into()),
                (r"D:\Browser\Chrome.exe".into(), "Current".into()),
                (r"D:\WebView\msedgewebview2.exe".into(), "Shared".into()),
                (r"\\remote\Player.exe".into(), "Remote".into()),
            ],
            ..Default::default()
        };
        assert!(sources.allows("localplayer.exe"));
        for id in [
            "planner.exe",
            "Player.exe",
            "LocalPlayer",
            "localplayer.exe --start",
            "chrome.exe",
            "Firefox",
            "Mozilla.Firefox",
            "MSEdge",
            "Vivaldi.exe",
            "msedgewebview2.exe",
        ] {
            assert!(!sources.allows(id), "{id}");
        }
        sources.browser = true;
        for id in [
            "chrome.exe",
            "Firefox",
            "Mozilla.Firefox",
            "MSEdge",
            "Vivaldi.exe",
        ] {
            assert!(sources.allows(id), "{id}");
        }
        for id in ["planner.exe", "notchrome.exe", "msedgewebview2.exe"] {
            assert!(!sources.allows(id));
        }
        sources.manual.clear();
        assert!(!sources.allows("localplayer.exe"));
    }
}
