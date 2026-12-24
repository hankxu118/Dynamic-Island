# 从源码构建

使用 Windows x64、Rust stable MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。生成安装包时还需要 NSIS 3 和 PowerShell。先在 PowerShell 中切换到仓库根目录。

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked --bin daozai --features music-island --target x86_64-pc-windows-msvc
```

沿用上游的内部 Cargo 目标名。生成的程序位于 `target\x86_64-pc-windows-msvc\release\daozai.exe`。用户界面使用 Dynamic Island，安装程序会将主程序命名为 `DynamicIsland.exe`。应用版本只从仓库根目录的 `music-island.version` 读取。

## 安装包

```powershell
.\scripts\build-music-island.ps1 -MakeNsis "C:\Program Files (x86)\NSIS\makensis.exe"
```

脚本构建程序并检查其版本、运行库和校验值，安装包输出到 `dist` 目录。脚本不会替你安装。

## 音乐版测试

```powershell
cargo test --locked --lib --features music-island -- music_island expanding_raises_the_island_without_activating_it top_bar_mode_restores_z_order meeting_toolbar_keeps_clicks --test-threads=1
cargo test --locked --bin daozai --features music-island -- --test-threads=1
```

部分测试会创建屏幕外的 Windows 窗口，请在有交互桌面的系统上运行。测试中的封面和歌词为示例数据。仓库保留部分上游功能的测试，其中有些依赖完整的上游设置页，在纯音乐版中不适用。
