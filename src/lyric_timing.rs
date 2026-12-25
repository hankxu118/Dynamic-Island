//! Extra timing metadata from existing responses and local user files.
//! Timings in the document are absolute. Only display code estimates pacing.
use super::{parse_time, valid_spans, Lyrics, LyricsLine, TimedSpan, MAX_TEXT};
use std::{io::Read, path::Path, sync::OnceLock};

fn ms(t: f32) -> u32 {
    (f64::from(t) * 1000.).round() as u32
}

pub(super) fn shift(line: &mut LyricsLine, offset: i32) {
    line.t = (line.t - offset as f32 / 1000.).max(0.);
    let shifted = |n: u32| (i64::from(n) - i64::from(offset)).clamp(0, 86_400_000) as u32;
    for s in &mut line.spans {
        s.start_ms = shifted(s.start_ms);
        s.end_ms = shifted(s.end_ms);
    }
    if line.spans.iter().any(|s| s.start_ms >= s.end_ms) {
        line.spans.retain(|s| s.start_ms < s.end_ms);
    }
}

pub(super) fn enhanced(body: &str, base: f32, t: f32, next: Option<f32>) -> LyricsLine {
    let plain = || LyricsLine {
        t,
        text: body.to_owned(),
        spans: Vec::new(),
    };
    if !body.contains('<') || !body.contains(':') {
        return plain();
    }
    static TAG: OnceLock<regex::Regex> = OnceLock::new();
    let tag = TAG.get_or_init(|| {
        regex::Regex::new(r"<([0-9]{1,4}:[0-9]{1,2}(?:[.,:][0-9]{1,4})?)>").unwrap()
    });
    let start = ms(t);
    let original = ms(base);
    let mut stamp = start;
    let mut last = 0;
    let mut text = String::with_capacity(body.len());
    let mut spans = Vec::new();
    let mut valid = true;
    for cap in tag.captures_iter(body) {
        let token = cap.get(0).unwrap();
        let part = &body[last..token.start()];
        last = token.end();
        let from = text.len();
        text.push_str(part);
        let Some(end) = parse_time(&cap[1])
            .map(ms)
            .and_then(|n| n.checked_sub(original))
            .and_then(|v| start.checked_add(v))
        else {
            valid = false;
            continue;
        };
        if end < stamp || end > 86_400_000 {
            valid = false;
        }
        if !part.trim().is_empty() {
            if end == stamp || spans.len() >= 512 {
                valid = false;
            }
            if valid {
                spans.push(TimedSpan {
                    from,
                    to: text.len(),
                    start_ms: stamp,
                    end_ms: end,
                });
            }
        }
        stamp = end;
    }
    if last == 0 {
        return plain();
    }
    let from = text.len();
    text.push_str(&body[last..]);
    // A following line is a real boundary if no terminal tag was supplied.
    // Avoid stretching the last word across a long instrumental break.
    if !body[last..].trim().is_empty() {
        if let Some(end) = next.map(ms).filter(|e| *e > stamp && *e - stamp <= 3000) {
            spans.push(TimedSpan {
                from,
                to: text.len(),
                start_ms: stamp,
                end_ms: end,
            });
        }
    }
    let leading = text.len() - text.trim_start().len();
    let text = text.trim().to_owned();
    for s in &mut spans {
        s.from = s.from.saturating_sub(leading).min(text.len());
        s.to = s.to.saturating_sub(leading).min(text.len());
    }
    if !valid || !valid_spans(&text, &spans) {
        spans.clear();
    }
    LyricsLine { t, text, spans }
}

pub(super) fn timed(lyrics: &Lyrics) -> bool {
    lyrics.synced
        && lyrics
            .lines
            .iter()
            .any(|l| !l.spans.is_empty() && !super::is_credit(&l.text))
}

// A same-stem local sidecar is an explicit user override. No directory scans,
// changes to the original cache, or additional provider requests.
pub(super) fn sidecar(path: &Path) -> Option<Lyrics> {
    for ext in ["yrc", "elrc"] {
        let Ok(file) = std::fs::File::open(path.with_extension(ext)) else {
            continue;
        };
        if !file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_TEXT as u64)
        {
            continue;
        }
        let mut raw = String::new();
        if file
            .take(MAX_TEXT as u64 + 1)
            .read_to_string(&mut raw)
            .is_err()
            || raw.len() > MAX_TEXT
        {
            continue;
        }
        let lyrics = super::parse_lrc(&raw);
        if timed(&lyrics) {
            return Some(lyrics);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::*;
    #[test]
    fn word_times_yrc_preserves_durations_and_cache_boundaries() {
        let raw="\u{feff}{\"t\":0}\n[1000,3010](1000,85,0)甲(1085,345,0)乙(1750,1620,0)丙(3370,640,0) A\n[8000,1250](8000,1250,0)丁";
        let d = parse_lrc(raw);
        assert!(d.synced);
        assert_eq!(d.lines[0].text, "甲乙丙 A");
        assert_eq!(
            d.lines[0].spans[2],
            TimedSpan {
                from: 6,
                to: 9,
                start_ms: 1750,
                end_ms: 3370
            }
        );
        assert_eq!(d.lines[0].spans[0].end_ms, 1085);
        assert_eq!(d.lines[1].text, "");
        let p = std::env::temp_dir().join(format!("island-yrc-{}.lrc", std::process::id()));
        write_cache(&p, &d);
        let saved = read_cache(&p).unwrap();
        let _ = std::fs::remove_file(p);
        assert_eq!(saved.lines[0].spans, d.lines[0].spans);
    }

    #[test]
    fn word_times_enhanced_handles_repetitions_and_offset_once() {
        let parsed = parse_lrc(
            "[offset:125]\n[00:02.00][00:12.00]<00:02.000>甲<00:02.10> A <00:02.900>乙<00:04.50>",
        );
        assert_eq!(parsed.lines.len(), 2);
        let l = &parsed.lines[0];
        assert_eq!(l.text, "甲 A 乙");
        assert_eq!(
            l.spans[0],
            TimedSpan {
                from: 0,
                to: 3,
                start_ms: 1875,
                end_ms: 1975
            }
        );
        assert_eq!(
            l.spans[2],
            TimedSpan {
                from: 6,
                to: 9,
                start_ms: 2775,
                end_ms: 4375
            }
        );
        assert_eq!(parsed.lines[1].spans[0].start_ms, 11875);
        assert!((parsed.lines[1].t - 11.875).abs() < 0.001);
        let prefix = parse_lrc("[00:02]甲<00:02.111>乙\n[00:04]丙");
        assert_eq!(prefix.lines[0].spans[1].end_ms, 4000);
        assert_eq!(prefix.lines[0].spans[0].end_ms, 2111);
    }

    #[test]
    fn word_times_use_netease_metadata_only_when_valid() {
        let mut doc = serde_json::json!({"lrc":{"lyric":"[00:01]甲乙"},"yrc":{"lyric":"[1000,1400](1000,320,0)甲(1320,1080,0)乙"}});
        let measured = parse_netease_lyrics(&doc).unwrap();
        assert_eq!(measured.lines[0].spans[0].end_ms, 1320);
        doc["yrc"]["lyric"] = serde_json::Value::from("[9999,200](1,1,0)甲");
        let fallback = parse_netease_lyrics(&doc).unwrap();
        assert_eq!(fallback.lines[0].text, "甲乙");
        assert!(fallback.lines[0].spans.is_empty());
    }
    #[test]
    fn word_times_invalid_data_falls_back_to_text() {
        let d = parse_lrc("[00:01]x <3 y\n[00:02]<00:02>甲<00:05>乙<00:03>\n[00:06]甲<00:99>乙");
        assert_eq!(d.lines[0].text, "x <3 y");
        assert_eq!(d.lines[1].text, "甲乙");
        assert_eq!(d.lines[2].text, "甲乙");
        assert!(d.lines.iter().all(|l| l.spans.is_empty()));
        let d = parse_lrc("[2500,1500](1000,10,0)甲(3400,8000,0)乙");
        assert!(d.lines.iter().all(|l| l.spans.is_empty()));
        let early = parse_lrc("[offset:350]\n[00:00]<00:00>甲<00:00.1>乙<00:01>");
        assert_eq!(early.lines[0].t, 0.);
        assert_eq!(early.lines[0].spans[0].start_ms, 0);
        assert_eq!(early.lines[0].spans[0].end_ms, 650);
    }

    #[test]
    fn word_times_prefer_valid_sidecar_without_overwriting_fallback() {
        let dir = std::env::temp_dir().join(format!("island-sidecar-{}", std::process::id()));
        let path = dir.join("netease-123.lrc");
        write_cache(&path, &parse_lrc("[00:01]甲乙"));
        let original = std::fs::read(&path).unwrap();
        std::fs::write(path.with_extension("yrc"), "[bad]").unwrap();
        assert_eq!(read_cache(&path).unwrap().lines[0].text, "甲乙");
        std::fs::write(path.with_extension("elrc"), "[00:01]甲<00:01.3>乙<00:02>").unwrap();
        assert_eq!(read_cache(&path).unwrap().lines[0].spans[0].end_ms, 1300);
        std::fs::write(
            path.with_extension("yrc"),
            "[1000,1000](1000,160,0)甲(1160,840,0)乙",
        )
        .unwrap();
        assert_eq!(read_cache(&path).unwrap().lines[0].spans[0].end_ms, 1160);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        for ext in ["yrc", "elrc", "lrc"] {
            let _ = std::fs::remove_file(path.with_extension(ext));
        }
        let _ = std::fs::remove_dir(dir);
    }
}
