//! Opt-in direct selection from the active NetEase queue. The app owns this
//! file. We never write to it and never try to rebuild a playlist from history.
use super::{netease_playback, player_process, NowPlaying, Shared};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant, SystemTime},
};

// A queue of tens of thousands of entries fits. Decode only the fields used by
// the list, cap the input and reject truncated or in-flight writes.
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_ROWS: usize = 25_000;
const MAX_TEXT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub pid: u32,
    pub modified: SystemTime,
    pub bytes: u64,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Track {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub seconds: u32,
    pub enabled: bool,
}
#[derive(Debug)]
pub(crate) struct List {
    pub rows: Vec<Track>,
    pub stamp: Stamp,
}
/// Only a list constructed here can produce a request. Paths, titles and
/// untrusted command-line fragments cannot enter the transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    stamp: Stamp,
    current: u64,
    index: usize,
    target: u64,
}
impl List {
    pub fn find(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }
    pub fn pick(&self, current: u64, index: usize) -> Option<Selection> {
        let row = self.rows.get(index)?;
        if !row.enabled || row.id == current || self.find(current).is_none() {
            return None;
        }
        Some(Selection {
            stamp: self.stamp,
            current,
            index,
            target: row.id,
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    Number(u64),
    Text(String),
}
impl Id {
    fn number(self) -> Option<u64> {
        match self {
            Self::Number(n) => Some(n),
            Self::Text(s) if s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()) => {
                s.parse().ok()
            }
            _ => None,
        }
        .filter(|n| *n > 0)
    }
}
#[derive(Deserialize)]
struct Artist {
    #[serde(default)]
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Permission {
    status: Option<i64>,
    max_play_br: Option<i64>,
}
#[derive(Deserialize)]
struct Details {
    id: Id,
    name: String,
    artists: Option<Vec<Artist>>,
    duration: Option<u64>,
    privilege: Option<Permission>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    track: Option<Details>,
    resource_type: Option<String>,
    track_id: Option<Id>,
    resource_id: Option<Id>,
    display_order: Option<u64>,
}
impl Entry {
    fn into_row(self, index: usize) -> Option<(u64, Track)> {
        if self
            .resource_type
            .as_deref()
            .is_some_and(|kind| kind != "track")
        {
            return None;
        }
        let d = self.track?;
        let id = d.id.number()?;
        if [self.track_id, self.resource_id]
            .into_iter()
            .flatten()
            .any(|key| key.number() != Some(id))
        {
            return None;
        }
        let title = d.name.trim();
        if title.is_empty() || title.len() > MAX_TEXT || title.chars().any(char::is_control) {
            return None;
        }
        let artist = d
            .artists
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.name)
            .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
            .take(20)
            .collect::<Vec<_>>()
            .join(" / ");
        if artist.len() > MAX_TEXT {
            return None;
        }
        let seconds = d
            .duration
            .filter(|ms| *ms < 86_400_000)
            .map_or(0, |ms| (ms / 1000) as u32);
        let enabled = d
            .privilege
            .is_none_or(|v| v.status.is_none_or(|s| s >= 0) && v.max_play_br != Some(0));
        Some((
            self.display_order.unwrap_or(index as u64),
            Track {
                id,
                title: title.to_owned(),
                artist,
                seconds,
                enabled,
            },
        ))
    }
}

fn rows<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Track>, D::Error> {
    use serde::de::{Error as _, SeqAccess, Visitor};
    struct Songs;
    impl<'de> Visitor<'de> for Songs {
        type Value = Vec<Track>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a current queue")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut tracks = Vec::new();
            let mut count = 0;
            while let Some(item) = seq.next_element::<Entry>()? {
                if count >= MAX_ROWS {
                    return Err(A::Error::custom("queue too long"));
                }
                if let Some(row) = item.into_row(count) {
                    tracks.push(row);
                }
                count += 1;
            }
            tracks.sort_by_key(|r| r.0);
            Ok(tracks.into_iter().map(|(_, r)| r).collect())
        }
    }
    d.deserialize_seq(Songs)
}
#[derive(Deserialize)]
struct Queue {
    #[serde(deserialize_with = "rows")]
    list: Vec<Track>,
}

fn snapshot(input: impl Read, stamp: Stamp, current: u64) -> Option<List> {
    let queue: Queue = serde_json::from_reader(input.take(MAX_FILE + 1)).ok()?;
    let list = List {
        rows: queue.list,
        stamp,
    };
    list.find(current)?;
    list.rows
        .iter()
        .any(|r| r.id != current && r.enabled)
        .then_some(list)
}

pub(crate) fn source(media: &NowPlaying) -> Option<u64> {
    if !media.is_music() || !media.source.eq_ignore_ascii_case("cloudmusic.exe") {
        return None;
    }
    media.song_id.filter(|id| *id > 0)
}

fn registered(value: &str, path: &Path) -> bool {
    let Some((exe, flags)) = value
        .trim()
        .strip_prefix('"')
        .and_then(|v| v.split_once('"'))
    else {
        return false;
    };
    path.is_absolute()
        && path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("cloudmusic.exe"))
        && path.to_str().is_some_and(|p| p.eq_ignore_ascii_case(exe))
        && matches!(flags.trim(), r#"--webcmd="%1""# | "--webcmd=%1")
}

fn player(pid: u32) -> Option<PathBuf> {
    use windows::{
        core::{w, PCWSTR},
        Win32::System::Registry::*,
    };
    let path = PathBuf::from(player_process::image_path(pid)?);
    let mut buf = [0u16; 4096];
    let mut bytes = (2 * buf.len()) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            w!(r"orpheus\shell\open\command"),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    let n = buf.iter().position(|c| *c == 0)?;
    let value = String::from_utf16(&buf[..n]).ok()?;
    (registered(&value, &path) && path.is_file()).then_some(path)
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("NetEase/CloudMusic/webdata/file/playingList"),
    )
}
fn stamp(path: &Path, pid: u32) -> Option<Stamp> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || !(1..=MAX_FILE).contains(&meta.len()) {
        return None;
    }
    Some(Stamp {
        pid,
        bytes: meta.len(),
        modified: meta.modified().ok()?,
    })
}
fn read(path: &Path, s: Stamp, id: u64) -> Option<List> {
    let file = BufReader::new(File::open(path).ok()?);
    let q = snapshot(file, s, id)?;
    (stamp(path, s.pid)? == s && netease_playback::process_id()? == s.pid).then_some(q)
}

pub(crate) enum Refresh {
    Reuse,
    Replace(List),
}
pub(crate) fn refresh(id: u64, prior: Option<Stamp>) -> Option<Refresh> {
    let pid = netease_playback::process_id()?;
    let path = path()?;
    let s = stamp(&path, pid)?;
    player(pid)?;
    if prior == Some(s) {
        Some(Refresh::Reuse)
    } else {
        read(&path, s, id).map(Refresh::Replace)
    }
}
// A session can supply its title and lead artist before the native event
// with the recording ID arrives. Only the lyric worker may use this hint.
// Never put the inferred ID into NowPlaying, a control request or a selection.
fn unique_recording(
    input: impl Read, title: &str, artist: &str, seconds: f64,
) -> Option<u64> {
    if !seconds.is_finite() || seconds <= 0.0 || title.trim().is_empty() {
        return None;
    }
    let credits = crate::lyrics::artist_set(artist);
    if credits.is_empty() { return None; }
    let queue: Queue = serde_json::from_reader(input.take(MAX_FILE + 1)).ok()?;
    let mut result = None;
    for track in queue.list {
        if track.seconds == 0 || (f64::from(track.seconds) - seconds).abs() > 2.0
            || !track.title.eq_ignore_ascii_case(title.trim()) { continue; }
        let lead = track.artist.split(" / ").next().unwrap_or("");
        if crate::lyrics::artist_set(&track.artist) != credits
            && !(credits.len() == 1 && crate::lyrics::artist_set(lead) == credits) {
            continue;
        }
        if result.is_some_and(|id| id != track.id) { return None; }
        result = Some(track.id);
    }
    result
}

pub(crate) fn lyric_id(title: &str, artist: &str, seconds: f64) -> Option<u64> {
    let pid = netease_playback::process_id()?;
    let path = path()?;
    let before = stamp(&path, pid)?;
    // Skip unusually large queues on this latency-sensitive fallback.
    if before.bytes > 8 * 1024 * 1024 { return None; }
    let file = BufReader::new(File::open(&path).ok()?);
    let id = unique_recording(file, title, artist, seconds)?;
    (stamp(&path, pid)? == before && netease_playback::process_id()? == pid).then_some(id)
}

fn argument(id: u64) -> String {
    let body = format!(r#"{{"type":"song","id":"{id}","cmd":"play"}}"#);
    format!("--webcmd=orpheus://{}", STANDARD.encode(body))
}
fn dispatch(selection: Selection, clock: Shared) -> bool {
    use std::os::windows::process::CommandExt;
    let start = Instant::now();
    let current = || {
        clock
            .lock()
            .is_ok_and(|m| source(&m) == Some(selection.current))
    };
    let Some((exe, arg)) = (|| {
        if !current() {
            return None;
        }
        let pid = netease_playback::process_id()?;
        let path = path()?;
        let meta = stamp(&path, pid)?;
        if meta != selection.stamp {
            return None;
        }
        let rows = read(&path, meta, selection.current)?;
        if rows.pick(selection.current, selection.index)? != selection {
            return None;
        }
        let exe = player(pid)?;
        (current()
            && start.elapsed() < Duration::from_secs(4)
            && netease_playback::process_id()? == pid)
            .then(|| (exe, argument(selection.target)))
    })() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    // Directly address the verified, already running player. Never execute
    // a string from the registry or dispatch a URI through a shell.
    std::process::Command::new(&exe)
        .current_dir(dir)
        .arg(arg)
        .creation_flags(0x08000000)
        .spawn()
        .is_ok()
}
pub fn submit(
    ctx: &eframe::egui::Context,
    selection: Selection,
    clock: Shared,
) -> Option<Receiver<bool>> {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("netease-queue-play".into())
        .spawn(move || {
            let _ = tx.send(dispatch(selection, clock));
            ctx.request_repaint();
        })
        .ok()?;
    Some(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_fallback_accepts_a_single_lead_credit_but_never_guesses_between_recordings() {
        let duet = serde_json::json!({"track":{"id":42,"name":"Example","duration":289600,
            "artists":[{"name":"First"},{"name":"Guest"}]}});
        let queue = |items: Vec<serde_json::Value>| serde_json::json!({"list":items}).to_string();
        let one = queue(vec![duet.clone()]);
        let find = |artist,seconds| unique_recording(one.as_bytes(), "Example", artist, seconds);
        assert_eq!(find("First",289.),Some(42));
        assert_eq!(find("First/Guest",289.),Some(42));
        assert_eq!(find("Guest",289.),None);
        assert_eq!(find("First",285.),None);
        assert_eq!(find("",289.),None);
        assert_eq!(find("First",0.),None);
        assert_eq!(unique_recording(one.as_bytes(),"Example (Live)","First",289.),None);
        let mut alt=duet.clone();
        alt["track"]["id"]=99.into();
        assert_eq!(unique_recording(queue(vec![alt,duet]).as_bytes(),"Example","First",289.),None);
        assert_eq!(unique_recording(&one.as_bytes()[..one.len()-1],"Example","First",289.),None);
    }

    fn stamp1() -> Stamp {
        Stamp {
            pid: 9,
            modified: SystemTime::UNIX_EPOCH,
            bytes: 123,
        }
    }
    const SMALL:&[u8]=br#"{"noise":10,"list":[
 {"displayOrder":4,"resourceType":"track","trackId":"21","track":{"id":"21","name":"Bravo","artists":[{"name":"B"}],"duration":118000}},
 {"displayOrder":0,"resourceType":"track","track":{"id":42,"name":"Alpha","artists":[{"name":"A"},{"name":"C"}]}},
 {"displayOrder":8,"resourceType":"track","track":{"id":34,"name":"No rights","privilege":{"maxPlayBr":0}}},
 {"displayOrder":9,"resourceType":"podcast","track":{"id":3,"name":"Episode"}},
 {"displayOrder":10,"trackId":"8","track":{"id":4,"name":"Conflict"}}]}"#;
    #[test]
    fn music_queue_only_verified_id_and_display_order_are_selectable() {
        let q = snapshot(SMALL, stamp1(), 42).unwrap();
        assert_eq!(q.rows.len(), 3);
        assert_eq!(q.rows[0].artist, "A / C");
        assert_eq!(q.rows[1].title, "Bravo");
        assert_eq!(q.rows[1].seconds, 118);
        assert!(q.pick(42, 0).is_none() && q.pick(42, 2).is_none() && q.pick(8, 1).is_none());
        let pick = q.pick(42, 1).unwrap();
        assert_eq!(pick.target, 21);
        let param = argument(pick.target);
        let body = STANDARD
            .decode(param.strip_prefix("--webcmd=orpheus://").unwrap())
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"type":"song","cmd":"play","id":"21"})
        );
        let mut changed = q;
        changed.stamp.bytes += 9;
        assert_ne!(changed.pick(42, 1), Some(pick));
        changed.stamp = stamp1();
        changed.rows[1].id = 7000;
        assert_ne!(changed.pick(42, 1), Some(pick));
    }
    #[test]
    fn music_queue_rejects_stale_snapshots_and_unrelated_handlers() {
        assert!(snapshot(SMALL, stamp1(), 7).is_none());
        assert!(snapshot(&SMALL[..SMALL.len() - 1], stamp1(), 42).is_none());
        assert!(snapshot(&b"{\"list\":[]}"[..], stamp1(), 42).is_none());
        assert!(snapshot(
            &b"{\"list\":[{\"track\":{\"id\":42,\"name\":\"only\"}}]}"[..],
            stamp1(),
            42
        )
        .is_none());
        let path = Path::new(r"C:\Net Ease\cloudmusic.exe");
        assert!(registered(
            r#""C:\Net Ease\cloudmusic.exe"--webcmd="%1""#,
            path
        ));
        for bad in [
            r#""D:\Net Ease\cloudmusic.exe" --webcmd="%1""#,
            r#""C:\Net Ease\cloudmusic.exe" /other "%1""#,
            r#""C:\Net Ease\cloudmusic.exe" --webcmd="%1" -x"#,
            "",
        ] {
            assert!(!registered(bad, path));
        }
        let mut view = NowPlaying {
            title: "A".into(),
            source: "msedge.exe".into(),
            song_id: Some(42),
            playback_type: super::super::MediaKind::Music,
            ..Default::default()
        };
        assert_eq!(source(&view), None);
        view.source = "cloudmusic.exe".into();
        assert_eq!(source(&view), Some(42));
        view.song_id = None;
        assert_eq!(source(&view), None);
    }
    #[test]
    #[ignore = "Read current NetEase queue and verify routing without requesting playback"]
    fn music_queue_installed_player_read_only() {
        let mut r = netease_playback::Reader::default();
        let media = r.poll().expect("music session");
        let id = source(&media).expect("native track ID");
        let Refresh::Replace(q) = refresh(id, None).expect("matching list and live handler") else {
            panic!()
        };
        let active = q.find(id).unwrap();
        let row = &q.rows[active];
        assert!(
            crate::lyrics::song_relation(&row.title, &row.artist, &media.title, &media.artist)
                .is_some()
        );
        let pick = (0..q.rows.len())
            .find_map(|index| q.pick(id, index))
            .unwrap();
        assert!(matches!(refresh(id, Some(q.stamp)), Some(Refresh::Reuse)));
        let again = read(&path().unwrap(), q.stamp, id).unwrap();
        assert_eq!(again.pick(id, pick.index), Some(pick));
        println!(
            "local queue count={} active_match=true handler_match=true selectable={} dry_run=true",
            q.rows.len(),
            q.rows.iter().filter(|r| r.enabled && r.id != id).count()
        );
    }
}
