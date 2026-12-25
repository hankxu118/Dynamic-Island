//! Align delayed whole-second Windows publications with a monotonic clock.
//! Track changes, seeks and precise (fractional) reports never inherit a phase.
use super::{apple_music, distinct_metadata, NowPlaying, SystemSample};
use std::time::Instant;

const HORIZON: f64 = 2.05;
#[derive(Default)]
pub(super) struct Clock(Option<Anchor>);

struct Anchor {
    stamp: u64,
    raw: f64,
    // Estimate at publication, before UI or IPC delay.
    position: f64,
    limit: f64,
    running: bool,
    repeats: u8,
    // Credible interval of actual time at the last publication.
    band: Option<(f64, f64)>,
    received: Instant,
    age: f64,
}

impl Anchor {
    fn at(&self, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(self.received).as_secs_f64() + self.age;
        (self.position + elapsed).min(self.limit)
    }
}

impl Clock {
    pub(super) fn apply(&mut self, next: &mut SystemSample, prev: Option<&SystemSample>) -> bool {
        let m = &mut next.media;
        if !apple_music::is_source(&m.source) || m.duration <= 0. || !m.duration.is_finite() {
            self.0 = None;
            return false;
        }
        let (Some(stamp), Some(raw), Some(now)) =
            (m.event_time_ms, next.raw_position, m.sampled_at)
        else {
            self.0 = None;
            return false;
        };
        if !raw.is_finite() || raw.fract() != 0. || raw < 0. || raw > m.duration + 1. {
            self.0 = None;
            return false;
        }
        let same = prev.is_some_and(|prior| {
            let p = &prior.media;
            p.source == m.source
                && p.title == m.title
                && !distinct_metadata(&m.artist, &p.artist)
                && !distinct_metadata(&m.album, &p.album)
                && (p.duration - m.duration).abs() < 1.5
        });
        let old_track_event = !same
            && prev.is_some_and(|p| {
                p.media.source == m.source
                    && p.media.event_time_ms == Some(stamp)
                    && p.raw_position == Some(raw)
            });
        if !same {
            self.0 = None;
        }
        let age = if m.playing {
            (m.position - raw).max(0.)
        } else {
            0.
        };
        let old = self.0.as_ref();
        let cap = |x: f64| x.clamp(0., m.duration);
        let store = |a: &Anchor, m: &mut NowPlaying| {
            m.position = a.at(now).clamp(0., m.duration);
            m.projection_limit = Some(a.limit.min(m.duration));
        };
        if let Some(a) = old {
            if a.running == m.playing && (stamp < a.stamp || (stamp == a.stamp && raw == a.raw)) {
                // New cover/metadata, duplicate polling and out-of-order events
                // are not evidence that the player has advanced.
                store(a, m);
                next.raw_position = Some(a.raw);
                m.event_time_ms = Some(a.stamp);
                return true;
            }
        }
        let mut pos = raw;
        let mut age_now = age.min(HORIZON);
        let mut headroom = HORIZON;
        let mut band = None;
        let mut repeats = 0;
        if old_track_event {
            pos = 0.;
            age_now = 0.;
        } else if !m.playing {
            if let Some(a) = old.filter(|a| a.stamp == stamp && a.raw == raw) {
                pos = a.at(now);
            }
            headroom = 0.;
        } else if let Some(a) = old.filter(|a| !a.running && a.stamp == stamp && a.raw == raw) {
            pos = a.position;
            age_now = 0.;
        } else if age > HORIZON {
            age_now = 0.;
            headroom = 0.;
        } else if let Some(a) = old.filter(|a| a.running && stamp > a.stamp) {
            let dt = (stamp - a.stamp) as f64 / 1000.;
            let step = raw - a.raw;
            let predicted = a.position + dt;
            if step == 0. {
                repeats = a.repeats.saturating_add(1);
                // One consecutive zero at startup is normal. Multiple equal
                // reports cannot keep a stalled clock advancing forever.
                pos = predicted.min(a.limit);
                headroom = (a.limit - pos).max(0.);
            } else if step > 0. && (step - dt).abs() <= 1.06 && dt <= 4.2 {
                // This Apple client publishes the previous integer tick. The
                // transition from 0 and occasional +2 increments reveal its
                // fractional phase. Intersect the feasible ranges instead of
                // restarting on each raw second. Small slack tolerates jitter.
                let window = (raw + 0.99, raw + 2.04);
                let (lo, hi) = a.band.map_or(window, |(l, h)| {
                    let overlap = (
                        (l + dt - 0.003).max(window.0),
                        (h + dt + 0.003).min(window.1),
                    );
                    if overlap.0 <= overlap.1 {
                        overlap
                    } else {
                        window
                    }
                });
                band = Some((lo, hi));
                let estimate = (lo + hi) * 0.5;
                // Keep an observed zero as the phase origin. A mid-song join
                // has no such anchor until the second distinct publication.
                pos = if a.band.is_none() && a.raw > 0. && a.repeats == 0 {
                    estimate
                } else if a.limit <= a.position {
                    estimate
                } else {
                    predicted + (predicted.clamp(lo, hi) - predicted).clamp(-0.060, 0.080)
                };
            } else if raw > 0. {
                // Forward or reverse seek. Its timestamp is current, not a
                // sample from the preceding second.
                pos = raw + 0.5;
            }
        } else if raw > 0. && old.is_none() {
            pos = raw + 0.5;
        }
        let next = Anchor {
            stamp,
            raw,
            position: cap(pos),
            limit: cap(pos + headroom),
            running: m.playing,
            repeats,
            band,
            received: now,
            age: age_now,
        };
        store(&next, m);
        self.0 = Some(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ArtworkCache, MediaKind};
    use super::*;
    use std::time::Duration;
    fn sample(
        c: &mut ArtworkCache,
        t0: Instant,
        ms: u64,
        raw: f64,
        age: u64,
        playing: bool,
        title: &str,
    ) -> NowPlaying {
        let now = t0 + Duration::from_millis(ms);
        let m = NowPlaying {
            source: apple_music::APP_ID.into(),
            title: title.into(),
            artist: "test".into(),
            duration: 240.,
            playing,
            sampled_at: Some(now),
            event_time_ms: Some(100000 + ms - age),
            position: raw + if playing { age as f64 / 1000. } else { 0. },
            playback_type: MediaKind::Music,
            ..Default::default()
        };
        c.system_result(
            Ok(Some(SystemSample {
                media: m,
                raw_position: Some(raw),
            })),
            now,
        )
        .unwrap()
    }
    #[test]
    fn apple_whole_seconds_follow_the_song_from_zero_through_skipped_ticks() {
        let mut c = ArtworkCache::default();
        let t = Instant::now();
        let mut last = 0.;
        for (ms, raw) in [(0, 0.), (1200, 0.), (2224, 1.), (3252, 2.)] {
            let m = sample(&mut c, t, ms + 120, raw, 120, true, "A");
            assert!((m.position - (ms + 120) as f64 / 1000.).abs() < 0.001);
            last = m.position;
        }
        for k in 3..=185 {
            let ms = 1200 + k * 1025;
            let raw = (ms - 1090) / 1000;
            let m = sample(&mut c, t, ms + 120, raw as f64, 120, true, "A");
            assert!(
                (m.position - (ms + 120) as f64 / 1000.).abs() < 0.15,
                "{ms} {}",
                m.position
            );
            assert!(((m.position - last) - 1.025).abs() < 0.085);
            last = m.position;
        }
    }
    #[test]
    fn apple_display_never_runs_away_when_cover_refreshes_or_timeline_stalls() {
        let mut c = ArtworkCache::default();
        let t = Instant::now();
        sample(&mut c, t, 0, 80., 0, true, "A");
        let m = sample(&mut c, t, 1030, 81., 0, true, "A");
        let limit = m.projection_limit.unwrap();
        assert!(limit < 85.);
        for k in [1400, 2600, 43000] {
            let n = sample(&mut c, t, k, 81., k - 1030, true, "A");
            assert_eq!(n.projected(9.), limit);
            assert!(n.position <= limit);
        }
        let old = sample(&mut c, t, 43030, 30., 42200, true, "A");
        assert_eq!(old.position, limit);
        let next = sample(&mut c, t, 44000, 7., 0, true, "A");
        assert!((7.0..8.).contains(&next.position));
        let stale = sample(&mut c, t, 44030, 7., 30, true, "B");
        assert_eq!(stale.position, 0.);
        let fresh = sample(&mut c, t, 45000, 0., 0, true, "B");
        assert_eq!(fresh.position, 0.);
    }
    #[test]
    fn apple_pause_resume_precision_and_reverse_seek_do_not_accrue_silence() {
        let mut c = ArtworkCache::default();
        let t = Instant::now();
        let a = sample(&mut c, t, 10, 20., 0, true, "A");
        let b = sample(&mut c, t, 610, 20., 600, false, "A");
        assert!((b.position - a.position - 0.6).abs() < 0.001);
        assert_eq!(b.projected(50.), b.position);
        let r = sample(&mut c, t, 12100, 20., 12090, true, "A");
        assert_eq!(r.position, b.position);
        let f = sample(&mut c, t, 13000, 80., 0, true, "A");
        assert!((80.0..81.).contains(&f.position));
        let r = sample(&mut c, t, 14000, 5., 0, true, "A");
        assert!((5.0..6.).contains(&r.position));
        let p = sample(&mut c, t, 15000, 12.34, 60, true, "A");
        assert!((p.position - 12.4).abs() < 0.001 && p.projection_limit.is_none());
    }

    #[test]
    #[ignore = "Numeric system-event fixture, supplied explicitly. No player control."]
    fn replay_apple_publications() {
        let trace = std::fs::read_to_string(std::env::var("ISLAND_CLOCK_TRACE").unwrap()).unwrap();
        let mut c = ArtworkCache::default();
        let t = Instant::now();
        let mut count = 0;
        let mut max = 0.0_f64;
        let mut before = 0.0_f64;
        let mut last = 0.;
        for row in trace.lines() {
            let (ms, p) = row.trim().split_once(' ').unwrap();
            let ms: u64 = ms.parse().unwrap();
            let raw: f64 = p.parse().unwrap();
            let m = sample(&mut c, t, ms, raw, 0, true, "Trace");
            let elapsed = ms as f64 / 1000.;
            before = before.max((raw - elapsed).abs());
            max = max.max((m.position - elapsed).abs());
            assert!(m.position >= last && m.position <= 240.);
            last = m.position;
            count += 1;
        }
        println!("count={count} peak distance from first zero before={before:.3}s after={max:.3}s");
        assert!(count > 120 && max < 0.20 && before > 1.5);
    }
}
