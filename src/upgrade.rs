//! One-way compatibility with the settings format of the 2.x music edition.
//! The previous profile may also contain an unrelated installation. Never move,
//! delete or write anything in it, or import its logs, credentials or caches.
use super::{parse_kv, read_kv, IslandMusic};
use std::{fs, io::Read, path::Path};

const PREVIOUS_PROFILE: &str = "Daozai";

pub(super) fn preferences(current: &Path, roaming: Option<&Path>) -> Vec<(String, String)> {
    if !matches!(current.try_exists(), Ok(false)) {
        return read_kv(current);
    }
    roaming.and_then(previous_preferences).unwrap_or_default()
}

fn previous_preferences(roaming: &Path) -> Option<Vec<(String, String)>> {
    let dir = roaming.join(PREVIOUS_PROFILE);
    if !roaming.is_absolute() || !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let path = dir.join("settings.txt");
    let meta = path.symlink_metadata().ok()?;
    const LIMIT: u64 = 2 * 1024 * 1024;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::new();
    if fs::File::open(path).ok()?.take(LIMIT + 1).read_to_string(&mut text).ok()? > LIMIT as usize {
        return None;
    }
    let pairs = parse_kv(&text);
    let mut players = pairs.iter().filter(|(key, _)| key == "island_player");
    let raw = &players.next()?.1;
    if players.next().is_some() {
        return None;
    }
    // This JSON block belongs to the music edition. An arbitrary settings
    // file or an empty object is not evidence of a previous music install.
    let obj: serde_json::Value = serde_json::from_str(raw).ok()?;
    obj.get("bar_width")?.as_u64()?;
    obj.get("album_color")?.as_bool()?;
    serde_json::from_str::<IslandMusic>(raw).ok()?;
    // Settings::from_pairs reads only the music edition's typed fields.
    Some(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Settings;

    #[test]
    fn previous_profile_is_read_only_and_a_new_profile_always_wins() {
        let root = std::env::temp_dir().join(format!("dynamic-island-upgrade-{}-{}",
            std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let old = root.join(PREVIOUS_PROFILE);
        let current = root.join("DynamicIsland/settings.txt");
        let profile = old.join("settings.txt");
        fs::create_dir_all(&old).unwrap();
        let read = || preferences(&current, Some(&root));
        assert!(read().is_empty());
        for bad in ["language=en", "island_player={}", "island_player=invalid"] {
            fs::write(&profile, bad).unwrap();
            assert!(read().is_empty());
        }
        let original = "island_player={\"bar_width\":330,\"album_color\":true,\"multiline\":true}\nlyric_delay_ms=50\nunrecognized=skip\n";
        fs::write(&profile, original).unwrap();
        assert!(preferences(&current, None).is_empty());
        let settings = Settings::from_pairs(read());
        assert_eq!(settings.lyric_delay_ms, 50);
        assert_eq!(settings.player.bar_width, 330);
        assert!(settings.player.multiline);
        assert!(!current.exists());
        fs::create_dir_all(current.parent().unwrap()).unwrap();
        fs::write(&current, "lyric_delay_ms=-80\n").unwrap();
        for _ in 0..2 {
            assert_eq!(Settings::from_pairs(read()).lyric_delay_ms, -80);
        }
        assert_eq!(fs::read_to_string(&profile).unwrap(), original);
        fs::remove_file(profile).unwrap();
        fs::remove_file(&current).unwrap();
        fs::remove_dir(current.parent().unwrap()).unwrap();
        fs::remove_dir(old).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
