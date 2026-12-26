//! Keep commands tied to the song shown when they were issued. Use the same
//! independent media samples the lyrics use to verify transport outcomes.
use super::{NowPlaying, Shared};
use std::time::{Duration, Instant};

impl NowPlaying {
    pub fn same_seek_track(&self, other: &Self) -> bool {
        !self.title.trim().is_empty()
            && self.source.eq_ignore_ascii_case(&other.source)
            && self.title == other.title
            && self.artist == other.artist
            && (self.album.is_empty() || other.album.is_empty() || self.album == other.album)
            && !matches!((self.song_id,other.song_id),(Some(a),Some(b)) if a!=b)
            && self.duration > 0.
            && other.duration > 0.
            && (self.duration - other.duration).abs() < 1.5
    }
}

pub(super) struct Watch {
    origin: NowPlaying,
    live: Shared,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    token: u64,
    queued_at: Instant,
}

impl Watch {
    pub(super) fn new(
        view: &NowPlaying,
        live: Shared,
        generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
        token: u64,
    ) -> Self {
        let mut origin = view.clone();
        origin.artwork = None;
        Self {
            origin,
            live,
            generation,
            token,
            queued_at: Instant::now(),
        }
    }

    pub(super) fn mode_current(&self, change: super::ModeChange) -> bool {
        self.queued_at.elapsed() < Duration::from_secs(2)
            && self.generation.load(std::sync::atomic::Ordering::Acquire) == self.token
            && self.live.lock().is_ok_and(|m| {
                m.source == self.origin.source
                    && m.is_music()
                    && m.modes.same_controls(&self.origin.modes)
                    && m.modes.allows(change)
            })
    }

    pub(super) fn change_mode(&self, change: super::ModeChange, source: &str) -> bool {
        #[cfg(windows)]
        { self.origin.modes.apply(change, source, || self.mode_current(change)) }
        #[cfg(not(windows))]
        { let _ = (change, source); false }
    }

    pub(super) fn current(&self) -> bool {
        self.generation.load(std::sync::atomic::Ordering::Acquire) == self.token
            && self
                .live
                .lock()
                .is_ok_and(|m| self.origin.same_seek_track(&m))
    }

    fn snapshot(&self) -> Option<NowPlaying> {
        if self.generation.load(std::sync::atomic::Ordering::Acquire) != self.token {
            return None;
        }
        let current = self.live.lock().ok()?;
        self.origin
            .same_seek_track(&current)
            .then(|| current.clone())
    }

    #[cfg(windows)]
    pub(super) fn netease(&self, target: f64, system: impl FnOnce() -> bool) -> bool {
        use super::{music_log, netease_seek};
        let Some(before) = self.snapshot() else {
            return false;
        };
        if !target.is_finite() || target < 0. || !before.duration.is_finite() {
            return false;
        }
        let target = target.min(before.duration);
        let begin = Instant::now();
        if system() {
            let ok = self.confirm(&before, begin, target, Duration::from_millis(1400));
            music_log::state(
                "网易云跳转",
                if ok {
                    "系统进度已确认"
                } else {
                    "系统请求未确认"
                },
            );
            // Don't send an extra click when the system might have accepted a slow seek.
            return ok;
        }
        let Some(before) = self.snapshot() else {
            return false;
        };
        if before
            .sampled_at
            .is_none_or(|t| before.playing && t.elapsed() > Duration::from_secs(3))
        {
            music_log::state("网易云跳转", "播放时钟不可用");
            return false;
        }
        let issued = Instant::now();
        let delivered = netease_seek::request(target, before.duration, || self.current());
        if !delivered {
            music_log::state("网易云跳转", "未匹配可操作的主窗口");
            return false;
        }
        let ok = self.confirm(&before, issued, target, Duration::from_millis(1450));
        music_log::state(
            "网易云跳转",
            if ok {
                "客户端进度已确认"
            } else {
                "客户端进度未确认"
            },
        );
        ok
    }

    fn confirm(
        &self,
        before: &NowPlaying,
        issued: Instant,
        target: f64,
        timeout: Duration,
    ) -> bool {
        loop {
            let Some(now) = self.snapshot() else {
                return false;
            };
            if confirmed(before, &now, issued, target) {
                return true;
            }
            let left = timeout.saturating_sub(issued.elapsed());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(65).min(left));
        }
    }
}

fn confirmed(before: &NowPlaying, now: &NowPlaying, issued: Instant, target: f64) -> bool {
    if !before.same_seek_track(now)
        || !now.position.is_finite()
        || !before.position.is_finite()
        || !target.is_finite()
        || !(0.0..=before.duration).contains(&target)
    {
        return false;
    }
    let (Some(old), Some(new)) = (before.sampled_at, now.sampled_at) else {
        return false;
    };
    if new <= old || new <= issued {
        return false;
    }
    let advance = |from: Instant, to: Instant, playing: bool| {
        if playing {
            to.saturating_duration_since(from).as_secs_f64()
        } else {
            0.
        }
    };
    let at_request = (before.position + advance(old, issued, before.playing)).min(before.duration);
    let natural = (before.position + advance(old, new, before.playing)).min(before.duration);
    let elapsed = advance(issued, new, now.playing);
    let distance = (target - at_request).abs();
    // Reject a clock that simply kept playing, especially near the start of
    // a repeated line where a broad "within three seconds" test passes.
    let displaced = (now.position - natural).abs();
    if distance > 0.10 && displaced < (distance * 0.48).clamp(0.065, 0.4) {
        return false;
    }
    let precision = (before.duration / 1600.).clamp(0.23, 0.68);
    let tolerance = if distance < 0.6 {
        precision.min(0.12)
    } else {
        precision
    };
    let latest = (target + elapsed + tolerance).min(before.duration + tolerance);
    now.position >= target - tolerance && now.position <= latest
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    };
    fn track(t: Instant) -> NowPlaying {
        NowPlaying {
            source: "cloudmusic.exe".into(),
            title: "模拟曲目".into(),
            artist: "测试".into(),
            song_id: Some(4242),
            duration: 200.,
            position: 51.,
            sampled_at: Some(t),
            playing: true,
            ..Default::default()
        }
    }

    #[test]
    fn netease_feedback_rejects_a_naturally_advancing_clock_even_near_target() {
        let t = Instant::now();
        let before = track(t);
        let sent = t + Duration::from_millis(50);
        let mut m = before.clone();
        for k in [1, 2, 4, 6] {
            m.sampled_at = Some(t + Duration::from_millis(k * 250));
            m.position = 51. + k as f64 / 4.;
            for target in [50.2, 50.8, 51.3, 51.5, 52., 105.] {
                assert!(!confirmed(&before, &m, sent, target));
            }
        }
        m.position = 50.6;
        assert!(confirmed(&before, &m, sent, 49.25));
        m.position = 49.3;
        assert!(confirmed(&before, &m, sent, 49.25));
        m.position = 55.;
        assert!(!confirmed(&before, &m, sent, 49.25));
    }

    #[test]
    fn netease_feedback_checks_song_and_requires_fresh_samples() {
        let t = Instant::now();
        let mut before = track(t);
        before.playing = false;
        let mut m = before.clone();
        m.position = 82.;
        assert!(!confirmed(&before, &m, t, 82.));
        m.sampled_at = Some(t + Duration::from_millis(260));
        assert!(confirmed(&before, &m, t, 82.));
        m.song_id = Some(71);
        assert!(!confirmed(&before, &m, t, 82.));
        m.song_id = None;
        assert!(confirmed(&before, &m, t, 82.));
        m.source = "AppleMusic.exe".into();
        assert!(!confirmed(&before, &m, t, 82.));
        m = before.clone();
        m.sampled_at = None;
        assert!(!confirmed(&before, &m, t, 51.));
    }

    #[test]
    fn netease_feedback_expires_on_a_new_click_or_track_change() {
        let t = Instant::now();
        let m = track(t);
        let counter = Arc::new(AtomicU64::new(1));
        let live = Arc::new(Mutex::new(m.clone()));
        let watch = Watch::new(&m, live.clone(), counter.clone(), 1);
        assert!(watch.current());
        assert!(!watch.confirm(&m, t, 1., Duration::ZERO));
        live.lock().unwrap().title = "换曲".into();
        assert!(!watch.current());
        *live.lock().unwrap() = m.clone();
        counter.store(2, Ordering::Release);
        assert!(!watch.current());
        assert!(!watch.confirm(&m, t, 1., Duration::from_secs(5)));
    }
}
