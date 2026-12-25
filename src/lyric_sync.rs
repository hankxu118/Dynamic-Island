//! A fixed bank of level followers. Only per-player channel meters enter here.
use super::{lyrics, App};
use crate::music_volume::{Level, PeakReader};
use std::collections::VecDeque;

const BARS: usize = 23;
// Equal positions in compact and expanded views. No samples travel along x.
const COMPACT: [usize; 5] = [2, 7, 11, 15, 20];

const METER_FLOOR: f32 = 0.001;

// Missing session data and measured silence are different. Give mixer
// handoffs a short grace period and musical pauses a longer one. Once
// folded, only a real non-silent player sample can bring the bars back.
#[derive(Default)]
struct MeterVisibility {
    quiet_since: Option<f64>,
    last_local: Option<f64>,
    hidden: bool,
}

impl MeterVisibility {
    fn update(&mut self, now: f64, sample: Option<f32>) {
        if !now.is_finite() {
            return;
        }
        if let Some(energy) = sample.filter(|v| (0.0..=1.0).contains(v)) {
            self.last_local = Some(now);
            if energy >= METER_FLOOR {
                self.quiet_since = None;
                self.hidden = false;
                return;
            }
        }
        let start = *self.quiet_since.get_or_insert(now);
        // Count from the first missed frame, not the preceding good one.
        let missing_since = self.last_local.unwrap_or(start).max(start);
        if now - missing_since >= 0.85 || now - start >= 4.0 {
            self.hidden = true;
        }
    }
}

#[derive(Default)]
pub(super) struct Signal {
    meter: PeakReader,
    visibility: MeterVisibility,
    at: Option<f64>,
    last: Option<f64>,
    drawn: Option<f64>,
    ceiling: f32,
    average: f32,
    deviation: f32,
    targets: [f32; BARS],
    points: [f32; BARS],
}

impl Signal {
    pub(super) fn meter_visible(&self) -> bool {
        !self.visibility.hidden
    }

    // Do not briefly flash a flat waveform on every song while routed away.
    pub(super) fn reset(&mut self, same_player: bool) {
        let visibility = std::mem::take(&mut self.visibility);
        *self = Self::default();
        if same_player {
            self.visibility = visibility;
        }
    }

    #[cfg(test)]
    fn push(&mut self, t: f64, energy: f32) {
        if self.input(t, Level::mono(energy)) {
            self.advance(t);
        }
    }

    fn input(&mut self, t: f64, level: Level) -> bool {
        let Level {
            energy,
            left,
            right,
        } = level;
        if !t.is_finite()
            || ![energy, left, right]
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
        {
            return false;
        }
        let dt = (t - self.last.unwrap_or(t - 1. / 30.)).clamp(0., 0.12) as f32;
        self.last = Some(t);
        self.ceiling = energy.max(self.ceiling * (1. - 0.19 * dt)).max(0.035);
        let delta = energy - self.average;
        let swing = delta / (delta.abs() + self.deviation + self.ceiling * 0.024);
        let strength = energy / self.ceiling;
        let emphasis = swing * (strength * 2.).min(1.);
        self.average += delta * dt / (0.22 + dt);
        self.deviation += (delta.abs() - self.deviation) * dt / (0.28 + dt);
        if energy < METER_FLOOR {
            self.targets.fill(0.);
            return true;
        }
        // Preserve stereo balance and dynamics. The outer bars lean towards
        // their own channel and follow sustained levels. The centre catches
        // transients. A constant signal settles, independent of the clock.
        let pan = (right - left) / (right + left + 0.008);
        let sustain = self.average / self.ceiling;
        let fast = (0.63 * strength + 0.64 * emphasis).clamp(0., 1.);
        let body = (0.56 * sustain + 0.23 * strength + 0.16 * emphasis).clamp(0., 1.);
        for (i, value) in self.targets.iter_mut().enumerate() {
            let x = (i as f32 - 11.) / 11.;
            let edge = x.abs();
            let mix = [
                0.30, 0.61, 0.86, 0.48, 0.12, 0.32, 0.58, 0.90, 0.40, 0.16, 0.66, 1.0,
            ][11 - i.abs_diff(11)];
            let shape = (1. - 0.61 * edge * edge) * (0.79 + 0.21 * mix);
            let directional = (1. + x * pan * 1.4).clamp(0.10, 1.48);
            *value = ((body + (fast - body) * mix) * shape * directional).clamp(0., 1.);
        }
        true
    }

    // Integrate every existing paint frame, even between mixer updates.
    // Short attack, longer release. No independent animation timer.
    fn advance(&mut self, t: f64) {
        let dt = (t - self.drawn.unwrap_or(t - 1. / 60.)).clamp(0., 0.075) as f32;
        self.drawn = Some(t);
        if self.last.is_none_or(|at| t - at > 0.14) {
            self.targets.fill(0.);
        }
        for (i, (value, target)) in self.points.iter_mut().zip(self.targets).enumerate() {
            let edge = i.abs_diff(11) as f32 / 11.;
            let tau = if target > *value {
                0.047 + 0.033 * edge
            } else if target == 0. {
                0.046
            } else {
                0.116 + 0.055 * edge
            };
            let a = 1. - (-dt / tau).exp();
            *value += (target - *value) * a;
            if (*value - target).abs() < 0.004 {
                *value = target;
            }
        }
    }

    pub(super) fn bar(&self, i: usize, n: usize) -> f32 {
        self.points[if n == 5 { COMPACT[i] } else { i }]
    }

    fn poll(&mut self, source: &str, now: f64, position: f64) -> Option<(f64, f32)> {
        if self.last.is_some_and(|t| now - t > 0.38) {
            self.points.fill(0.);
            self.targets.fill(0.);
            self.last = None;
            self.drawn = None;
            self.ceiling = 0.;
            self.average = 0.;
            self.deviation = 0.;
        }
        let sample = self.meter.sample(source, position);
        self.consume(now, sample)
    }

    fn consume(&mut self, now: f64, sample: Option<(f64, Level)>) -> Option<(f64, f32)> {
        let point = sample
            .filter(|(_, level)| self.input(now, *level))
            .map(|(stamp, level)| (stamp, level.energy));
        self.visibility.update(now, point.map(|(_, energy)| energy));
        self.advance(now);
        point
    }
}

#[derive(Default)]
pub(crate) struct Calibration {
    anchors: Option<Vec<f64>>,
    active: Option<usize>,
    points: Vec<(f64, f32)>,
    recent: VecDeque<(usize, i32)>,
    pub(crate) correction: Option<i32>,
}

impl Calibration {
    fn interrupt(&mut self) {
        self.active = None;
        self.points.clear();
    }

    // Accept only a sustained attack after a quieter interval. Reject noisy
    // windows with competing onsets instead of locking on a drum pattern.
    fn onset(points: &[(f64, f32)]) -> Option<i32> {
        if points.len() < 8 || points.first()?.0 > -0.42 || points.last()?.0 < 0.44 {
            return None;
        }
        let mut strongest = 0.0_f32;
        let mut next = 0.0_f32;
        let mut at = 0.0;
        for block in points.windows(5) {
            let [(a, la), (b, lb), (c, lc), (d, ld), (e, le)] = *block else {
                continue;
            };
            if d.abs() > 0.48
                || b - a > 0.105
                || c - b > 0.105
                || d - c > 0.105
                || e - d > 0.105
                || d - a < 0.060
            {
                continue;
            }
            let quiet = la.max(lb).max(lc);
            let attack = ld.min(le);
            if attack < 0.006 || quiet > attack * 0.55 {
                continue;
            }
            let score = (attack - quiet) * attack / (0.003 + quiet);
            if score > strongest {
                next = strongest;
                strongest = score;
                at = (c + d) * 0.5;
            } else {
                next = next.max(score);
            }
        }
        (strongest > 0. && next < 0.62 * strongest).then_some((at * 1000.).round() as i32)
    }

    fn vote(&mut self, i: usize, millis: i32) {
        if self.recent.iter().any(|&(line, _)| line == i) {
            return;
        }
        if self.recent.len() >= 8 {
            self.recent.pop_front();
        }
        self.recent.push_back((i, millis));
        // Four different lines must agree. A single loud transient cannot
        // move the lyrics. Use the median, limit corrections and avoid jitter.
        let mut offsets: Vec<_> = self.recent.iter().map(|&(_, offset)| offset).collect();
        if offsets.len() < 4 {
            return;
        }
        offsets.sort_unstable();
        let mid = offsets[offsets.len() / 2];
        let total = offsets.len();
        offsets.retain(|value| (*value - mid).abs() <= 75);
        if offsets.len() < 4 || offsets.len() * 4 < total * 3 {
            return;
        }
        let median = (offsets[(offsets.len() - 1) / 2] + offsets[offsets.len() / 2]) / 2;
        let measured = if median.abs() < 45 {
            0
        } else {
            median.clamp(-450, 450)
        };
        if self.correction.is_none_or(|v| (measured - v).abs() >= 45) {
            self.correction = Some(measured);
        }
    }

    fn observe(&mut self, doc: &lyrics::Lyrics, pos: f64, peak: f32) {
        let marks = self.anchors.get_or_insert_with(|| {
            let mut marks = Vec::new();
            for line in &doc.lines {
                if line.text.trim().is_empty() || lyrics::is_credit(&line.text) {
                    continue;
                }
                let stamp = line
                    .spans
                    .first()
                    .map_or(line.t as f64, |s| s.start_ms as f64 / 1000.);
                if stamp > 0.75 && marks.last().is_none_or(|t| stamp - t > 1.48) {
                    marks.push(stamp);
                }
            }
            marks
        });
        let index = marks.partition_point(|&t| t + 0.65 < pos);
        let candidate = marks
            .get(index)
            .copied()
            .filter(|&stamp| pos >= stamp - 0.74);
        if self.active != Some(index) || candidate.is_none() {
            if let Some(previous) = self.active.take() {
                if let Some(value) = Self::onset(&self.points) {
                    self.vote(previous, value);
                }
                self.points.clear();
            }
        }
        if let Some(stamp) = candidate {
            self.active = Some(index);
            let at = pos - stamp;
            if self.points.len() < 64 && self.points.last().is_none_or(|(t, _)| at > *t + 0.012) {
                self.points.push((at, peak));
            }
        }
    }
}

// Apple Music sometimes revises its projected integer tick by a few tens
// of milliseconds. A single-frame correction can move the highlight backwards.
// Limit only the visual slew for line-only lyrics. Track switches replace
// LyricsState and therefore drop this phase with the rest of the old song.
#[derive(Clone, Copy)]
pub(super) struct SweepClock {
    at: f64,
    position: f64,
    drawn: f64,
}

impl SweepClock {
    fn sample(last: Option<Self>, at: f64, position: f64, limit: f64) -> Self {
        let mut next = Self { at, position, drawn: position };
        let Some(prev) = last else { return next };
        let dt = at - prev.at;
        let predicted = prev.drawn + dt;
        let error = position - predicted;
        // The Apple phase estimator limits routine corrections to -60/+80 ms.
        // Never ease a seek, an expired observation or a long gap in drawing.
        if (0.0..=0.20).contains(&dt)
            && (position - prev.position - dt).abs() <= 0.090
            && error.abs() <= 0.100
        {
            let max_step = dt * 0.06;
            next.drawn = (predicted + error.clamp(-max_step, max_step)).min(limit);
        }
        next
    }
}

impl App {
    fn update_sweep_clock(&mut self, locked: bool) {
        let m = &self.media;
        self.ly.sweep_clock = m.projection_limit
            .filter(|&limit| {
                !locked && m.playing && m.position < limit && m.sampled_at.is_some()
                    && self.settings.player.highlight && self.music_seek_ui.is_none()
                    && self.ly.lyrics.as_ref().is_some_and(|doc| doc.synced)
                    && crate::smtc::apple_music::is_source(&m.source)
            })
            .map(|limit| SweepClock::sample(self.ly.sweep_clock, self.t, m.position, limit));
    }

    // Use only for drawing, after the authoritative clock has picked a line.
    pub(super) fn sweep_time(&self, line: &lyrics::LyricsLine, time: f32) -> f32 {
        if !line.spans.is_empty() || self.music_seek_ui.is_some() {
            return time;
        }
        self.ly.sweep_clock.map_or(time, |s| time + (s.drawn - s.position) as f32)
    }

    #[cfg(test)]
    pub(crate) fn preview_route(&mut self, t: f64, energy: Option<f32>) {
        self.music_signal.consume(t, energy.map(|v| (t, Level::mono(v))));
    }

    #[cfg(test)]
    pub(crate) fn preview_meter(&mut self, levels: &[f32]) {
        for (k, level) in levels.iter().enumerate() {
            self.music_signal.push(k as f64 / 30., *level);
        }
    }

    #[cfg(test)]
    pub(crate) fn preview_stereo(&mut self, at: f64, left: f32, right: f32) {
        let energy = ((left * left + right * right) * 0.5).sqrt();
        if self.music_signal.input(at, Level { energy, left, right }) {
            self.music_signal.advance(at);
        }
    }

    pub(crate) fn lyric_sync_adjustment_ms(&self) -> Option<i32> {
        self.settings
            .player
            .auto_lyric_sync
            .then_some(self.ly.sync.correction)
            .flatten()
    }
    pub(super) fn lyric_delay_seconds(&self) -> f64 {
        (self
            .settings
            .lyric_delay_ms
            .saturating_add(self.lyric_sync_adjustment_ms().unwrap_or_default())) as f64
            / 1000.
    }
    pub(crate) fn update_lyric_sync(&mut self, locked: bool) {
        self.update_sweep_clock(locked);
        let auto = self.settings.player.auto_lyric_sync;
        let cal = &mut self.ly.sync;
        if !auto && (cal.anchors.is_some() || cal.correction.is_some()) {
            *cal = Calibration::default();
        }
        let media = &self.media;
        let t = self.t;
        let signal = &mut self.music_signal;
        if !media.playing
            || media.source.is_empty()
            || self.music_seek_ui.is_some()
            || self
                .music_volume_ui
                .is_some_and(|(v, muted)| v == 0 || muted)
            || self.fullscreen_hidden
            || locked
        {
            if signal.at.is_some() {
                signal.reset(true);
            }
            cal.interrupt();
            return;
        }
        let current = media.position;
        if !current.is_finite() {
            return;
        }
        let clock = current - t;
        if signal.at.is_some_and(|last| (clock - last).abs() > 0.30) {
            signal.reset(true);
            cal.interrupt();
        }
        signal.at = Some(clock);
        let sample = signal.poll(&media.source, t, current);
        if signal.last.is_none() || !signal.meter_visible() {
            // Never infer an onset from a break in the local audio route.
            cal.interrupt();
            return;
        }
        if let Some((stamp, peak)) = sample {
            if auto && media.sampled_at.is_some() && super::lyric_key_matches(&self.ly.key, media) {
                if let Some(doc) = self.ly.lyrics.as_ref().filter(|l| l.synced) {
                    cal.observe(doc, stamp, peak);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_route_missing_folds_and_first_real_sample_restores_both_sizes() {
        for hz in [20, 30, 60, 120] {
            let mut signal = Signal::default();
            let feed = |s: &mut Signal, i: i32, energy: Option<f32>| {
                let t = i as f64 / hz as f64;
                s.consume(t, energy.map(|e| (t, Level::mono(e))))
            };
            for i in 0..hz {
                feed(&mut signal, i, Some(0.3));
            }
            assert!(signal.bar(11, 23) > 0.5);
            for i in hz..hz * 2 {
                assert_eq!(feed(&mut signal, i, None), None);
                if i * 10 <= hz * 18 {
                    assert!(signal.meter_visible(), "brief handoff");
                }
            }
            assert!(!signal.meter_visible());
            assert_eq!(signal.points, [0.; BARS]);
            signal.reset(true);
            assert!(!signal.meter_visible(), "no flash between remote songs");
            for (i, energy) in [0., f32::NAN, -0.1, 1.1, 0.0001].into_iter().enumerate() {
                feed(&mut signal, 2*hz+i as i32, Some(energy));
                assert!(!signal.meter_visible());
            }
            assert!(feed(&mut signal, 2*hz+5, Some(0.45)).is_some());
            assert!(signal.meter_visible());
            assert!(signal.bar(2, 5) > 0. && signal.bar(11, 23) > 0.);
        }
    }

    #[test]
    fn meter_route_zero_only_reports_fold_but_musical_pauses_do_not_flash() {
        let mut s = Signal::default();
        // A successful meter call with all zeros is not evidence of sound.
        for i in 0..=120 {
            let t = i as f64 / 30.;
            s.consume(t, Some((t, Level::mono(0.))));
        }
        assert!(!s.meter_visible());
        s.reset(false);
        assert!(s.meter_visible());
        // Repeated coarse timeline corrections must not restart the grace period.
        for i in 0..=10 {
            s.consume(i as f64 * 0.1, None);
            if i % 3 == 0 { s.reset(true); }
        }
        assert!(!s.meter_visible());
        s.reset(false);
        for i in 0..=90 {
            let t = i as f64 / 30.;
            let energy = if i == 0 { 0.32 } else { 0. };
            s.consume(t, Some((t, Level::mono(energy))));
            assert!(s.meter_visible());
        }
        assert_eq!(s.points, [0.; BARS], "no artificial motion in the pause");
        s.consume(3.04, Some((3.04, Level::mono(0.15))));
        assert!(s.meter_visible() && s.bar(2, 5) > 0.);
    }

    #[test]
    fn apple_sweep_clock_absorbs_integer_revisions_and_catches_up() {
        for hz in [20, 30, 60, 120] {
            let dt = 1. / hz as f64;
            let mut last = SweepClock::sample(None, 0., 100., 104.);
            let mut drift = 0.;
            for i in 1..=hz*5 {
                let t = i as f64 * dt;
                if i == hz { drift -= 0.060; }
                if i == hz*3 { drift += 0.080; }
                let next = SweepClock::sample(Some(last), t, 100. + t + drift, 110.);
                let step = (next.drawn - last.drawn) / dt;
                assert!((0.939..=1.061).contains(&step), "{hz} Hz: {step}");
                assert!((next.drawn - next.position).abs() < 0.081);
                last = next;
            }
            assert!((last.drawn - last.position).abs() < 1e-8);
        }
    }

    #[test]
    fn apple_sweep_clock_respects_seek_stall_and_frame_gaps() {
        let start = SweepClock::sample(None, 0., 40., 42.);
        let revised = SweepClock::sample(Some(start), 0.02, 39.99, 42.);
        assert!(revised.drawn > start.drawn);
        let near_limit = SweepClock::sample(Some(revised), 0.04, 40.01, 40.015);
        assert_eq!(near_limit.drawn, 40.015);
        for (t, pos) in [(0.04, 8.), (0.04, 58.), (0.8, 40.77)] {
            assert_eq!(SweepClock::sample(Some(revised), t, pos, 70.).drawn, pos);
        }
    }

    #[test]
    fn apple_sweep_clock_cannot_retime_word_cues_seeks_or_other_players() {
        let _lock = crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = App::new(&Default::default(), crate::app::Options { fetch_lyrics: false });
        let doc = lyrics::parse_lrc("[00:10]AB\n[00:12]C<00:13>D<00:14>");
        assert!(doc.lines[0].spans.is_empty() && !doc.lines[1].spans.is_empty());
        app.ly.lyrics = Some(doc.clone());
        app.settings.player.highlight = true;
        app.settings.lyric_delay_ms = -450;
        app.media.source = crate::smtc::apple_music::APP_ID.into();
        app.media.sampled_at = Some(std::time::Instant::now());
        app.media.playing = true;
        app.media.position = 11.;
        app.media.projection_limit = Some(13.);
        app.t = 2.;
        app.update_sweep_clock(false);
        app.t += 0.02;
        app.media.position -= 0.01;
        app.update_sweep_clock(false);
        let raw = app.lyric_position();
        assert!((raw - 11.44).abs() < 0.0001);
        assert!(app.sweep_time(&doc.lines[0], raw) > 11.46);
        assert_eq!(app.sweep_time(&doc.lines[1], 12.1), 12.1);
        assert_eq!(app.lyric_position(), raw);
        app.music_seek_ui = Some((70., app.media.title.clone()));
        assert_eq!(app.sweep_time(&doc.lines[0], 70.), 70.);
        app.update_sweep_clock(false);
        assert!(app.ly.sweep_clock.is_none());
        app.music_seek_ui = None;
        app.media.playing = false;
        app.update_sweep_clock(false);
        assert!(app.ly.sweep_clock.is_none());
        app.media.playing = true;
        app.media.position = 12.;
        app.update_sweep_clock(false);
        assert_eq!(app.sweep_time(&doc.lines[0], 12.), 12.);
        app.update_sweep_clock(true);
        assert!(app.ly.sweep_clock.is_none());
        app.media.position = 13.;
        app.update_sweep_clock(false);
        assert!(app.ly.sweep_clock.is_none());
        app.media.position = 11.;
        app.media.source = "Spotify.exe".into();
        app.update_sweep_clock(false);
        assert!(app.ly.sweep_clock.is_none());
        app.media.source = "AppleMusic.exe".into();
        app.media.projection_limit = None;
        app.update_sweep_clock(false);
        assert!(app.ly.sweep_clock.is_none());
    }

    #[test]
    fn automatic_alignment_waits_for_consistent_distinct_phrases() {
        let mut s = Calibration::default();
        let doc =
            lyrics::parse_lrc("[00:02]甲\n[00:05]乙\n[00:08]丙\n[00:11]丁\n[00:14]戊\n[00:17]己");
        for (n, lag) in [0.18, 0.20, 0.19, -0.31, 0.21].into_iter().enumerate() {
            let center = 2.0 + n as f64 * 3.;
            for k in -22..=22 {
                let relative = k as f64 / 30.;
                s.observe(
                    &doc,
                    center + relative,
                    if relative < lag { 0.02 } else { 0.19 },
                );
            }
            if n < 4 {
                assert_eq!(s.correction, None);
            }
        }
        assert!((s.correction.unwrap() - 190).abs() <= 25);
        let mut s = Calibration::default();
        for _ in 0..10 {
            s.vote(1, 170);
        }
        assert_eq!(s.correction, None);
        for (i, delta) in [-220, -215, -190, -210].into_iter().enumerate() {
            s.vote(i + 2, delta);
        }
        assert_eq!(s.correction, Some(-212));
    }
    #[test]
    fn automatic_alignment_rejects_constant_signal_or_competing_pulses() {
        for f in [0, 1, 2] {
            let points: Vec<_> = (-15..16)
                .map(|k| {
                    (
                        k as f64 / 24.,
                        match f {
                            0 => 0.0,
                            1 => 0.2,
                            _ => {
                                if (k + 15) % 6 < 3 {
                                    0.01
                                } else {
                                    0.13
                                }
                            }
                        },
                    )
                })
                .collect();
            assert_eq!(Calibration::onset(&points), None);
        }
    }
    #[test]
    fn meter_moves_in_place_and_does_not_advance_a_history_strip() {
        let mut s = Signal::default();
        for k in 0..30 {
            s.push(k as f64 / 30., 0.);
        }
        assert!(s.points.iter().all(|p| *p == 0.));
        s.push(1., 0.92);
        let first = s.points;
        assert!(first.iter().all(|v| *v > 0. && *v < 0.7));
        assert!((0..11).all(|i| first[i] == first[22 - i]));
        s.advance(1.016);
        assert!((0..BARS).all(|i| s.points[i] > first[i]));
        for i in 0..5 {
            assert_eq!(s.bar(i, 5), s.bar(COMPACT[i], 23));
        }
        s.push(1.04, 0.);
        for k in 1..24 {
            let prior = s.points;
            s.push(1.04 + k as f64 * 0.04, 0.);
            assert!((0..BARS).all(|i| s.points[i] <= prior[i]));
        }
        assert!(s.points.iter().all(|p| *p == 0.));
    }

    #[test]
    fn meter_recovers_headroom_for_small_level_changes_in_loud_passages() {
        let mut s = Signal::default();
        for i in 0..180 {
            s.push(i as f64 * 0.04, 0.95);
        }
        let settled = s.points;
        for i in 180..210 {
            s.push(i as f64 * 0.04, 0.95);
        }
        for (a, b) in settled.iter().zip(s.points) {
            assert!((a - b).abs() < 0.005);
        }
        let a = s.bar(2, 5);
        assert!((0.50..0.75).contains(&a));
        s.push(8.4, 0.91);
        let b = s.bar(2, 5);
        s.push(8.44, 0.99);
        assert!(a - b > 0.065 && s.bar(2, 5) - b > 0.15);
        assert!(s.points.iter().all(|&v| (0.0..=1.0).contains(&v)));
        let last = s.points;
        for invalid in [f32::NAN, f32::INFINITY, 1.5, -0.1] {
            s.push(10., invalid);
        }
        assert_eq!(last, s.points);
        for i in 0..8 {
            s.push(8.48 + i as f64 * 0.04, 0.);
        }
        assert!(s.points.iter().all(|v| *v == 0.));
    }

    #[test]
    fn stereo_bars_keep_their_side_at_all_refresh_rates() {
        for fps in [20, 30, 60, 120] {
            let mut s = Signal::default();
            // Let both envelopes settle before comparing refresh rates.
            for k in 0..3 * fps {
                let t = k as f64 / fps as f64;
                s.input(
                    t,
                    Level {
                        left: 0.8,
                        right: 0.1,
                        energy: 0.57,
                    },
                );
                s.advance(t);
            }
            assert!(s.bar(0, 5) > s.bar(4, 5) * 3.);
            assert!((0.59..0.68).contains(&s.bar(2, 5)));
            for i in 1..=fps {
                s.advance(3. + i as f64 / fps as f64);
            }
            assert_eq!(s.points, [0.; BARS]);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Only observes player meter statistics. No audio capture or playback changes."]
    fn live_animated_bar_levels_read_only() {
        let source = std::env::var("ISLAND_METER_TEST_PLAYER").unwrap();
        let mut signal = Signal::default();
        let mut distinct = std::collections::BTreeSet::new();
        let mut ranges = std::collections::BTreeSet::new();
        let mut n = 0;
        let mut high = 0;
        let mut active = 0;
        let start = std::time::Instant::now();
        for _ in 0..82 {
            let t = start.elapsed().as_secs_f64();
            if let Some((_, peak)) = signal.poll(&source, t, t) {
                if peak > 0.001 {
                    active += 1;
                }
                let heights: [u8; 5] =
                    std::array::from_fn(|i| ((2.2 + signal.bar(i, 5) * 11.8) * 1.2).round() as u8);
                if heights.iter().all(|&h| h >= 16) {
                    high += 1;
                }
                distinct.insert(heights);
                ranges.insert(heights[4]);
                n += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(35));
        }
        println!(
            "frames={n} nonzero={active} patterns={} distinct heights={} fully peaked={high}",
            distinct.len(),
            ranges.len()
        );
        assert!(n > 5 && active > 0 && distinct.len() > 1 && signal.meter_visible(),
            "expected visible changing bars while local audio is playing");
    }
}
