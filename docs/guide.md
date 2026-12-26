# 使用说明 · Guide

[界面预览 · Gallery](screens.md)　[版本记录 · Releases](../CHANGELOG.md)　[本地构建 · Build](build.md)

| 操作 | 中文 | English |
| --- | --- | --- |
| 播放 · Play | 在 Apple Music、网易云音乐、QQ 音乐或 Spotify 开始播放。 | Start a song in Apple Music, NetEase Cloud Music, QQ Music or Spotify. |
| 顶部贴边 · Top edge | 右键打开设置，在「位置」选「顶部」，再到「外形」选「贴边」。 | Right-click the island to open Settings. Choose Position → Top, then Appearance → Notch. |
| 展开 · Expand | 鼠标移到灵动岛上即可展开。点封面保持展开，再点一次解除。点歌名回到播放器。 | Hover over the island to expand it. Click the artwork to keep it open or release it. Click the title to return to the music app. |
| 歌词 · Lyrics | 在「音乐与歌词」开启「岛上歌词」，收起时也能看当前一句。右键选择「开启多行歌词」，展开后可看上下句。 | Turn on Music & Lyrics → Capsule lyrics to see the current line while collapsed. Right-click and choose Enable multi-line lyrics to see adjacent lines when expanded. |
| 重听 · Replay | 点击歌词跳到这一句。多行模式下用滚轮浏览。 | Click a lyric to replay that line. Scroll through the song in multiline mode. |
| 全屏 · Full screen | 双击展开后的封面进入全屏，按 Esc 返回。 | Double-click the expanded cover to go full screen. Press Esc to return. |
| 游戏 · Games | 在「设置 → 通用」关闭「全屏时隐藏」，开启「游戏全屏防误触」。进入同屏游戏后保留歌词，暂停悬停展开。建议使用无边框全屏。 | In Settings → General, turn off **Hide in full screen** and turn on **Protect full-screen games** to see lyrics without opening the island on hover. Try borderless full screen for best results. |
| 移动 · Move | 右键选择「取消固定」，拖到桌面、屏幕边缘或任务栏。 | Right-click and choose Unlock. Drag the island to the desktop, a screen edge or the taskbar. |
| 识别 · Detection | 打开「设置 → 音乐与歌词」查看已识别的播放器，也可手动选择程序。 | See detected players in Settings → Music & Lyrics, or select an app manually. |
| 间奏 · Interludes | 歌词间隙显示当前播放器的声纹，可用性取决于音频输出设备。 | A live waveform appears between verses when the output device reports the player’s audio level. |
| 校准 · Timing | 在「设置 → 音乐与歌词」开启自动校准或微调时间偏移。 | Open Settings → Music & Lyrics for automatic sync or manual timing adjustments. |

## 本机数据 · Local data

设置、缓存和诊断记录保存在 `%APPDATA%\DynamicIsland`。首次升级会沿用可识别的旧音乐版偏好。已有新配置时不会覆盖，旧目录保留供回退。<br>
Settings, caches and diagnostics live in `%APPDATA%\DynamicIsland`. The first launch imports recognized music preferences only if the new profile has no settings. The old profile is left intact.

遇到「暂无歌词」时先点「重新查找」。如需排查，可在 Win + R 中输入 `%APPDATA%\DynamicIsland\diagnostics\lyrics.log`。日志可能包含歌名和歌手，分享前请只保留相关记录。<br>
Select Retry if lyrics are missing. To investigate, open `%APPDATA%\DynamicIsland\diagnostics\lyrics.log` from Win + R. Logs can contain track titles and artist names. Share only the relevant lines.

歌词和跳转功能取决于歌曲与播放器。查询歌词或封面时，应用可能向音乐服务发送歌名和歌手信息。设置和缓存保存在本机。

Lyrics and seeking depend on the track and player. Lyrics and cover searches may send track and artist names to music services. Settings and caches stay on your PC.

[Windows x64 安装包 · Installer](https://github.com/hankxu118/Dynamic-Island/releases/latest)　未签名，可核对 SHA-256。Unsigned, with a SHA-256 checksum.

[MIT](../LICENSE)　[第三方声明 · Third-party notices](../THIRD_PARTY_NOTICES.txt)
