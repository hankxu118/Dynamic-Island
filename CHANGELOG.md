# 版本记录 · Releases

## [2.4.7](https://github.com/hankxu118/Dynamic-Island/releases/tag/v2.4.7) · Windows x64

- 修复关闭「全屏时隐藏」后，开启「游戏全屏防误触」仍会让歌词消失的问题。防误触只暂停悬停展开，退出游戏全屏后自动恢复。
- 进入游戏或切换显示模式后，灵动岛会检查同一屏幕上的遮挡。需要时恢复显示，焦点仍留在游戏中。

- Lyrics now stay visible when **Hide in full screen** is off and **Protect full-screen games** is on. Hover expansion resumes when you leave full screen.
- When you enter a game or switch display modes, the island checks for overlap on the same monitor and tries to restore its position above the game without taking focus.

## [2.4.6](https://github.com/hankxu118/Dynamic-Island/releases/tag/v2.4.6) · Windows x64

- 设置和诊断日志使用独立的 Dynamic Island 目录，首次升级会沿用旧音乐版偏好。
- 网易云音乐缺少歌曲 ID 时，按歌名、歌手和时长在本机队列中查找唯一匹配，减少能看到封面却没有歌词的情况。
- 支持在岛上查看可用的网易云播放队列。播放器允许时，可以切换随机和循环模式。改进音量反馈和歌词计时。

- Settings and diagnostics now have their own Dynamic Island folder. Existing music preferences carry over on first launch.
- When NetEase omits the track ID, the island looks for one matching title, artist and duration in the local queue before searching for lyrics.
- Browse an available NetEase queue and switch shuffle or repeat on supported players. Improved volume feedback and lyric timing.

## [2.4.5](https://github.com/hankxu118/Dynamic-Island/releases/tag/v2.4.5) · Windows x64

- 播放器唤回、进度跳转和酷狗曲目信息补全都先核实窗口归属，只读取匹配的播放器窗口。
- Dynamic Island verifies which app owns a window before switching to a player, seeking or looking up track details in KuGou.

## [2.4.4](https://github.com/hankxu118/Dynamic-Island/releases/tag/v2.4.4) · Windows x64

- 自动识别常用音乐播放器，也可以手动添加。
- 歌词逐字高亮，支持时间校准和点击重听。间奏时，声纹跟随播放器的音量起伏。
- 放在任务栏、贴边或自由悬浮。双击展开的封面进入全屏。

- Discover music apps automatically or add a player yourself.
- Follow word-by-word lyrics, fine-tune the timing and click a line to replay it. A live waveform fills the gaps between verses.
- Keep the player in the taskbar, dock it to an edge or float it on your desktop. Double-click the expanded cover for full screen.

## [2.2.6](https://github.com/hankxu118/Dynamic-Island/releases/tag/v2.2.6) · Windows x64

同步歌词、播放控制和暂停时钟。支持单行、多行及两种胶囊外形。

Synced lyrics, playback controls and a clock when paused. Choose one or more lines and two capsule shapes.
