//! 播放器进程身份核实：只用“查询有限信息”权限确认进程名，
//! 确认是目标播放器后，调用方才申请内存读取权限，避免接触其他软件。
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot,Process32FirstW,Process32NextW,PROCESSENTRY32W,TH32CS_SNAPPROCESS},
        Threading::{OpenProcess,QueryFullProcessImageNameW,PROCESS_NAME_WIN32,PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

fn exe_name(path:&str)->&str {path.rsplit(['\\','/']).next().unwrap_or(path)}

/// 从进程快照按可执行文件名筛选进程号；快照不需要打开任何进程。
pub fn pids_named(exe:&str)->Vec<u32> {
    pids_named_any(&[exe])
}

/// Compare just the process-list basename before opening any player process.
pub(crate) fn pids_named_any(names:&[&str])->Vec<u32> {
    if names.is_empty(){return Vec::new();}
    let mut pids=Vec::new();
    unsafe {
        let Ok(snapshot)=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0) else {return pids};
        let mut entry=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
        let mut ok=Process32FirstW(snapshot,&mut entry).is_ok();
        while ok {
            let len=entry.szExeFile.iter().position(|&c|c==0).unwrap_or(entry.szExeFile.len());
            if names.iter().any(|name| {
                if name.is_ascii() {
                    len==name.len() && entry.szExeFile[..len].iter().zip(name.bytes())
                        .all(|(&wc,c)|wc<128 && (wc as u8).eq_ignore_ascii_case(&c))
                } else {
                    name.encode_utf16().eq(entry.szExeFile[..len].iter().copied())
                }
            }){pids.push(entry.th32ProcessID);}
            ok=Process32NextW(snapshot,&mut entry).is_ok();
        }
        let _=CloseHandle(snapshot);
    }
    pids
}

/// 仅以有限查询权限核对进程映像名（进程号可能被复用，每次使用前都要核对）。
pub fn image_is(pid:u32,exe:&str)->bool {
    image_path(pid).is_some_and(|path|exe_name(&path).eq_ignore_ascii_case(exe))
}

/// 商店应用用完整的包与应用标识核对，不能只凭进程名。
pub fn app_id_is(pid:u32,source:&str)->bool {
    use windows::{core::PWSTR,Win32::Storage::Packaging::Appx::GetApplicationUserModelId};
    if pid==0 || !source.contains('!'){return false;}
    unsafe {
        let Ok(process)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid) else{return false;};
        let mut id=[0u16;512];let mut length=id.len() as u32;
        let result=GetApplicationUserModelId(process,&mut length,PWSTR(id.as_mut_ptr()));
        let _=CloseHandle(process);
        result.is_ok() && length>0 && (length as usize)<=id.len()
            && String::from_utf16_lossy(&id[..length as usize-1]).eq_ignore_ascii_case(source)
    }
}

/// The Store player and its media worker have different app identifiers.
/// Check both the package family and the image on the same process handle.
pub fn apple_audio_worker(pid:u32)->bool {
    use windows::{core::PWSTR,Win32::Storage::Packaging::Appx::GetPackageFamilyName};
    if pid==0 {return false;}
    unsafe {
        let Ok(process)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid) else{return false;};
        let mut family=[0u16;128];
        let mut len=family.len() as u32;
        let mut path=[0u16;1024];
        let mut n=path.len() as u32;
        let ok=GetPackageFamilyName(process,&mut len,PWSTR(family.as_mut_ptr())).is_ok()
            && (2..=family.len()).contains(&(len as usize))
            && QueryFullProcessImageNameW(process,PROCESS_NAME_WIN32,PWSTR(path.as_mut_ptr()),&mut n).is_ok()
            && n as usize<=path.len();
        let _=CloseHandle(process);
        ok && apple_worker_identity(&String::from_utf16_lossy(&family[..len as usize-1]),
            &String::from_utf16_lossy(&path[..n as usize]))
    }
}

fn apple_worker_identity(family:&str,path:&str)->bool {
    let expected=super::apple_music::APP_ID.split_once('!').unwrap().0;
    family.eq_ignore_ascii_case(expected) && exe_name(path).eq_ignore_ascii_case("AMPLibraryAgent.exe")
}

#[test]
fn apple_meter_never_accepts_an_unrelated_helper_or_player(){
    let family="AppleInc.AppleMusicWin_nzyj5cx40ttqa";
    assert!(apple_worker_identity(family,r"D:\WindowsApps\package\AMPLibraryAgent.EXE"));
    assert!(!apple_worker_identity("Other.App_nzyj5cx40ttqa","AMPLibraryAgent.exe"));
    assert!(!apple_worker_identity(family,"AnotherAgent.exe"));
    assert!(!apple_worker_identity(family,"AMPLibraryAgent.exe.bak"));
    assert!(!apple_audio_worker(std::process::id()));
}

/// 用“查询有限信息”权限读取进程的可执行文件路径；只用于核对身份和读取版本号。
pub fn image_path(pid:u32)->Option<String> {
    if pid==0 {return None;}
    unsafe {
        let process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid).ok()?;
        let mut path=[0u16;1024];let mut length=path.len() as u32;
        let result=QueryFullProcessImageNameW(process,PROCESS_NAME_WIN32,windows::core::PWSTR(path.as_mut_ptr()),&mut length);
        let _=CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&path[..length as usize]))
    }
}

#[test]
fn exe_name_takes_file_part(){
    assert_eq!(exe_name(r"C:\Program Files\KuGou\KuGou.exe"),"KuGou.exe");
    assert_eq!(exe_name("cloudmusic.exe"),"cloudmusic.exe");
}

#[test]
fn snapshot_finds_own_process(){
    let me=std::env::current_exe().unwrap();
    let exe=me.file_name().unwrap().to_str().unwrap();
    let pid=std::process::id();
    assert!(pids_named(exe).contains(&pid));
    assert!(image_is(pid,exe));
    assert!(!image_is(pid,"KuGou.exe"));
}
