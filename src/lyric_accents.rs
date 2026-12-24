//! Analyze once per loaded document, independent of playback and the user's timing offset.
use crate::lyrics::{Lyrics, LyricsLine};
use std::collections::HashMap;

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Accent {
    #[default]
    Plain,
    Chorus,
    Held { from: usize, to: usize },
}

impl Accent {
    pub(crate) fn amount(self, byte: usize) -> f32 {
        match self {
            Self::Plain => 0.0,
            Self::Chorus => 0.8,
            Self::Held { from, to } if (from..to).contains(&byte) => 1.0,
            Self::Held { .. } => 0.0,
        }
    }
}

// Only standalone headings or an explicit prefix. Never scan the actual lyrics for labels.
fn section(text: &str) -> (Option<bool>, &str) {
    let text = text.trim();
    let (tag, body) = if text.starts_with(['[', '【', '(', '（']) {
        let Some((tag, body)) = text.split_once([']', '】', ')', '）']) else { return (None, text) };
        (tag.strip_prefix(['[', '【', '(', '（']).unwrap_or(tag).trim(), body.trim())
    } else {
        text.split_once([':', '：']).unwrap_or((text, ""))
    };
    let name = tag.split([':', '：']).next().unwrap_or("").trim()
        .trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_ascii_lowercase();
    match name.as_str() {
        "chorus" | "hook" | "refrain" | "副歌" => (Some(true), body),
        "verse" | "intro" | "outro" | "bridge" | "pre-chorus" | "prechorus" | "pre chorus"
        | "post-chorus" | "interlude" | "主歌" | "前奏" | "间奏" | "尾奏" | "桥段"
        | "过渡" | "预副歌" => (Some(false), body),
        _ => (None, text),
    }
}

// An isolated timestamp, a long LRC line or the gap before the next line is not a held note.
fn held(line: &LyricsLine) -> Option<Accent> {
    if !(2..=512).contains(&line.spans.len()) { return None; }
    let mut durations = Vec::with_capacity(line.spans.len());
    let mut end = 0;
    let mut last_ms = 0;
    for span in &line.spans {
        let word = line.text.get(span.from..span.to)?.trim();
        if span.from < end || word.is_empty() || span.end_ms <= span.start_ms
            || span.start_ms < last_ms { return None; }
        end = span.to;
        last_ms = span.start_ms;
        durations.push(span.end_ms - span.start_ms);
    }
    let (i, &longest) = durations.iter().enumerate().max_by_key(|(_, ms)| **ms)?;
    if !(1200..=8000).contains(&longest) { return None; }
    durations.swap_remove(i);
    let middle = durations.len() / 2;
    let median = *durations.select_nth_unstable(middle).1;
    if longest < median.saturating_mul(2) { return None; }
    let s = &line.spans[i];
    let word = line.text[s.from..s.to].trim();
    let limit = if word.is_ascii() { 12 } else { 2 };
    if word.chars().count() > limit || word.contains(char::is_whitespace)
        || !word.chars().any(char::is_alphabetic) { return None; }
    Some(Accent::Held { from: s.from, to: s.to })
}

fn phrase(text: &str) -> String {
    let key: String = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let minimum = if key.is_ascii() { 8 } else { 4 };
    if key.chars().count() < minimum || !key.chars().any(char::is_alphabetic) { String::new() }
    else { key }
}

pub(crate) fn analyze(lyrics: &Lyrics) -> Vec<Accent> {
    let lines = &lyrics.lines;
    let mut out = vec![Accent::Plain; lines.len()];
    if !lyrics.synced { return out; }

    let mut keys = Vec::with_capacity(lines.len());
    let mut sung = 0_usize;
    let mut chorus = None;
    for (i, line) in lines.iter().enumerate() {
        let (label, body) = section(&line.text);
        if let Some(on) = label { chorus = on.then_some((line.t, 4)); }
        if body.trim().is_empty() || !line.t.is_finite() {
            if label.is_none() { chorus = None; }
            keys.push(String::new());
            continue;
        }
        sung += 1;
        if let Some((start, left)) = &mut chorus {
            if *left > 0 && (0.0..=20.0).contains(&(line.t - *start)) {
                out[i] = Accent::Chorus;
                *left -= 1;
            }
        }
        if let Some(note) = held(line) { out[i] = note; }
        keys.push(phrase(body));
    }

    // Only adjacent, distinct lines match. Store a bounded number of starts per pair;
    // an endlessly alternating hook is weak evidence and is discarded altogether.
    let mut pairs = HashMap::new();
    for (i, pair) in keys.windows(2).enumerate() {
        let gap = lines[i + 1].t - lines[i].t;
        if pair[0].is_empty() || pair[1].is_empty() || pair[0] == pair[1]
            || !(0.3..=12.0).contains(&gap) { continue; }
        let starts = pairs.entry((&pair[0], &pair[1])).or_insert_with(Vec::new);
        if starts.len() < 5 { starts.push(i); }
    }
    let mut repeated = vec![false; lines.len()];
    for starts in pairs.values().filter(|s| (2..=4).contains(&s.len())) {
        for &i in starts {
            if starts.iter().any(|&j| i.abs_diff(j) >= 3 && (lines[i].t - lines[j].t).abs() >= 12.0) {
                repeated[i..i + 2].fill(true);
            }
        }
    }

    // Spend the limited motion budget on real notes and explicit labels before guesses.
    let mut budget = (sung / 3).max(4);
    let mut notes = (sung / 5).max(1);
    for accent in &mut out {
        if matches!(accent, Accent::Held { .. }) {
            if notes == 0 { *accent = Accent::Plain; }
            else { notes -= 1; budget -= 1; }
        }
    }
    let mut labels = out.iter().filter(|&&a| a == Accent::Chorus).count();
    let mut run = 0;
    for (accent, repeat) in out.iter_mut().zip(repeated) {
        let explicit = *accent == Accent::Chorus;
        if explicit { labels -= 1; }
        if !matches!(accent, Accent::Held { .. }) {
            if run < 4 && budget > 0 && (explicit || repeat && budget > labels) {
                *accent = Accent::Chorus;
                budget -= 1;
            } else { *accent = Accent::Plain; }
        }
        run = if *accent == Accent::Plain { 0 } else { run + 1 };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{parse_lrc, TimedSpan};

    #[test]
    fn lyric_accents_headings_stop_at_next_section() {
        let doc = parse_lrc("[00:00][Chorus 2]\n[00:01]一二三四\n[00:04]五六七八\n[00:06][Verse]\n[00:07]唱到[副歌]这里\n[00:09]【副歌】下一行");
        use Accent::*;
        assert_eq!(analyze(&doc), [Plain, Chorus, Chorus, Plain, Plain, Chorus]);
    }

    #[test]
    fn lyric_accents_distant_pairs_ignore_case_and_punctuation() {
        let doc = parse_lrc("[00:00]Alpha beta!\n[00:03]甲乙丙丁\n[00:06]另起一段\n[00:22]ALPHA BETA\n[00:25]甲乙，丙丁");
        use Accent::*;
        assert_eq!(analyze(&doc), [Chorus, Chorus, Plain, Chorus, Chorus]);
    }

    #[test]
    fn lyric_accents_short_nearby_and_looped_lines_stay_plain() {
        for raw in ["[00:00]Hey\n[00:03]啦啦\n[00:20]Hey\n[00:23]啦啦",
                    "[00:00]甲乙丙丁\n[00:01]一二三四\n[00:02]甲乙丙丁\n[00:03]一二三四"] {
            assert!(analyze(&parse_lrc(raw)).iter().all(|a| *a == Accent::Plain));
        }
        let raw = (0..40).map(|i| format!("[00:{i:02}]{}\n", ["一二三四", "甲乙丙丁"][i % 2])).collect::<String>();
        assert_eq!(analyze(&parse_lrc(&raw)), vec![Accent::Plain; 40]);
    }

    #[test]
    fn lyric_accents_heavily_labelled_songs_keep_a_motion_budget() {
        let raw = (0..36).map(|i| format!("[00:{i:02}]副歌：测试第{i}句\n")).collect::<String>();
        let doc = parse_lrc(&raw);
        let result = analyze(&doc);
        assert_eq!(result.len(), 36);
        assert_eq!(result.iter().filter(|&&a| a == Accent::Chorus).count(), 12);
        assert!(result.windows(5).all(|w| w.contains(&Accent::Plain)));
        assert_eq!(result, analyze(&doc));
    }

    #[test]
    fn lyric_accents_held_note_uses_original_byte_range() {
        let mut doc = parse_lrc("[00:00]甲乙丙");
        doc.lines[0].spans = vec![
            TimedSpan { from: 0, to: 3, start_ms: 0, end_ms: 260 },
            TimedSpan { from: 3, to: 6, start_ms: 260, end_ms: 2000 },
            TimedSpan { from: 6, to: 9, start_ms: 2000, end_ms: 2350 },
        ];
        let a = analyze(&doc)[0];
        assert_eq!(a, Accent::Held { from: 3, to: 6 });
        assert_eq!([a.amount(0), a.amount(3), a.amount(6)], [0.0, 1.0, 0.0]);
        assert_eq!(Accent::Chorus.amount(0), 0.8);
        doc.lines[0].spans[1].end_ms = 580;
        assert_eq!(analyze(&doc), [Accent::Plain]);
        doc.lines[0].spans[1].from = 4;
        assert_eq!(analyze(&doc), [Accent::Plain]);
        doc.synced = false;
        assert_eq!(analyze(&doc), [Accent::Plain]);
    }
}
