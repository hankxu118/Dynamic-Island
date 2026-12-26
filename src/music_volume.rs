//! Windows 音量混合器中的播放器音量；只操作匹配的应用会话。
use std::{sync::{mpsc,Arc,Mutex},time::{Duration, Instant}};

type Job=Box<dyn FnOnce()+Send>;

/// 音量混合器的读写都放到这一个独立线程里。枚举音频设备在个别声卡、蓝牙或虚拟声卡驱动上
/// 可能长时间不返回，不能拖住歌曲信息采样（否则岛上一直「暂无音乐」）或播放控制。
/// 线程卡住时队列很快填满，之后的音量操作直接放弃，不再新开线程。
fn submit(job:Job)->bool {
    static WORKER:Mutex<Option<mpsc::SyncSender<Job>>>=Mutex::new(None);
    let mut worker=WORKER.lock().unwrap_or_else(|e|e.into_inner());
    if worker.is_none(){
        let (tx,rx)=mpsc::sync_channel::<Job>(2);
        if crate::resources::VOLUME.spawn(move||{while let Ok(job)=rx.recv(){job();}}).is_none(){return false;}
        *worker=Some(tx);
    }
    worker.as_ref().is_some_and(|tx|tx.try_send(job).is_ok())
}

/// 在音量线程上执行并最多等 2 秒；超时按失败处理。
fn run(job:impl FnOnce(Instant)->bool+Send+'static)->bool {
    let (tx,rx)=mpsc::sync_channel(1);
    let deadline=Instant::now()+Duration::from_secs(2);
    if !submit(Box::new(move||{let _=tx.send(Instant::now()<deadline && job(deadline));})){return false;}
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or(false)
}

type Latest=Arc<Mutex<Option<(String,Option<(u32,bool)>)>>>;

/// 采样线程用：只取音量线程上次读到的结果，从不等待。
#[derive(Default)]
pub(crate) struct Reader {
    source: String,
    at: Option<Instant>,
    latest: Latest,
}
impl Reader {
    pub fn poll(&mut self, source:&str)->Option<(u32,bool)> {
        if source.is_empty(){self.source.clear();self.at=None;return None;}
        if self.source!=source || self.at.is_none_or(|at|at.elapsed()>=Duration::from_millis(500)) {
            self.source=source.into();self.at=Some(Instant::now());
            let (latest,source)=(self.latest.clone(),source.to_string());
            submit(Box::new(move||{let value=read(&source);*latest.lock().unwrap_or_else(|e|e.into_inner())=Some((source,value));}));
        }
        self.latest.lock().unwrap_or_else(|e|e.into_inner()).as_ref().filter(|(read,_)|read==source).and_then(|(_,value)|*value)
    }
}

/// Only the per-player peak meter is read. No capture device or audio buffer.
/// Never queue multiple reads behind a slow driver on the existing volume lane.
#[derive(Default)]
pub(crate) struct PeakReader {
    stream: Option<PeakStream>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Level {
    pub energy: f32,
    pub left: f32,
    pub right: f32,
}

impl Level {
    pub fn mono(energy:f32)->Self {Self {energy,left:energy,right:energy}}
    fn channels(values:&[f32])->Option<Self> {
        if values.len()<2 || !values.iter().all(|v|v.is_finite() && (0.0..=1.0).contains(v)) {return None;}
        Some(Self {
            energy:(values.iter().map(|v|v*v).sum::<f32>() / values.len() as f32).sqrt(),
            left:values[0], right:values[1],
        })
    }
}

type Peak = (Instant, Option<Level>);
struct PeakStream {
    source: Arc<str>,
    sender: mpsc::SyncSender<Peak>,
    receiver: mpsc::Receiver<Peak>,
    pending: bool,
    next: Instant,
}

impl PeakReader {
    pub fn sample(&mut self, source: &str, at: f64) -> Option<(f64, Level)> {
        if source.is_empty() { self.stream = None; return None; }
        let now = Instant::now();
        if self.stream.as_ref().is_none_or(|stream| stream.source.as_ref() != source) {
            let (sender, receiver) = mpsc::sync_channel(1);
            self.stream = Some(PeakStream {
                source: Arc::from(source), sender, receiver, pending: false, next: now,
            });
        }
        let stream = self.stream.as_mut()?;
        let mut point = None;
        if stream.pending {
            let (stamp, value) = stream.receiver.try_recv().ok()?;
            stream.pending = false;
            let age = now.saturating_duration_since(stamp);
            if age < Duration::from_millis(110) {
                point = value.map(|peak| (at - age.as_secs_f64(), peak));
            }
            // A routed-away player can regain a local stream at any time.
            // Probe cached sessions cheaply. Enumeration has its own slower limit.
            if value.is_none() { stream.next = now + Duration::from_millis(180); }
        }
        if now >= stream.next {
            stream.next = now + Duration::from_millis(30);
            let tx = stream.sender.clone();
            let name = stream.source.clone();
            stream.pending = submit(Box::new(move || {
                let level = if now.elapsed() < Duration::from_millis(90) { player_peak(&name) } else { None };
                let _ = tx.try_send((Instant::now(), level));
            }));
        }
        point
    }
}

#[cfg(windows)]
fn player_peak(source: &str) -> Option<Level> {
    use windows::{core::Interface, Win32::Media::Audio::Endpoints::IAudioMeterInformation};
    use windows::Win32::Media::Audio::{AudioSessionStateActive,IAudioSessionControl};
    struct Meter {
        session: IAudioSessionControl,
        peak: IAudioMeterInformation,
        channels: Option<usize>,
    }
    struct MeterSet {
        source: String,
        checked: Instant,
        meters: Vec<Meter>,
        missing: bool,
    }
    thread_local! {
        static METERS: std::cell::RefCell<Option<MeterSet>> = const { std::cell::RefCell::new(None) };
    }
    METERS.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_none_or(|set| {
            let ttl=if set.missing {Duration::from_millis(650)}else{Duration::from_secs(4)};
            set.source!=source || set.checked.elapsed()>=ttl
        }) {
            let meters=platform::meter_sessions(source).into_iter().filter_map(|session| {
                let peak=session.cast::<IAudioMeterInformation>().ok()?;
                Some(Meter{session,peak,channels:None})
            }).collect();
            *slot=Some(MeterSet{source:source.to_owned(),checked:Instant::now(),meters,missing:false});
        }
        let set=slot.as_mut()?;
        let result=set.meters.iter_mut().filter_map(|entry| unsafe {
            // Apple can leave the previous render session open with a perfectly
            // valid zero meter. Do not confuse it with silence on a live stream.
            if entry.session.GetState().ok()!=Some(AudioSessionStateActive) {
                entry.channels=None;
                return None;
            }
            let meter=&entry.peak;
            let channels=*entry.channels.get_or_insert_with(||meter.GetMeteringChannelCount().unwrap_or(1) as usize);
            // One hard-limited channel should not mask variations in the other.
            // Use only the mixer's peak scalars and fall back to the mono peak.
            let mut peaks=[0.0_f32;8];
            if (2..=8).contains(&channels) {
                let values=&mut peaks[..channels];
                if meter.GetChannelsPeakValues(values).is_ok() {
                    if let Some(level)=Level::channels(values){return Some(level);}
                }
            }
            meter.GetPeakValue().ok()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).map(Level::mono)
        }).max_by(|a,b|a.energy.total_cmp(&b.energy));
        set.missing=result.is_none();
        result
    })
}
#[cfg(not(windows))]
fn player_peak(_: &str) -> Option<Level> { None }

#[cfg(all(windows,test))]
#[test]
#[ignore="Only read the selected Windows music session meter, with no playback control"]
fn live_peak_read_only() {
    let name=std::env::var("ISLAND_METER_TEST_PLAYER").unwrap();
    let mut reader=PeakReader::default();
    let mut points=0;
    let mut audible=0;
    let mut bins=[false;101];
    for _ in 0..45 {
        if let Some((_,peak))=reader.sample(&name,0.0) {
            points+=1;
            let peak=peak.energy;
            bins[(peak*100.).round() as usize]=true;
            if peak>0.0 {audible+=1;}
        }
        std::thread::sleep(Duration::from_millis(35));
    }
    println!("valid peak samples={points} nonzero={audible}, distinct levels={}",bins.iter().filter(|&&v|v).count());
    assert!(points>=5 && audible>0 && bins.iter().filter(|&&v|v).count()>1,
        "expected a playing local track with changing levels, not just successful reads");
}

pub(crate) fn executable(source:&str)->Option<String> {
    let source=source.to_lowercase();
    match source.as_str() {
        "kugou"=>Some("kugou.exe".into()),
        // QQ 音乐 22.82 起系统媒体会话的身份名改为 Tencent.QQMusic。
        "qqmusic"|"tencent.qqmusic"=>Some("qqmusic.exe".into()),
        "spotify"|"spotifymusic"=>Some("spotify.exe".into()),
        "汽水音乐"|"com.soda.music"=>Some("sodamusic.exe".into()),
        _ if source.ends_with(".exe") && !source.contains(['\\','/'])=>Some(source),
        _=>None,
    }
}

/// An exact basename is required even for packaged apps. App IDs are still
/// checked after this inexpensive first pass over the OS-provided process list.
pub(crate) fn process_exe(source:&str)->Option<String> {
    if crate::smtc::apple_music::is_source(source){return Some("AppleMusic.exe".into());}
    if source.eq_ignore_ascii_case("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"){return Some("Spotify.exe".into());}
    executable(source)
}

#[cfg(windows)]
mod platform {
    use windows::{core::Interface,Win32::{
        Media::Audio::{AudioSessionStateActive,AudioSessionStateExpired,IAudioSessionControl,IAudioSessionControl2,IAudioSessionManager2,IMMDeviceEnumerator,ISimpleAudioVolume,MMDeviceEnumerator,DEVICE_STATE_ACTIVE,eRender},
        System::Com::{CoCreateInstance,CoInitializeEx,CLSCTX_ALL,COINIT_MULTITHREADED},
    }};

    fn matches(pid:u32,source:&str)->bool {
        if source.eq_ignore_ascii_case("kwmusic.exe") && crate::smtc::player_process::image_is(pid,"KwService.exe"){return crate::smtc::kuwo::is_service(pid);}
        if let Some(exe)=super::executable(source){return crate::smtc::player_process::image_is(pid,&exe);}
        crate::smtc::player_process::app_id_is(pid,source)
    }

    pub fn sessions(source:&str)->Vec<(bool, ISimpleAudioVolume)> {
        enumerate(source,false).into_iter().filter_map(|session| {
            let active = unsafe { session.GetState().ok() == Some(AudioSessionStateActive) };
            Some((active, session.cast().ok()?))
        }).collect()
    }

    // Only the read-only meter may look at the secondary playback process.
    // Volume and mute commands retain their exact original session identity.
    pub fn meter_sessions(source:&str)->Vec<IAudioSessionControl> {
        enumerate(source,crate::smtc::apple_music::is_source(source))
    }

    fn enumerate(source:&str,include_worker:bool)->Vec<IAudioSessionControl> {
        let Some(exe)=super::process_exe(source) else{return Vec::new();};
        let mut candidates=vec![exe.as_str()];
        if source.eq_ignore_ascii_case("kwmusic.exe"){candidates.push("KwService.exe");}
        if include_worker {candidates.push("AMPLibraryAgent.exe");}
        let pids=crate::smtc::player_process::pids_named_any(&candidates);
        if pids.is_empty(){return Vec::new();}
        unsafe {
            // 采样、控制各用自己的 COM 线程与枚举器，不跨线程传递音频接口。
            thread_local!{static ENUMERATOR:Option<IMMDeviceEnumerator>=unsafe{
                let _=CoInitializeEx(None,COINIT_MULTITHREADED);
                CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).ok()
            };}
            ENUMERATOR.with(|enumerator|{
                let mut matched=Vec::new();
                let Some(enumerator)=enumerator else{return matched;};
                // 应用可能被路由到非默认输出，遍历当前可用的播放设备。
                let Ok(devices)=enumerator.EnumAudioEndpoints(eRender,DEVICE_STATE_ACTIVE) else{return matched;};
                for d in 0..devices.GetCount().unwrap_or(0) {
                    let Ok(device)=devices.Item(d) else{continue;};
                    let Ok(manager)=device.Activate::<IAudioSessionManager2>(CLSCTX_ALL,None) else{continue;};
                    let Ok(sessions)=manager.GetSessionEnumerator() else{continue;};
                    for s in 0..sessions.GetCount().unwrap_or(0) {
                        let Ok(session)=sessions.GetSession(s) else{continue;};
                        let Ok(control)=session.cast::<IAudioSessionControl2>() else{continue;};
                        let Ok(pid)=control.GetProcessId() else{continue;};
                        if !pids.contains(&pid) || !(matches(pid,source)
                            || (include_worker && crate::smtc::player_process::apple_audio_worker(pid))){continue;}
                        if session.GetState().ok()==Some(AudioSessionStateExpired){continue;}
                        matched.push(session);
                    }
                }
                matched
            })
        }
    }
}

// A player may leave dormant sessions on a previous output. Only use
// those as a fallback while paused or if no live mixer can be read.
#[cfg(any(windows, test))]
fn mixer_state(values: impl Iterator<Item = (bool, u32, bool)>) -> Option<(u32, bool)> {
    values.reduce(|a, b| match a.0.cmp(&b.0) {
        std::cmp::Ordering::Greater => a,
        std::cmp::Ordering::Less => b,
        std::cmp::Ordering::Equal => (a.0, a.1.max(b.1), a.2 && b.2),
    }).map(|(_, value, mute)| (value, mute))
}

#[cfg(windows)]
pub fn read(source:&str)->Option<(u32,bool)> {
    mixer_state(platform::sessions(source).iter().filter_map(|(active, session)|unsafe {
        Some((*active,(session.GetMasterVolume().ok()?*100.0).round() as u32,session.GetMute().ok()?.as_bool()))
    }))
}

#[cfg(windows)]
pub fn set_volume(source:&str,percent:u32)->bool {
    let source=source.to_string();
    run(move|deadline|apply(&source,deadline,|session|unsafe {
        session.SetMasterVolume(percent.min(100) as f32/100.0,std::ptr::null()).is_ok()
            && Instant::now()<deadline && session.SetMute(false,std::ptr::null()).is_ok()
    }))
}

#[cfg(windows)]
pub fn set_mute(source:&str,muted:bool)->bool {
    let source=source.to_string();
    run(move|deadline|apply(&source,deadline,|session|unsafe{session.SetMute(muted,std::ptr::null()).is_ok()}))
}

#[cfg(windows)]
fn apply(source:&str,deadline:Instant,change:impl Fn(&windows::Win32::Media::Audio::ISimpleAudioVolume)->bool)->bool {
    let sessions=platform::sessions(source);
    let mut success=!sessions.is_empty();
    for (_, session) in &sessions{
        if Instant::now()>=deadline{return false;}
        success=change(session) && success;
    }
    success
}

#[cfg(not(windows))]
pub fn read(_source:&str)->Option<(u32,bool)>{None}
#[cfg(not(windows))]
pub fn set_volume(_source:&str,_percent:u32)->bool{false}
#[cfg(not(windows))]
pub fn set_mute(_source:&str,_muted:bool)->bool{false}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_volume_readback_ignores_an_old_output_when_a_player_is_active() {
        let active = (true, 37, true);
        let old = (false, 100, false);
        for readings in [[active, old], [old, active]] {
            assert_eq!(mixer_state(readings.into_iter()), Some((37, true)));
        }
        assert_eq!(mixer_state([old, (false, 21, true)].into_iter()), Some((100, false)));
        assert_eq!(mixer_state([active, (true, 51, false)].into_iter()), Some((51, false)));
        assert_eq!(mixer_state(std::iter::empty()), None);
    }

    #[test]
    fn player_names_require_an_exact_executable_or_packaged_identity(){
        for (source,exe) in [("QQMusic.exe","qqmusic.exe"),("Tencent.QQMusic","qqmusic.exe"),("kugou","kugou.exe"),("汽水音乐","sodamusic.exe"),
            ("com.soda.music","sodamusic.exe"),("SpotifyMusic","spotify.exe")]{assert_eq!(executable(source).as_deref(),Some(exe));}
        for source in ["","music","QQMusic.exe.bak",r"C:\QQMusic.exe","SpotifyAB.SpotifyMusic_123!Spotify"]{assert_eq!(executable(source),None);}
    }
    #[test]
    fn stuck_audio_driver_does_not_block_song_sampling(){
        let (release,wait)=mpsc::channel::<()>();let (entered,started)=mpsc::channel();
        assert!(submit(Box::new(move||{let _=entered.send(());let _=wait.recv_timeout(Duration::from_secs(10));})));
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut reader=Reader::default();let start=Instant::now();
        for i in 0..20 {assert_eq!(reader.poll(&format!("dynamic-island-stuck-{i}.exe")),None);}
        assert!(start.elapsed()<Duration::from_millis(200),"音量线程卡住时，采样线程不能跟着等待");
        drop(release);
    }

    #[test]
    fn expired_write_is_discarded_when_the_worker_resumes(){
        let (release,wait)=mpsc::channel::<()>();
        assert!(submit(Box::new(move||{let _=wait.recv_timeout(Duration::from_secs(10));})));
        let (ran,observed)=mpsc::channel();
        assert!(!run(move|_|{let _=ran.send(());true}));
        drop(release);
        assert_eq!(observed.recv_timeout(Duration::from_secs(3)),Err(mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn unknown_player_cannot_change_system_volume(){
        assert_eq!(read("dynamic-island-missing-player.exe"),None);
        assert!(!set_volume("dynamic-island-missing-player.exe",100));
        assert!(!set_mute("",true));
    }

    #[test]
    #[cfg(windows)]
    #[ignore="需要本机音频输出设备；创建无声会话验证 Windows 混音器读写"]
    fn live_windows_sessions_change_together_without_changing_master_volume(){
        use windows::Win32::{Media::Audio::{IAudioClient,IMMDeviceEnumerator,ISimpleAudioVolume,MMDeviceEnumerator,AUDCLNT_SHAREMODE_SHARED,eRender,eConsole},System::Com::{CoCreateInstance,CoCreateGuid,CoInitializeEx,CoTaskMemFree,CLSCTX_ALL,COINIT_MULTITHREADED}};
        unsafe {
            let _=CoInitializeEx(None,COINIT_MULTITHREADED);
            let enumerator:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).unwrap();
            let device=enumerator.GetDefaultAudioEndpoint(eRender,eConsole).unwrap();
            let create=||{
                let client:IAudioClient=device.Activate(CLSCTX_ALL,None).unwrap();
                let format=client.GetMixFormat().unwrap();let guid=CoCreateGuid().unwrap();
                let result=client.Initialize(AUDCLNT_SHAREMODE_SHARED,0,1_000_000,0,format,Some(&guid));
                CoTaskMemFree(Some(format as _));result.unwrap();
                let volume:ISimpleAudioVolume=client.GetService().unwrap();(client,volume)
            };
            let (_first,a)=create();let (_second,b)=create();
            let source=std::env::current_exe().unwrap().file_name().unwrap().to_str().unwrap().to_owned();
            a.SetMasterVolume(0.31,std::ptr::null()).unwrap();b.SetMasterVolume(0.52,std::ptr::null()).unwrap();
            let endpoint:windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume=device.Activate(CLSCTX_ALL,None).unwrap();
let master=|| (endpoint.GetMasterVolumeLevelScalar().unwrap(),endpoint.GetMute().unwrap().as_bool());
let before=master();
            assert_eq!(read(&source),Some((52,false)));
            assert!(set_volume(&source,27));
            assert_eq!(read(&source),Some((27,false)));
            assert!((a.GetMasterVolume().unwrap()-0.27).abs()<0.001);
            assert!((b.GetMasterVolume().unwrap()-0.27).abs()<0.001);
            assert!(set_mute(&source,true));assert!(a.GetMute().unwrap().as_bool() && b.GetMute().unwrap().as_bool());
            assert!(set_volume(&source,19));assert_eq!(read(&source),Some((19,false)));
            assert!(!set_volume("dynamic-island-missing-player.exe",100));assert_eq!(read(&source),Some((19,false)));
            assert!(set_volume(&source,999));assert_eq!(read(&source),Some((100,false)));
            assert_eq!(master(),before,"应用音量不能改变系统主音量或静音");
            println!("双会话音量、静音、解除静音、边界和系统音量隔离验证通过");
        }
    }
}
