//! Player-scoped playback order. Windows reports shuffle and repeat as
//! independent controls, and a writable control need not report its value.
#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use windows::Media::{
    Control::GlobalSystemMediaTransportControlsSession as Session,
    MediaPlaybackAutoRepeatMode as WindowsRepeat,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeChange {
    Shuffle(bool),
    Repeat(Repeat),
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackModes {
    pub can_shuffle: bool,
    pub can_repeat: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    // Only the media thread compares COM identities. Even if two sessions
    // use the same app ID, the command goes to the exact one we displayed.
    #[cfg(windows)]
    target: Option<Arc<Session>>,
}

impl PlaybackModes {
    pub fn available(&self) -> bool {
        self.can_shuffle || self.can_repeat
    }

    pub fn allows(&self, change: ModeChange) -> bool {
        match change {
            ModeChange::Shuffle(_) => self.can_shuffle,
            ModeChange::Repeat(_) => self.can_repeat,
        }
    }

    pub fn confirms(&self, change: ModeChange) -> bool {
        self.allows(change)
            && match change {
                ModeChange::Shuffle(active) => self.shuffle == Some(active),
                ModeChange::Repeat(repeat) => self.repeat == Some(repeat),
            }
    }

    pub(crate) fn same_target(&self, other: &Self) -> bool {
        #[cfg(windows)]
        match (&self.target, &other.target) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
        #[cfg(not(windows))]
        {
            let _ = other;
            true
        }
    }

    pub(crate) fn same_controls(&self, other: &Self) -> bool {
        self.can_shuffle == other.can_shuffle
            && self.can_repeat == other.can_repeat
            && self.same_target(other)
    }

    #[cfg(windows)]
    pub(super) fn read(session: &Session, previous: Option<&Self>) -> Self {
        let Ok(info) = session.GetPlaybackInfo() else {
            return Self::default();
        };
        let Ok(controls) = info.Controls() else {
            return Self::default();
        };
        let can_shuffle = controls.IsShuffleEnabled().unwrap_or(false);
        let can_repeat = controls.IsRepeatEnabled().unwrap_or(false);
        if !can_shuffle && !can_repeat {
            return Self::default();
        }
        let shuffle = info.IsShuffleActive().ok().and_then(|v| v.Value().ok());
        let repeat = info
            .AutoRepeatMode()
            .ok()
            .and_then(|v| v.Value().ok())
            .and_then(Repeat::from_windows);
        let target = previous
            .and_then(|old| old.target.as_ref())
            .filter(|s| s.as_ref() == session)
            .cloned()
            .unwrap_or_else(|| Arc::new(session.clone()));
        Self {
            can_shuffle,
            can_repeat,
            shuffle,
            repeat,
            target: Some(target),
        }
    }

    #[cfg(windows)]
    pub(super) fn apply(
        &self,
        change: ModeChange,
        source: &str,
        current: impl Fn() -> bool,
    ) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        if !self.allows(change)
            || source.is_empty()
            || !target
                .SourceAppUserModelId()
                .is_ok_and(|id| id.to_string() == source)
        {
            return false;
        }
        // Capability can change with an ad, radio programme or new queue.
        let live = Self::read(target, Some(self));
        if !live.allows(change) || !current() {
            return false;
        }
        if live.confirms(change) {
            return true;
        }
        super::media_result(|| match change {
            ModeChange::Shuffle(active) => target.TryChangeShuffleActiveAsync(active),
            ModeChange::Repeat(repeat) => target.TryChangeAutoRepeatModeAsync(repeat.windows()),
        }) == Some(true)
    }
}

impl PartialEq for PlaybackModes {
    fn eq(&self, other: &Self) -> bool {
        self.same_controls(other) && self.shuffle == other.shuffle && self.repeat == other.repeat
    }
}
impl Eq for PlaybackModes {}

#[cfg(windows)]
impl Repeat {
    fn from_windows(v: WindowsRepeat) -> Option<Self> {
        match v {
            WindowsRepeat::None => Some(Self::Off),
            WindowsRepeat::List => Some(Self::All),
            WindowsRepeat::Track => Some(Self::One),
            _ => None,
        }
    }

    fn windows(self) -> WindowsRepeat {
        match self {
            Self::Off => WindowsRepeat::None,
            Self::All => WindowsRepeat::List,
            Self::One => WindowsRepeat::Track,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::{ControlWorker, NowPlaying, Transport};
    use std::{
        sync::{mpsc, Arc as SharedArc, Mutex},
        time::Duration,
    };

    #[cfg(windows)]
    #[test]
    #[ignore = "Read the named music player's mode flags only, without sending commands"]
    fn playback_mode_inspect_one_installed_music_session() {
        use super::super::{init_winrt, media_result};
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
        let player = std::env::var("ISLAND_INSPECT_MUSIC_MODES").expect("specify one music source");
        assert!(crate::music_launcher::known_source(&player));
        let _apartment = init_winrt();
        let manager = media_result(Manager::RequestAsync).expect("SMTC manager");
        let mut count = 0;
        for session in manager.GetSessions().unwrap() {
            if !session
                .SourceAppUserModelId()
                .is_ok_and(|s| s.to_string().eq_ignore_ascii_case(&player))
            {
                continue;
            }
            count += 1;
            let m = PlaybackModes::read(&session, None);
            let again = PlaybackModes::read(&session, Some(&m));
            assert!(m.same_target(&again));
            let info = session.GetPlaybackInfo().unwrap();
            let controls = info.Controls().unwrap();
            assert_eq!(m.can_repeat, controls.IsRepeatEnabled().unwrap());
            assert_eq!(m.can_shuffle, controls.IsShuffleEnabled().unwrap());
            println!("Mode inspection only. Repeat enabled={}, shuffle enabled={}, repeat known={}, shuffle known={}",
                m.can_repeat,m.can_shuffle,m.repeat.is_some(),m.shuffle.is_some());
        }
        println!("Matching music sessions={count}");
    }

    fn player() -> NowPlaying {
        let mut media = NowPlaying {
            source: "cloudmusic.exe".into(),
            title: "Example".into(),
            artist: "Artist".into(),
            duration: 210.,
            ..Default::default()
        };
        media.modes.can_shuffle = true;
        media.modes.shuffle = Some(false);
        media
    }

    #[test]
    fn playback_mode_slow_queue_drops_changed_player_and_unbound_commands() {
        let view = player();
        let clock = SharedArc::new(Mutex::new(view.clone()));
        let (ready, entered) = mpsc::channel();
        let (finish, wait) = mpsc::channel();
        let worker = ControlWorker::start_with(eframe::egui::Context::default(), move |cmd, _| {
            assert_eq!(cmd, Transport::Toggle);
            ready.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).is_ok()
        })
        .unwrap();
        let change = Transport::PlaybackMode(ModeChange::Shuffle(true));
        assert!(worker.submit(change, view.source.clone()).is_err());
        assert!(worker
            .submit_for_media(
                Transport::PlaybackMode(ModeChange::Repeat(Repeat::One)),
                &view,
                clock.clone()
            )
            .is_err());
        worker
            .submit(Transport::Toggle, view.source.clone())
            .unwrap();
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        let result = worker
            .submit_for_media(change, &view, clock.clone())
            .unwrap()
            .unwrap();
        clock.lock().unwrap().source = "Spotify.exe".into();
        finish.send(()).unwrap();
        assert!(!result.recv_timeout(Duration::from_secs(3)).unwrap());
    }

    #[test]
    fn playback_mode_and_seek_are_independent_even_when_queued_together() {
        let mut view = player();
        let clock = SharedArc::new(Mutex::new(view.clone()));
        let (ready, entered) = mpsc::channel();
        let (finish, wait) = mpsc::channel();
        let worker =
            ControlWorker::start_with(eframe::egui::Context::default(), move |cmd, source| {
                assert_eq!(source, "cloudmusic.exe");
                if cmd == Transport::Toggle {
                    ready.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                }
                !matches!(cmd, Transport::PlaybackMode(ModeChange::Shuffle(false)))
            })
            .unwrap();
        let send = |command| {
            worker
                .submit_for_media(command, &view, clock.clone())
                .unwrap()
                .unwrap()
        };
        worker
            .submit(Transport::Toggle, view.source.clone())
            .unwrap();
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        let seek = send(Transport::Seek(20.));
        let shuffle = send(Transport::PlaybackMode(ModeChange::Shuffle(true)));
        finish.send(()).unwrap();
        assert!(seek.recv_timeout(Duration::from_secs(3)).unwrap());
        assert!(shuffle.recv_timeout(Duration::from_secs(3)).unwrap());
        view.duration = 0.;
        clock.lock().unwrap().duration = 0.;
        let changed = worker
            .submit_for_media(
                Transport::PlaybackMode(ModeChange::Shuffle(true)),
                &view,
                clock,
            )
            .unwrap()
            .unwrap();
        assert!(changed.recv_timeout(Duration::from_secs(3)).unwrap());
    }

    #[test]
    fn playback_mode_native_metadata_retains_the_selected_music_session() {
        let system = player();
        let native = NowPlaying {
            modes: PlaybackModes::default(),
            song_id: Some(1),
            ..system.clone()
        };
        let picked = super::super::choose_media(Some(system.clone()), Some(native)).unwrap();
        assert_eq!(picked.song_id, Some(1));
        assert_eq!(picked.modes, system.modes);
        #[cfg(windows)]
        {
            use super::super::{ArtworkCache, SystemSample};
            let mut cache = ArtworkCache::default();
            let now = std::time::Instant::now();
            let sample = SystemSample {
                media: picked,
                raw_position: None,
            };
            assert!(cache
                .system_result(Ok(Some(sample)), now)
                .unwrap()
                .modes
                .available());
            let stale = cache.system_result(Err(()), now).unwrap();
            assert!(!stale.modes.available());
        }
    }

    #[test]
    fn playback_mode_unknown_and_disabled_do_not_confirm() {
        for can_shuffle in [false, true] {
            for can_repeat in [false, true] {
                let mut modes = PlaybackModes {
                    can_shuffle,
                    can_repeat,
                    ..Default::default()
                };
                assert_eq!(modes.available(), can_shuffle || can_repeat);
                assert!(!modes.confirms(ModeChange::Shuffle(false)));
                assert!(!modes.confirms(ModeChange::Repeat(Repeat::Off)));
                modes.shuffle = Some(true);
                modes.repeat = Some(Repeat::One);
                assert_eq!(modes.confirms(ModeChange::Shuffle(true)), can_shuffle);
                assert_eq!(modes.confirms(ModeChange::Repeat(Repeat::One)), can_repeat);
                assert!(!modes.confirms(ModeChange::Repeat(Repeat::All)));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn playback_mode_each_repeat_round_trips_and_unknown_is_not_off() {
        for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
            assert_eq!(Repeat::from_windows(repeat.windows()), Some(repeat));
        }
        assert_eq!(Repeat::from_windows(WindowsRepeat(90)), None);
    }
}
