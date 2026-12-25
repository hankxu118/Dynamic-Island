# 构建 · Build

Windows x64 · Stable Rust (MSVC) · Visual Studio C++ Build Tools · Windows SDK · PowerShell · NSIS 3

## 程序 · Application

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked --bin daozai --features music-island --target x86_64-pc-windows-msvc
```

`target\x86_64-pc-windows-msvc\release\daozai.exe` → `DynamicIsland.exe`

应用版本取自 `music-island.version`。The app reads its build version from `music-island.version`.

## 安装包 · Installer

```powershell
.\scripts\build-music-island.ps1 -MakeNsis "C:\Program Files (x86)\NSIS\makensis.exe"
```

脚本检查版本与运行库，在 `dist` 输出安装包并显示 SHA-256。

The script checks the version and runtime dependencies, builds the installer in `dist` and prints its SHA-256 hash.

## 测试 · Tests

```powershell
cargo test --release --locked --features music-island --target x86_64-pc-windows-msvc --lib --bin daozai --test lyrics_memory --test dx12_surface_memory -- --test-threads=1
```

请在有交互桌面的 Windows 上运行，图形测试需要 DirectX 12。

Run these tests in an interactive Windows session with DirectX 12 support.
