//! Apple Music has no native LRC cache. Return as soon as a verified synchronized
//! result arrives; do not let old HTTP responses block the next track's local hit.
use super::{FetchError, Lyrics, catalog, fetch_netease, outcome, romanized, trace};
use crate::resources::Lane;
use std::{cell::RefCell,sync::{Arc, Weak, mpsc},time::{Duration,Instant}};

type ResultSet = Result<Lyrics, FetchError>;
type Source = (&'static str, fn(&str,&str,f64)->ResultSet);
const PROVIDERS: [Source;3]=[
    ("LRCLIB",|t,a,d|catalog::primary("https://lrclib.net",t,a,d)),
    ("网易云",|t,a,d|fetch_netease("https://music.163.com",t,a,d)),
    ("QQ音乐",catalog::qq),
];
static WORKERS: [Lane;3]=[
    Lane::new("island-lrclib",2),Lane::new("island-netease",2),Lane::new("island-qq",2)
];
pub(super) const NO_LYRICS_TTL:Duration=Duration::from_secs(120);
const HEAD_START:Duration=Duration::from_millis(150);
const BUDGET:Duration=Duration::from_secs(5);
const TICK:Duration=Duration::from_millis(32);

// Every lyrics job and every provider uses a dedicated, short-lived thread.
// The UI owns the track token. The coordinator owns the in-flight source token.
thread_local!{
    static TRACK:RefCell<Option<Weak<()>>>=const{RefCell::new(None)};
    static ONLINE:RefCell<Option<(Weak<()>,Instant)>>=const{RefCell::new(None)};
}
pub(crate) fn watch_track(track:Weak<()>) { TRACK.with(|v|*v.borrow_mut()=Some(track)); }
pub(super) fn superseded()->bool {
    TRACK.with(|v|v.borrow().as_ref().is_some_and(|track|track.strong_count()==0))
}
fn stopped()->FetchError {FetchError::Unavailable("本次查词已结束或超时".into())}

/// A completed/cancelled lookup never starts the next HTTP request or retry.
pub(super) fn remaining()->Result<Option<Duration>,FetchError>{
    ONLINE.with(|v|match &*v.borrow(){
        None=>Ok(None),
        Some((owner,deadline))=>{
            let left=deadline.saturating_duration_since(Instant::now());
            if owner.strong_count()==0 || left.is_zero(){Err(stopped())}else{Ok(Some(left))}
        }
    })
}

pub(super) fn lookup(track:&str,artist:&str,duration:f64)->(ResultSet,bool){
    let budget=if catalog::bilingual(track,artist,duration){Duration::from_secs(9)}else{BUDGET};
    let until=Instant::now()+budget;
    // Dropping a feature credit or a version suffix can select another
    // recording of the same length. Preserve both on the Apple path.
    if !super::split_feature(track).1.is_empty() || catalog::versioned(track) {
        return race(track,artist,duration,until,PROVIDERS);
    }
    super::fetch_variants(track,artist,duration,|t,a,d|race(t,a,d,until,PROVIDERS))
}

fn race(track:&str,artist:&str,duration:f64,until:Instant,sources:[Source;3])->(ResultSet,bool){
    let start=Instant::now();
    let (tx,rx)=mpsc::channel();
    let owner=Arc::new(());
    let mut started=[false;3];
    let mut primary_done=false;
    let localize=catalog::bilingual(track,artist,duration);
    let mut finished=0;
    let mut plain=None;
    let mut transliterated=None;
    let mut line_timed=None;
    let mut grace=until;
    let mut failure=None;
    while finished<3 {
        if superseded(){return (Err(stopped()),true);}
        if line_timed.is_some() && Instant::now()>=grace {break;}
        if Instant::now()>=until {failure=Some(stopped());break;}
        for (slot,&(label,provider)) in sources.iter().enumerate(){
            if line_timed.is_some() || started[slot] || WORKERS[slot].active()>=2 {continue;}
            if slot>0 && started[0] && finished==0 && start.elapsed()<HEAD_START {continue;}
            // Leave the usual fast path alone when it already has the track.
            if slot==2 && localize && started[0] && !primary_done && start.elapsed()<Duration::from_millis(950){continue;}
            let Some(lease)=WORKERS[slot].acquire() else{continue;};
            let (t,a,token,deliver)=(track.to_owned(),artist.to_owned(),Arc::downgrade(&owner),tx.clone());
            started[slot]=true;
            if lease.spawn(move||{
                ONLINE.with(|v|*v.borrow_mut()=Some((token,until)));
                let result=remaining().and_then(|_|provider(&t,&a,duration));
                let _=deliver.send((slot,label,result,super::take_trace()));
            }).is_none(){
                failure=Some(stopped());finished+=1;
            }
        }
        if line_timed.is_some() && finished>=started.iter().filter(|s|**s).count(){break;}
        let Ok((slot,label,result,notes))=rx.recv_timeout(TICK.min(grace.saturating_duration_since(Instant::now()))) else {continue;};
        if superseded(){return (Err(stopped()),true);}
        finished+=1;
        primary_done |= slot==0;
        for note in notes {trace(||note);}
        trace(||format!("{label}:{} ({}ms)",outcome(&result),start.elapsed().as_millis()));
        match result {
            Ok(l) if l.synced && !romanized(track,&l)=>{
                if super::timing::timed(&l){return (Ok(l),failure.is_some());}
                // Only wait for providers already in flight. Never issue a
                // second request after success, or wait out a slow provider.
                if line_timed.is_none(){
                    grace=until.min(Instant::now()+Duration::from_millis(115));
                    line_timed=Some(l);
                }
            }
            Ok(l) if l.synced=>{transliterated.get_or_insert(l);}
            Ok(l)=>{plain.get_or_insert(l);}
            Err(FetchError::NotFound)=>{}
            Err(e)=>{failure.get_or_insert(e);}
        }
    }
    let incomplete=failure.is_some();
    (line_timed.or(transliterated).or(plain).ok_or_else(||failure.unwrap_or(FetchError::NotFound)),incomplete)
}
#[cfg(test)]
mod music_island_tests {
    use super::*;
    use super::super::{parse_lrc,from_plain,read_negative_for,write_negative,negative_path};
    fn slow(_: &str,_:&str,_:f64)->ResultSet {
        while remaining().is_ok() {std::thread::sleep(Duration::from_millis(10));}
        Err(stopped())
    }
    fn missing(_: &str,_:&str,_:f64)->ResultSet {Err(FetchError::NotFound)}
    fn good(_: &str,_:&str,_:f64)->ResultSet {Ok(parse_lrc("[00:01.00]first\n[00:02.00]next"))}
    fn unsynced(_: &str,_:&str,_:f64)->ResultSet {Ok(from_plain("first\nnext"))}
    fn offline(_: &str,_:&str,_:f64)->ResultSet {Err(stopped())}
    fn run(sources:[Source;3])->(ResultSet,bool) {
        race("track","artist",180.0,Instant::now()+Duration::from_secs(3),sources)
    }
    // Serialize deterministic fakes to avoid competing for production worker slots.
    static SERIAL:std::sync::Mutex<()>=std::sync::Mutex::new(());
    #[test] fn apple_multilingual_primary_success_skips_catalog(){
        use std::sync::atomic::{AtomicUsize,Ordering};
        static CALLS: AtomicUsize=AtomicUsize::new(0);
        fn markers(t:&str,a:&str,d:f64)->ResultSet{
            CALLS.fetch_add(1,Ordering::Relaxed);
            good(t,a,d)
        }
        fn delayed(t:&str,a:&str,d:f64)->ResultSet{
            std::thread::sleep(Duration::from_millis(245));
            good(t,a,d)
        }
        let _guard=SERIAL.lock().unwrap();
        let result=race("测试","Band & Singer",180.,Instant::now()+Duration::from_secs(2),
            [("text",delayed),("missing",missing),("credit",markers)]);
        assert!(result.0.unwrap().synced);
        assert_eq!(CALLS.load(Ordering::Relaxed),0);
        let _=super::super::take_trace();
    }
    #[test] fn slow_primary_does_not_block_synced_fallback(){
        let _guard=SERIAL.lock().unwrap();
        let begin=Instant::now();
        let (lyrics,_) = run([("slow",slow),("text",unsynced),("sync",good)]);
        assert!(lyrics.unwrap().synced);
        assert!(begin.elapsed()<Duration::from_millis(1500));
    }
    #[test] fn apple_prefers_word_marks_without_waiting_for_a_slow_provider(){
        let _guard=SERIAL.lock().unwrap();
        fn lines(t:&str,a:&str,d:f64)->ResultSet{
            std::thread::sleep(Duration::from_millis(195));good(t,a,d)
        }
        fn words(_: &str,_:&str,_:f64)->ResultSet{
            std::thread::sleep(Duration::from_millis(85));
            Ok(parse_lrc("[00:01]<00:01>甲<00:01.20>乙<00:02>\n[00:02]<00:02>甲<00:02.2>乙<00:02.6>"))
        }
        let start=Instant::now();
        let result=run([("lines",lines),("words",words),("stalled",slow)]).0.unwrap();
        assert!(super::super::timing::timed(&result));
        assert!(start.elapsed()<Duration::from_secs(1));
    }
    #[test] fn missing_is_distinct_from_an_incomplete_search(){
        let _guard=SERIAL.lock().unwrap();
        let (r,incomplete)=run([("missing",missing);3]);
        assert!(matches!(r,Err(FetchError::NotFound)) && !incomplete);
        let (r,incomplete)=run([("offline",offline),("missing",missing),("text",unsynced)]);
        assert!(!r.unwrap().synced && incomplete);
        let (r,incomplete)=run([("text",unsynced),("sync",good),("missing",missing)]);
        assert!(r.unwrap().synced && !incomplete);
    }
    #[test] fn replaced_track_releases_coordinator_and_stops_retries(){
        let _guard=SERIAL.lock().unwrap();
        let owner=Arc::new(());
        let weak=Arc::downgrade(&owner);
        let (ready,wait)=mpsc::channel();
        let job=std::thread::spawn(move||{
            watch_track(weak);
            ready.send(()).unwrap();
            run([("slow",slow);3])
        });
        wait.recv().unwrap();
        std::thread::sleep(Duration::from_millis(70));
        let start=Instant::now();
        drop(owner);
        let (r,incomplete)=job.join().unwrap();
        assert!(matches!(r,Err(FetchError::Unavailable(_))) && incomplete);
        assert!(start.elapsed()<Duration::from_secs(1));
        while WORKERS.iter().any(|w|w.active()>0) && start.elapsed()<Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(WORKERS.iter().all(|w| w.active()==0));
    }
    #[test] fn stale_miss_expires_for_apple_only(){
        let p=std::env::temp_dir().join(format!("island-lyric-test-{}-{}.lrc",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        write_negative(&p,None);
        assert!(matches!(read_negative_for(&p,NO_LYRICS_TTL),Some(Err(FetchError::NotFound))));
        let f=std::fs::OpenOptions::new().write(true).open(negative_path(&p)).unwrap();
        f.set_modified(std::time::SystemTime::now()-Duration::from_secs(180)).unwrap();
        drop(f);
        let apple=read_negative_for(&p,NO_LYRICS_TTL);
        let ordinary=super::super::read_negative(&p);
        std::fs::remove_file(negative_path(&p)).unwrap();
        assert!(apple.is_none() && matches!(ordinary,Some(Err(FetchError::NotFound))));
    }
}
