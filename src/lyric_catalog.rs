//! Localized credits for the Apple Music fallback. Never change the displayed
//! title, playback identity or cache key. The two storefronts must agree on
//! the recording ID before we can try a different spelling of the artists.
use super::{
    clean_title, fast, fetch_from, fetch_qqmusic, lrclib_matches, lyrics_from_items, qq_lyrics,
    qq_search, request_json_until, search, search_terms, song_identity, urlencode, FetchError,
    Lyrics,
};
use serde_json::Value;
use std::time::{Duration, Instant};

const APPLE: &str = "https://itunes.apple.com";
const QQ: &str = "https://c.y.qq.com";
const CATALOG_LIMIT: Duration = Duration::from_millis(2600);
fn han(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c,'\u{3400}'..='\u{9fff}'|'\u{20000}'..='\u{2fa1f}'))
}

pub(super) fn bilingual(track: &str, artist: &str, duration: f64) -> bool {
    duration.is_finite()
        && duration > 0.
        && track.len() + artist.len() <= 768
        && han(track)
        && !track.chars().any(super::is_native_script)
        && artist
            .split(['/', '、', ',', '，', '&', ';', '；'])
            .any(|s| !han(s) && s.chars().any(|c| c.is_ascii_alphabetic()))
}

pub(super) fn versioned(title: &str) -> bool {
    let short = super::bare_title(title);
    if short == title.trim() {
        return false;
    }
    let suffix = title
        .trim()
        .strip_prefix(&short)
        .unwrap_or_default()
        .to_lowercase();
    [
        "live",
        "remix",
        "acoustic",
        "instrumental",
        "karaoke",
        "rework",
        "cover",
        "演唱会",
        "演唱會",
        "现场",
        "現場",
        "伴奏",
        "翻唱",
        "版",
        "合唱",
    ]
    .iter()
    .any(|tag| suffix.contains(tag))
}

// Windows' own character mapping is only used for catalog comparisons.
// Display strings, mixed-language artist names and cache paths stay intact.
#[cfg(windows)]
fn simplified(text: &str) -> String {
    use windows_sys::Win32::Globalization::{LCMapStringEx, LCMAP_SIMPLIFIED_CHINESE};
    if !han(text) || text.len() > 4096 {
        return text.to_owned();
    }
    let src: Vec<_> = text.encode_utf16().collect();
    let mut dst = vec![0u16; src.len() * 2];
    let locale = windows::core::w!("zh-CN");
    // SAFETY: disjoint UTF-16 buffers, lengths in code units, locale is NUL-terminated.
    let count = unsafe {
        LCMapStringEx(
            locale.as_ptr(),
            LCMAP_SIMPLIFIED_CHINESE,
            src.as_ptr(),
            src.len() as i32,
            dst.as_mut_ptr(),
            dst.len() as i32,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if count <= 0 {
        return text.to_owned();
    }
    String::from_utf16(&dst[..count as usize]).unwrap_or_else(|_| text.to_owned())
}
#[cfg(not(windows))]
fn simplified(text: &str) -> String {
    text.to_owned()
}

pub(super) fn terms(title: &str, artists: &str) -> String {
    let names = artists
        .split(['/', '、', ',', '，', '&', ';', '；'])
        .map(str::trim)
        .filter(|s| !s.is_empty());
    std::iter::once(title.trim())
        .chain(names)
        .collect::<Vec<_>>()
        .join(" ")
}

fn identity(title: &str, artist: &str) -> (String, Vec<String>) {
    song_identity(&simplified(title), &simplified(artist))
}

fn matches_qq(item: &Value, title: &str, artist: &str, duration: f64) -> bool {
    let Some(name) = item["songname"].as_str() else {
        return false;
    };
    let Some(artists) = item["singer"].as_array() else {
        return false;
    };
    let Some(seconds) = item["interval"].as_f64() else {
        return false;
    };
    let names = artists
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect::<Vec<_>>();
    names.len() == artists.len()
        && seconds > 0.
        && (seconds - duration).abs() <= 2.0
        && identity(name, &names.join("/")) == identity(title, artist)
}

pub(super) fn exact_qq_ids(
    items: &[Value],
    title: &str,
    artist: &str,
    duration: f64,
) -> Vec<String> {
    let mut matches = items
        .iter()
        .filter_map(|item| {
            let id = item["songmid"].as_str()?;
            if id.is_empty()
                || !id.bytes().all(|c| c.is_ascii_alphanumeric())
                || !matches_qq(item, title, artist, duration)
            {
                return None;
            }
            Some((id, (item["interval"].as_f64()? - duration).abs()))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut ids = Vec::new();
    for (id, _) in matches {
        if !ids.iter().any(|v| v == id) {
            ids.push(id.to_owned());
        }
        if ids.len() == 3 {
            break;
        }
    }
    ids
}

// No user identifiers or playback details. A single quota covers both
// metadata calls, including manual retries and rapid track changes.
fn allow_pair(now: Instant) -> bool {
    static QUOTA: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut requests) = QUOTA.lock() else {
        return false;
    };
    requests.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
    if requests.len() >= 8 {
        return false;
    }
    requests.push(now);
    true
}

fn catalog_rows(json: &Value) -> Result<&[Value], FetchError> {
    json["results"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| FetchError::InvalidResponse("曲目目录未返回列表".into()))
}

fn recording(row: &Value, duration: f64) -> Option<(u64, u64, u64)> {
    let id = row["trackId"].as_u64()?;
    let artist = row["artistId"].as_u64()?;
    let ms = row["trackTimeMillis"].as_u64()?;
    (id != 0 && artist != 0 && ms != 0 && (ms as f64 - duration * 1000.).abs() <= 2000.)
        .then_some((id, artist, ms))
}

fn resolve(
    track: &str,
    artist: &str,
    duration: f64,
    mut read: impl FnMut(&str) -> Result<Value, FetchError>,
) -> Result<Option<(String, String)>, FetchError> {
    if !bilingual(track, artist, duration) {
        return Ok(None);
    }
    let expected = identity(track, artist);
    if expected.1.is_empty() {
        return Ok(None);
    }
    let query = terms(&clean_title(track), artist);
    let catalog = read(&format!(
        "{APPLE}/search?term={}&country=AU&entity=song&limit=6&lang=en_us",
        urlencode(&query)
    ))?;
    let ids = catalog_rows(&catalog)?
        .iter()
        .take(6)
        .filter_map(|row| {
            let key = recording(row, duration)?;
            (identity(row["trackName"].as_str()?, row["artistName"].as_str()?) == expected)
                .then_some(key)
        })
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(None);
    }
    let list = ids
        .iter()
        .map(|x| x.0.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let names = read(&format!(
        "{APPLE}/lookup?id={}&country=HK",
        urlencode(&list)
    ))?;
    let mut found = None;
    for row in catalog_rows(&names)?.iter().take(6) {
        let Some(key) = recording(row, duration) else {
            continue;
        };
        if !ids.contains(&key) {
            continue;
        }
        let (Some(name), Some(credits)) = (row["trackName"].as_str(), row["artistName"].as_str())
        else {
            continue;
        };
        if name.len() + credits.len() > 768 {
            continue;
        }
        let target = identity(name, credits);
        if target.0 != expected.0 || target.1.len() != expected.1.len() {
            continue;
        }
        if found.as_ref().is_some_and(|(_, _, old)| old != &target) {
            return Ok(None);
        }
        found = Some((simplified(name), simplified(credits), target));
    }
    Ok(found.map(|(t, a, _)| (t, a)))
}

fn chinese_credits(
    track: &str,
    artist: &str,
    duration: f64,
) -> Result<Option<(String, String)>, FetchError> {
    if !bilingual(track, artist, duration) || !allow_pair(Instant::now()) {
        return Ok(None);
    }
    let until = Instant::now() + CATALOG_LIMIT;
    resolve(track, artist, duration, |url| {
        request_json_until(url, "https://music.apple.com/", false, Some(until))
    })
}

// Keep the standard providers available when a storefront is missing, slow,
// or returns another version. Never use a title-only hit as a recording.
pub(super) fn qq(track: &str, artist: &str, duration: f64) -> Result<Lyrics, FetchError> {
    let translated = chinese_credits(track, artist, duration);
    fast::remaining()?;
    let fallback = (simplified(track), simplified(artist));
    let (t, a) = translated
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .unwrap_or(&fallback);
    let names_changed = t != track || a != artist;
    if bilingual(track, artist, duration) {
        super::trace(|| match &translated {
            Ok(Some(_)) if names_changed => "Apple曲目编号:本地化署名".into(),
            Ok(Some(_)) => "Apple曲目编号:署名一致".into(),
            Ok(None) => "Apple曲目编号:沿用原署名".into(),
            Err(_) => "Apple曲目目录不可用:沿用原署名".into(),
        });
    }
    let ensemble = a.contains(['/', '、', ',', '，', '&', ';', '；']);
    if duration > 0. && (names_changed || ensemble && han(track)) {
        match qq_search(QQ, t, a, duration, true) {
            Ok(ids) if !ids.is_empty() => {
                super::trace(|| format!("QQ完整署名与时长:匹配{}项", ids.len()));
                match qq_lyrics(QQ, ids) {
                    Err(FetchError::NotFound) => {}
                    result => return result,
                }
            }
            Ok(_) => {}
            Err(err) => return Err(err),
        }
    }
    let original = fetch_qqmusic(QQ, track, artist, duration);
    match (original, translated) {
        (Err(FetchError::NotFound), Err(error)) => Err(error),
        (result, _) => result,
    }
}

pub(super) fn primary(
    base: &str,
    track: &str,
    artist: &str,
    duration: f64,
) -> Result<Lyrics, FetchError> {
    let first = fetch_from(base, track, artist, duration);
    if !matches!(first, Err(FetchError::NotFound)) {
        return first;
    }
    let (title, credit) = search_terms(track, artist);
    let Some(lead) = credit
        .split(['/', '、', ',', '，', '&', ';', '；'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != credit.trim())
    else {
        return first;
    };
    let full = song_identity(track, artist);
    let items = search(base, &title, lead)?;
    let matches = lrclib_matches(items, track, &full);
    let result = lyrics_from_items(&matches, track, duration);
    if result.is_ok() {
        super::trace(|| "LRCLIB:拆分检索并核对全部署名".into());
    }
    result
}

#[cfg(test)]
#[test]
#[ignore = "只核对传入的 Apple 与 QQ 公开曲目元数据，不请求媒体或歌词。"]
fn apple_catalog_metadata_check() {
    let input =
        std::env::var("ISLAND_CREDIT_PROBE").expect("pass title, credits and seconds as JSON");
    let rows: Vec<(String, String, f64)> = serde_json::from_str(&input).unwrap();
    assert!(rows.len() <= 8);
    let mut failed = 0;
    for (t, a, d) in rows {
        let start = Instant::now();
        let resolved = chinese_credits(&t, &a, d);
        let ms = start.elapsed().as_millis();
        let (name, credit) = match resolved {
            Ok(Some(value)) => value,
            other => {
                eprintln!("catalog miss for {t}: {other:?} at {ms} ms");
                failed += 1;
                continue;
            }
        };
        let result = qq_search(QQ, &name, &credit, d, true);
        eprintln!(
            "metadata {t} => {name} / {credit} ({d}s), catalog={ms}ms total={}ms valid={:?}",
            start.elapsed().as_millis(),
            result.as_ref().map(Vec::len)
        );
        if !result.is_ok_and(|v| !v.is_empty()) {
            failed += 1;
        }
    }
    assert_eq!(failed, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recording_row(id: u64, song: &str, credits: &str) -> Value {
        json!({"trackId":id, "artistId":17, "trackName":song, "artistName":credits,"trackTimeMillis":237761})
    }

    #[test]
    fn apple_catalog_uses_identity_and_same_id_even_for_two_equal_length_duets() {
        let original = json!({"results":[recording_row(10,"雨聲","Lead & Other"),recording_row(11,"雨聲","Lead & Guest"),recording_row(12,"雨聲 (Live)","Lead & Guest")]});
        let chinese = json!({"results":[recording_row(10,"雨聲","主唱 & 乙"),recording_row(12,"雨聲 (Live)","主唱 & 甲"),recording_row(11,"雨聲","主唱 & 甲")]});
        let mut urls = Vec::new();
        let found = resolve("雨聲", "Lead & Guest", 237., |url| {
            urls.push(url.to_owned());
            Ok(if urls.len() == 1 {
                original.clone()
            } else {
                chinese.clone()
            })
        })
        .unwrap()
        .unwrap();
        assert_eq!(urls.len(), 2);
        assert!(urls[0].contains("Lead%20Guest") && urls[1].contains("lookup?id=11&"));
        assert_eq!(found, (simplified("雨聲"), "主唱 & 甲".into()));
        assert_eq!(terms(&found.0, &found.1), format!("{} 主唱 甲", found.0));
        let items = json!([
            {"songmid":"wrong","songname":"雨聲","interval":237,"singer":[{"name":"主唱"},{"name":"乙"}]},
            {"songmid":"live","songname":"雨聲 (Live)","interval":237,"singer":[{"name":"主唱"},{"name":"甲"}]},
            {"songmid":"cut","songname":"雨聲","interval":222,"singer":[{"name":"主唱"},{"name":"甲"}]},
            {"songmid":"cover","songname":"雨聲","interval":237,"singer":[{"name":"其他"}]},
            {"songmid":"partial","songname":"雨聲","interval":237,"singer":[{"name":"主唱"}]},
            {"songmid":"invalid?id","songname":"雨聲","interval":237,"singer":[{"name":"甲"},{"name":"主唱"}]},
            {"songmid":"ok","songname":"雨聲","interval":237,"singer":[{"name":"甲"},{"name":"主唱"}]}
        ]);
        assert_eq!(
            exact_qq_ids(items.as_array().unwrap(), &found.0, &found.1, 237.),
            vec!["ok"]
        );
    }

    #[test]
    fn apple_catalog_rejects_unrelated_or_ambiguous_translations() {
        let first = json!({"results":[recording_row(11,"同名","Lead & Guest")]});
        let good = recording_row(11, "同名", "甲 & 乙");
        let mut other_artist = good.clone();
        other_artist["artistId"] = json!(23);
        let mut other_length = good.clone();
        other_length["trackTimeMillis"] = json!(237790);
        for rows in [
            vec![other_artist],
            vec![other_length],
            vec![recording_row(11, "同名", "甲")],
            vec![recording_row(11, "同名 (Live)", "甲 & 乙")],
            vec![recording_row(11, "同名", "甲 & 丙"), good.clone()],
            vec![recording_row(23, "同名", "甲 & 乙")],
        ] {
            let result = resolve("同名", "Lead & Guest", 238., |url| {
                Ok(if url.contains("/lookup?") {
                    json!({"results":rows})
                } else {
                    first.clone()
                })
            })
            .unwrap();
            assert!(result.is_none());
        }
        for name in ["Lead & Other", "Lead & Guest (Live)", "Random"] {
            let result = resolve("同名", name, 238., |url| {
                assert!(!url.contains("/lookup?"));
                Ok(first.clone())
            })
            .unwrap();
            assert!(result.is_none());
        }
    }

    #[test]
    fn apple_catalog_skips_unneeded_requests_and_rejects_opaque_results() {
        for (title, artist, seconds) in [
            ("track", "artist", 100.),
            ("曲名", "甲、乙", 100.),
            ("曲名", "Artist", 0.),
            ("曲名", "Artist", f64::NAN),
            ("仮名かな", "Artist", 20.),
        ] {
            assert!(
                resolve(title, artist, seconds, |_| panic!("should not call out"))
                    .unwrap()
                    .is_none()
            );
        }
        assert!(matches!(
            resolve("曲名", "Lead", 180., |_| Ok(
                json!({"results":"unexpected"})
            )),
            Err(FetchError::InvalidResponse(_))
        ));
        assert!(versioned("曲名 (Live)"));
        assert!(versioned("曲名 【现场】"));
        assert!(!versioned("曲名"));
    }

    #[cfg(windows)]
    #[test]
    fn apple_catalog_windows_chinese_mapping_is_used_for_queries_only() {
        assert_eq!(simplified("樂團與聽眾 - Song"), "乐团与听众 - Song");
        assert_eq!(simplified("雨聲🌙"), "雨声🌙");
        assert_eq!(simplified("Live & Acoustic"), "Live & Acoustic");
        assert_eq!(identity("樂團", "藝人"), identity("乐团", "艺人"));
        assert_ne!(song_identity("樂團", "藝人"), song_identity("乐团", "艺人"));
    }
}
