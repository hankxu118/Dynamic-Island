//! 把岛仔图标作为 RT_GROUP_ICON #1 编进 exe，供 LoadImageW(hInst, 1, ...) 取用。
//! 不引入额外依赖：直接调用 Windows SDK 的 rc.exe，把 .res 交给链接器。

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Some(rc) = env::var_os("DAOZAI_RC").map(PathBuf::from).filter(|path| path.is_file()) {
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
    let music = env::var_os("CARGO_FEATURE_MUSIC_ISLAND").is_some();
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if music {
        println!("cargo:rerun-if-changed=music-island.version");
        let raw = fs::read_to_string("music-island.version").expect("无法读取灵动岛版本号");
        let version = raw.trim();
        let parts: Vec<u16> = version.split('.').map(|part| part.parse().expect("版本号应为三段数字")).collect();
        assert_eq!(parts.len(), 3, "版本号格式应为 major.minor.patch");
        assert_eq!(version, format!("{}.{}.{}", parts[0], parts[1], parts[2]));
        println!("cargo:rustc-env=DAOZAI_BUILD_LABEL={version}");
        // Windows stores a fourth number in its binary version field. Keep visible strings at three.
        fs::write(out_dir.join("music-island-version.h"), format!(
            "#define MUSIC_VERSION_STR \"{version}\"\n#define MUSIC_VERSION_NUM {},{},{},0\n",
            parts[0], parts[1], parts[2]
        )).expect("无法写入灵动岛版本资源");
    }
    let resource = if music { "music-island.rc" } else { "app.rc" };
    println!("cargo:rerun-if-changed={resource}");
    println!("cargo:rerun-if-changed=assets/music-island.ico");
    println!("cargo:rerun-if-changed=assets/daozai.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DAOZAI_BUNDLED_CPU_PROBE");
    println!("cargo:rerun-if-env-changed=DAOZAI_RC");
    println!("cargo:rustc-check-cfg=cfg(daozai_bundled_cpu_probe)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var_os("CARGO_FEATURE_SDK_JS").is_some() {
        println!("cargo:rerun-if-changed=vendor/xiaotang-xmas");
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", "vendor/xiaotang-xmas/build.ps1", "-OutputPath"])
            .arg(out_dir.join("daozai-christmas-desktop.exe"))
            .status()
            .expect("无法启动圣诞桌面组件构建");
        assert!(status.success(), "圣诞桌面组件构建失败");
    }
    if let Some(path) = env::var_os("DAOZAI_BUNDLED_CPU_PROBE") {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        fs::copy(path, out_dir.join("CpuTemperatureProbe.exe")).expect("无法内置 CPU 采集器");
        println!("cargo:rustc-cfg=daozai_bundled_cpu_probe");
    }
    let out = out_dir.join("daozai.res");
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe 未找到，跳过图标资源");
        return;
    };
    let mut compile = Command::new(&rc);
    compile.arg("/nologo");
    if music {
        compile.arg("/i").arg(&out_dir);
    }
    let status = compile
        .arg("/fo")
        .arg(&out)
        .arg(resource)
        .status();
    if !status.map(|s| s.success()).unwrap_or(false) {
        println!("cargo:warning=rc.exe 编译 app.rc 失败");
        return;
    }
    println!("cargo:rustc-link-arg={}", out.display());
}
