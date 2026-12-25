//! Look up known players by ID, App Paths and named shortcuts. Do not enumerate
//! AppsFolder, installed programs, arbitrary directories or desktop windows.
use super::{egui, player_index, registered_player, Player, PLAYERS};
use crate::smtc::player_process;
use std::path::{Path, PathBuf};
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        System::{Com::*, Registry::*},
        UI::Shell::{IShellItem, SHCreateItemFromParsingName},
    },
};

const EXECUTABLES: [&[&str]; PLAYERS.len()] = [
    &["cloudmusic.exe"],
    &["QQMusic.exe"],
    &["SodaMusic.exe", "SodaMusicLauncher.exe"],
    &["KuGou.exe"],
    &["KwMusic.exe"],
    &["bodian_pc.exe"],
    &["AppleMusic.exe"],
    &["Spotify.exe"],
];

const APP_IDS: &[&str] = &[
    crate::smtc::apple_music::APP_ID,
    "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
    "Tencent.QQMusic",
    "com.soda.music",
    "KuGou",
    "Spotify",
    "SpotifyMusic",
];

fn app_path(exe: &str, root: HKEY, flags: REG_ROUTINE_FLAGS) -> Option<PathBuf> {
    let key = HSTRING::from(format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}"
    ));
    let mut buf = vec![0u16; 32768];
    let mut bytes = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            root,
            &key,
            PCWSTR::null(),
            flags | RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    let n = buf.iter().position(|c| *c == 0)?;
    let value = String::from_utf16(&buf[..n]).ok()?;
    let value = value.trim();
    let path = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let file = Path::new(path);
    file.file_name()?
        .eq_ignore_ascii_case(exe)
        .then(|| file.to_owned())
}

fn shell_item_exists(target: &Path) -> bool {
    let name = HSTRING::from(target.as_os_str());
    unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&name, None).is_ok() }
}

fn desktop_target(index: usize, path: &Path) -> Option<PathBuf> {
    // Reject a stale shortcut to a different executable before any file I/O.
    let name = path.to_str()?;
    if !super::executable(path) || player_index(name) != Some(index) {
        return None;
    }
    registered_player(name, Path::is_file).map(|(_, target)| target)
}

fn programs_dirs() -> impl Iterator<Item = PathBuf> {
    ["APPDATA", "ProgramData"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.to_string_lossy().starts_with(['\\', '/']))
        .map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs"))
}

fn installed(index: usize, com: bool) -> Option<PathBuf> {
    if com {
        for &id in APP_IDS {
            if player_index(id) != Some(index) {
                continue;
            }
            if let Some((_, target)) = registered_player(id, |_| false) {
                if shell_item_exists(&target) {
                    return Some(target);
                }
            }
        }
    }
    for &exe in EXECUTABLES[index] {
        for (root, flags) in [
            (HKEY_CURRENT_USER, RRF_SUBKEY_WOW6464KEY),
            (HKEY_CURRENT_USER, RRF_SUBKEY_WOW6432KEY),
            (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY),
            (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY),
        ] {
            if let Some(target) = app_path(exe, root, flags).and_then(|p| desktop_target(index, &p))
            {
                return Some(target);
            }
        }
    }
    if com {
        let name = PLAYERS[index];
        let link = format!("{name}.lnk");
        for dir in programs_dirs() {
            for file in [dir.join(&link), dir.join(name).join(&link)] {
                if !file.is_file() {
                    continue;
                }
                if let Some(target) = crate::system::shortcut_target(&file)
                    .ok()
                    .and_then(|p| desktop_target(index, &p))
                {
                    return Some(target);
                }
            }
        }
    }
    None
}

fn portable_index(name: &str) -> Option<usize> {
    let index = player_index(name)?;
    EXECUTABLES[index]
        .iter()
        .any(|exe| name.eq_ignore_ascii_case(exe))
        .then_some(index)
}

pub(super) fn discover(ctx: &egui::Context) -> Vec<Player> {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let mut targets: Vec<_> = (0..PLAYERS.len())
        .map(|index| installed(index, com))
        .collect();
    // A running portable player might not be registered at all. Compare only
    // exact main basenames in one OS snapshot, then confirm the image again.
    if targets.iter().any(Option::is_none) {
        let missing: Vec<_> = EXECUTABLES
            .iter()
            .enumerate()
            .filter(|(i, _)| targets[*i].is_none())
            .flat_map(|(_, files)| files.iter().copied())
            .collect();
        let pids = player_process::pids_named_any(&missing);
        for pid in pids {
            let Some(path) = player_process::image_path(pid) else {
                continue;
            };
            let path = Path::new(&path);
            let Some(index) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(portable_index)
            else {
                continue;
            };
            if targets[index].is_none() {
                targets[index] = desktop_target(index, path);
            }
        }
    }
    let players = targets
        .into_iter()
        .enumerate()
        .filter_map(|(index, target)| {
            let target = target?;
            let icon = crate::icons::app_icon(&target)
                .map(|image| ctx.load_texture(PLAYERS[index], image, egui::TextureOptions::LINEAR));
            Some(Player {
                index,
                target,
                icon,
            })
        })
        .collect();
    if com {
        unsafe {
            CoUninitialize();
        }
    }
    players
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_detection_only_probes_the_catalog() {
        for (index, files) in EXECUTABLES.iter().enumerate() {
            for file in *files {
                assert_eq!(portable_index(file), Some(index));
            }
        }
        for id in APP_IDS {
            assert!(super::super::known_source(id));
        }
        for name in [
            "TextEditor.exe",
            "planner.exe",
            "ChatClient",
            "QQMusicUpdater.exe",
            "Music.exe",
            "Spotify.exe --silent",
            "browser-Spotify.exe",
            "com.soda.music",
            r"C:\QQMusic.exe",
        ] {
            assert_eq!(portable_index(name), None, "{name}");
        }
        assert!(desktop_target(0, Path::new(r"C:\music\QQMusic.exe")).is_none());
        assert!(desktop_target(1, Path::new(r"\\share\music\QQMusic.exe")).is_none());
    }

    #[test]
    #[ignore = "Local read-only discovery. No launching, window titles or media data."]
    fn installed_music_players_only() {
        let ctx = egui::Context::default();
        let items = discover(&ctx);
        let mut previous = None;
        for p in items {
            assert!(previous.is_none_or(|index| index < p.index));
            let method = if super::super::executable(&p.target) {
                "exe"
            } else {
                "app_id"
            };
            println!(
                "diagnostic player={} method={} icon={}",
                PLAYERS[p.index],
                method,
                p.icon.is_some()
            );
            previous = Some(p.index);
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let fake = shell_item_exists(Path::new(
                r"shell:AppsFolder\MissingPlayer.Bogus_0123456789abc!NoSuchApp",
            ));
            CoUninitialize();
            assert!(!fake, "Shell accepted a nonexistent ID");
        }
    }
}
