//! Windows resource and shared product version.
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Some(rc) = env::var_os("DYNAMIC_ISLAND_RC")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(rc);
    }
    let roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let rc = dir.join("x64").join("rc.exe");
            if rc.exists() {
                found.push(rc);
            }
        }
    }
    found.sort();
    found.pop()
}

fn main() {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=music-island.version");
    let raw = fs::read_to_string("music-island.version").expect("无法读取灵动岛版本号");
    let version = raw.trim();
    let parts: Vec<u16> = version
        .split('.')
        .map(|part| part.parse().expect("版本号应为三段数字"))
        .collect();
    assert_eq!(parts.len(), 3, "版本号格式应为 major.minor.patch");
    assert_eq!(version, format!("{}.{}.{}", parts[0], parts[1], parts[2]));
    assert_eq!(version, env!("CARGO_PKG_VERSION"), "Cargo manifest is out of sync with music-island.version");
    println!("cargo:rustc-env=DYNAMIC_ISLAND_BUILD_LABEL={version}");
    // Windows stores a fourth number in its binary version field. Keep visible strings at three.
    fs::write(
        out_dir.join("music-island-version.h"),
        format!(
            "#define MUSIC_VERSION_STR \"{version}\"\n#define MUSIC_VERSION_NUM {},{},{},0\n",
            parts[0], parts[1], parts[2]
        ),
    )
    .expect("无法写入灵动岛版本资源");
    let resource = "music-island.rc";
    println!("cargo:rerun-if-changed={resource}");
    println!("cargo:rerun-if-changed=assets/music-island.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DYNAMIC_ISLAND_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = out_dir.join("DynamicIsland.res");
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe 未找到，跳过图标资源");
        return;
    };
    let mut compile = Command::new(&rc);
    compile.arg("/nologo");
    compile.arg("/i").arg(&out_dir);
    let status = compile.arg("/fo").arg(&out).arg(resource).status();
    if !status.map(|s| s.success()).unwrap_or(false) {
        println!("cargo:warning=rc.exe 编译 music-island.rc 失败");
        return;
    }
    println!("cargo:rustc-link-arg={}", out.display());
}
