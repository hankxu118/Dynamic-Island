//! Local Apple Music artwork. Only bounded, ordinary JPEGs in the two artwork
//! directories. No playback data, library database, persistent index, or writes.
use super::{apple_music, artwork_quality::{self as quality,Fingerprint}, NowPlaying};
use eframe::egui::ColorImage;
use std::{collections::VecDeque,fs,io::Read,os::windows::fs::MetadataExt,path::PathBuf,
    sync::{Arc,Mutex,mpsc},thread::JoinHandle,time::{Duration,Instant,SystemTime}};

type Found=Option<Arc<ColorImage>>;
const MAX_BYTES:u64=2*1024*1024;
const LIMIT:usize=128;

#[derive(PartialEq,Eq,Clone)]
struct Entry{file:PathBuf,size:u64,modified:SystemTime}
fn ordinary(metadata:&fs::Metadata)->bool {
    metadata.file_attributes() & 0x400 == 0 // FILE_ATTRIBUTE_REPARSE_POINT
}

fn candidates()->Vec<Entry>{
    let Some(local)=std::env::var_os("LOCALAPPDATA") else {return vec![];};
    let mut files=Vec::new();
    for group in ["Store_1","Radio_2"] {
        let mut folder=PathBuf::from(&local);
        if !["Packages","AppleInc.AppleMusicWin_nzyj5cx40ttqa","LocalCache","Local","Apple",
            "AMPLibraryAgent",group,"artwork"].iter().all(|part|{
                folder.push(part);
                fs::symlink_metadata(&folder).is_ok_and(|md|md.is_dir() && ordinary(&md))
            }) {continue;}
        let Ok(entries)=fs::read_dir(folder) else{continue;};
        for item in entries.take(1024).flatten(){
            let file=item.path();
            if !file.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("jpeg")){continue;}
            let Ok(md)=item.metadata() else {continue;};
            if !md.is_file() || !ordinary(&md) || !(512..=MAX_BYTES).contains(&md.len()){continue;}
            let Ok(modified)=md.modified() else {continue;};
            files.push(Entry{file,size:md.len(),modified});
        }
    }
    // Recency only orders work. It is never proof of identity.
    files.sort_unstable_by_key(|e|std::cmp::Reverse(e.modified));
    files.truncate(LIMIT);
    files
}

fn read_jpeg(entry:&Entry)->Option<Vec<u8>>{
    let md=fs::symlink_metadata(&entry.file).ok()?;
    if !ordinary(&md) || !md.is_file() || md.len()!=entry.size || entry.size>MAX_BYTES
        || md.modified().ok()?!=entry.modified {return None;}
    let mut bytes=Vec::with_capacity(entry.size as usize);
    fs::File::open(&entry.file).ok()?.take(MAX_BYTES+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64!=entry.size || !bytes.starts_with(&[0xff,0xd8,0xff]){return None;}
    let (w,h)=image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg)
        .into_dimensions().ok()?;
    if !(384..=1600).contains(&w) || w.abs_diff(h)>w/12{return None;}
    Some(bytes)
}

#[derive(Default)]
struct Index(VecDeque<(Entry,Option<Fingerprint>)>);
impl Index{
    fn find(&mut self,source:&ColorImage,files:Vec<Entry>)->Found{
        let target=quality::fingerprint(source)?;
        let mut remaining=16;
        for entry in files {
            let known=self.0.iter().find(|(key,_)|key==&entry);
            if let Some((_,signature))=known {
                if !signature.as_ref().is_some_and(|s|quality::same_layout(&target,s)){continue;}
            }else{
                if remaining==0{continue;}
                remaining-=1;
            }
            let Some(bytes)=read_jpeg(&entry) else {continue;};
            let Some(image)=super::decode_artwork(&bytes) else {continue;};
            let signature=quality::fingerprint(&image);
            if known.is_none(){
                if self.0.len()>=LIMIT {self.0.pop_front();}
                self.0.push_back((entry,signature));
            }
            if quality::edge(&image)>=384 && quality::edge(&image)*2>=quality::edge(source)*3
                && signature.as_ref().is_some_and(|s|quality::same_layout(&target,s)) {
                return Some(Arc::new(image));
            }
        }
        None
    }
}

#[derive(Default)]
pub(super) struct LocalArtwork {
    index:Arc<Mutex<Index>>,
    source:Found,
    image:Found,
    rx:Option<mpsc::Receiver<Found>>,
    worker:Option<JoinHandle<()>>,
    since:Option<Instant>,
    attempts:u8,
}
impl LocalArtwork {
    pub(super) fn fill(&mut self,np:&NowPlaying,now:Instant)->Found{
        let original=np.artwork.as_ref().filter(|art|apple_music::is_source(&np.source) &&
            np.is_music() && quality::edge(art)<384);
        if !self.source.as_ref().zip(original).is_some_and(|(a,b)|Arc::ptr_eq(a,b)){
            if original.is_none() && self.source.is_none(){return None;}
            self.source=original.cloned();
            self.rx=None;
            self.image=None;
            self.since=Some(now);
            self.attempts=0;
        }
        let thumb=original?;
        if let Some(rx)=self.rx.as_ref(){
            match rx.try_recv() {
                Ok(result)=>{self.rx=None; self.image=result;}
                Err(mpsc::TryRecvError::Disconnected)=>self.rx=None,
                Err(mpsc::TryRecvError::Empty)=>return None,
            }
        }
        if self.image.is_some(){return self.image.clone();}
        let age=now.saturating_duration_since(self.since?);
        let due=match self.attempts{0=>Duration::from_millis(200),1=>Duration::from_secs(4),_=>return None};
        if age<due || self.worker.as_ref().is_some_and(|job|!job.is_finished()){return None;}
        if !quality::upgradeable(thumb){self.attempts=2;return None;}
        let source=thumb.clone();
        let index=self.index.clone();
        let (send,recv)=mpsc::channel();
        if let Some(job)=crate::resources::COVER.spawn(move||{
            let result=index.lock().ok().and_then(|mut idx|idx.find(&source,candidates()));
            let _=send.send(result);
        }){
            self.worker=Some(job);
            self.rx=Some(recv);
            self.attempts+=1;
        }
        None
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::smtc::MediaKind;

    fn make_jpeg(dir:&std::path::Path,name:&str,reversed:bool)->Entry{
        let path=dir.join(name);
        let image=image::RgbImage::from_fn(400,400,|x,_|{
            let c=if (x<200)^reversed{255}else{0};image::Rgb([c,c,c])
        });
        image.save(&path).unwrap();
        let meta=fs::metadata(&path).unwrap();
        Entry{file:path,size:meta.len(),modified:meta.modified().unwrap()}
    }

    #[test]
    fn artwork_local_proves_identity_instead_of_trusting_the_newest_jpeg(){
        let folder=std::env::temp_dir().join(format!("island-test-{}-cover",std::process::id()));
        fs::create_dir(&folder).unwrap();
        let old=make_jpeg(&folder,"old.jpeg",false);
        let recent=make_jpeg(&folder,"recent.jpeg",true);
        let mut index=Index::default();
        let small=quality::fixture(96,false);
        let found=index.find(&small,vec![recent.clone(),old.clone()]).unwrap();
        assert_eq!(found.size,[400,400]);
        assert_eq!(index.0.len(),2);
        assert!(index.find(&small,vec![recent.clone()]).is_none());
        let sharp=quality::fixture(330,false);
        assert!(index.find(&sharp,vec![old.clone()]).is_none());
        let mut oversized=old.clone();oversized.size=MAX_BYTES+1;
        assert!(read_jpeg(&oversized).is_none());
        fs::remove_file(&old.file).unwrap();
        assert!(index.find(&small,vec![old]).is_none());
        fs::remove_file(recent.file).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn artwork_local_switches_invalidate_queued_results(){
        let now=Instant::now();
        let mut state=LocalArtwork::default();
        let mut media=NowPlaying{source:"AppleMusic.exe".into(),playback_type:MediaKind::Music,
            title:"First".into(),artist:"Test".into(),artwork:Some(Arc::new(quality::fixture(96,false))),..Default::default()};
        assert!(state.fill(&media,now).is_none());
        let (send,recv)=mpsc::channel();state.rx=Some(recv);
        send.send(Some(Arc::new(quality::fixture(400,false)))).unwrap();
        media.title="Second".into();
        media.artwork=Some(Arc::new(quality::fixture(96,true)));
        assert!(state.fill(&media,now).is_none() && state.rx.is_none());
        for p in ["QQMusic.exe","cloudmusic.exe","Spotify.exe"]{
            media.source=p.into();
            assert!(state.fill(&media,now).is_none() && state.source.is_none());
        }
    }

    #[test]
    #[ignore="只读本机 Apple Music 封面，用缩小的同图核对，不输出图片或目录"]
    fn live_local_artwork_same_image(){
        let mut index=Index::default();
        let mut tested=0;
        let mut matched=0;
        for entry in candidates(){
            let Some(bytes)=read_jpeg(&entry) else{continue;};
            let full=image::load_from_memory(&bytes).unwrap();
            let small=full.resize_exact(108,108,image::imageops::FilterType::Triangle).into_rgba8();
            let ref_image=ColorImage::from_rgba_unmultiplied([108,108],small.as_raw());
            if !quality::upgradeable(&ref_image){continue;}
            tested+=1;
            if let Some(large)=index.find(&ref_image,vec![entry]){
                assert!(quality::edge(&large)>=384);
                matched+=1;
            }
            if tested==5{break;}
        }
        eprintln!("sampled={tested}, same-art={matched}");
        assert!(tested>0 && matched==tested);
    }
}
