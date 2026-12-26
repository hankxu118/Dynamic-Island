<h1 align="center">Dynamic Island</h1>

<p align="center">
  Windows 桌面顶部的音乐灵动岛，悬停即展开。<br>
  Music and synced lyrics at the top of your Windows desktop. Hover to expand.
</p>

<p align="center">
  <a href="docs/screens.md">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/expanded.png">
      <img src="docs/images/top-island.webp" width="720" alt="灵动岛在屏幕顶部收起和展开，显示同步歌词与播放控制 · The island expands from the top edge to show synced lyrics and playback controls">
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/hankxu118/Dynamic-Island/releases/latest"><strong>下载 · Download for Windows x64</strong></a><br>
  <a href="docs/screens.md">预览 · Gallery</a>
  &nbsp; · &nbsp; <a href="docs/guide.md">使用说明 · Guide</a>
</p>

## 点句重听 · Click to replay

收起时看当前一句。右键选择「开启多行歌词」，展开后用滚轮往回找，点哪句就从哪句开始听。<br>
See the current line at a glance. Right-click to enable multi-line lyrics, then scroll back and click any line to replay it.

单击封面保持展开，双击进入全屏。按 Esc 返回。<br>
Click the artwork to keep the island open. Double-click for full screen. Press Esc to return.

<p align="center">
  <img src="docs/images/fullscreen-landscape.png" width="720" alt="全屏播放，左侧封面与控制，右侧滚动歌词 · Full-screen player with scrolling lyrics">
</p>

## 间奏声纹 · Live waveform

间奏时，声纹随音乐强弱起伏。下一句开始，歌词自动接上。暂停后，收起的灵动岛只显示时间。<br>
The waveform follows the music between lines. Pause playback and the compact island becomes a clock.

<p align="center">
  <img src="docs/images/interlude.png" width="538" alt="间奏时显示当前播放器的声纹 · Live waveform during an instrumental break">
</p>

## 自由停靠 · Docking

右键「取消固定」后可自由拖动，慢慢靠近屏幕四边即可吸附。断开外接屏后，灵动岛自动移回可用屏幕。<br>
Choose Unlock to drag freely. Slow down near any edge to dock. Unplug a monitor and the island moves to another screen.

放在任务栏时，胶囊留在原位。拖动上方卡片的边角，就能单独调整卡片大小。<br>
In the taskbar, the island stays put while you drag a corner to resize the player above it.

<p align="center">
  <img src="docs/images/taskbar-dual.png" width="538" alt="任务栏胶囊与独立歌词卡片 · Taskbar island with a separate lyrics card">
</p>

## 播放器兼容性 · Music apps

自动识别 Apple Music、Spotify、网易云音乐、QQ 音乐、酷狗音乐、酷我音乐、汽水音乐和波点音乐。<br>
Auto-detection covers Apple Music, Spotify, NetEase Cloud Music, QQ Music, KuGou, Kuwo Music, Soda Music and BoDian Music.

播放器支持时，可以直接切换随机或循环播放。网易云音乐的当前队列可用时，也可以在岛上选歌。<br>
Switch shuffle and repeat on supported players. Pick a song from the island when the current NetEase queue is available.

点句重听需要播放器支持跳转。逐字高亮保留原有节奏和停顿，仅有整句时间时按文字长度估算。<br>
Replay requires seeking support. Highlighting follows word timings, or estimates progress from line timings and text width.

## 常见问题 · FAQ

**找不到播放器？ · Missing a player?**<br>
右键打开「设置 → 音乐与歌词」，选择「添加应用」。网页播放需要开启「浏览器音乐」。<br>
Right-click the island and open Settings → Music & Lyrics → Add App. For web players, turn on Browser music.

**网易云能识别歌曲，却没有歌词？ · NetEase shows the song without lyrics?**<br>
点「重新查找」。如果播放器没给出歌曲 ID，灵动岛会尝试用歌名、歌手和时长在本机播放队列里找唯一匹配。一起听时，两台电脑各自查词。<br>
Select Retry. If the song ID is missing, the island looks for a unique title, artist and duration match in the local queue. Each listener looks up lyrics independently.

**歌词慢了半拍？ · Lyrics out of sync?**<br>
在「音乐与歌词」开启「自动校准歌词」。仍有偏差时，歌词慢了调大「时间偏移」，快了调小。<br>
Enable Auto-sync lyrics in Music & Lyrics. Increase the timing offset if lyrics lag, or decrease it if they appear too early.

**游戏全屏时怎么看歌词？ · Can I keep lyrics visible in games?**<br>
在「设置 → 通用」关闭「全屏时隐藏」，保留「游戏全屏防误触」。这样能看到歌词，鼠标经过时也不会自动展开。如果独占全屏下仍看不到，请试试游戏的无边框全屏模式。<br>
In Settings → General, turn off **Hide in full screen** and leave **Protect full-screen games** on. Lyrics stay visible without expanding on hover. If exclusive full screen covers the island, try borderless full screen.

**AirPlay 下没有声纹？ · No waveform on AirPlay?**<br>
如果 Windows 持续读不到播放器的音频电平，声纹会收起，给歌词留出空间。信号恢复后，声纹会自动回来。<br>
The waveform hides when Windows stops reporting audio levels and returns with the signal.

## 资源与隐私 · Resources & privacy

灵动岛使用 Rust 开发，静止显示时钟时会降低刷新频率。设置和缓存保存在本机。查找歌词或封面时，可能向音乐服务发送歌名、歌手等曲目信息。<br>
Built in Rust, the island redraws less often in clock mode. Settings and caches stay on your PC. Lyrics and artwork searches may send track details such as title and artist to music services.

<p align="center">
  <sub><a href="https://github.com/Renly1994/xiaotang-daozai">岛仔 v0.6.80</a> · <a href="https://github.com/Yourkaikai/Melos">Melos v2.0.20</a></sub>
</p>
