#![cfg_attr(windows, windows_subsystem = "windows")]
//! Windows 外壳：无边框透明窗口 + 托盘 + 系统数据，界面全部交给 `dynamic_island::app::App`。

use dynamic_island::app::{self, App, Cmd, Env, Options};
use dynamic_island::poll_clock::PollClock;
use dynamic_island::smtc;
use eframe::egui::{self, Color32, Pos2};
use std::time::{Duration, Instant};

mod diagnostics;
#[cfg(windows)]
mod display_recovery;
mod graphics;

// Some games switch display modes on the same HWND. Recheck once after the
// mode settles, using the existing placement tick instead of polling z-order.
#[cfg(windows)]
#[derive(Default)]
struct FullscreenOrder {
    monitor: Option<dynamic_island::display_layout::Bounds>,
    pending: bool,
}

#[cfg(windows)]
impl FullscreenOrder {
    fn needs_check(
        &mut self,
        monitor: Option<dynamic_island::display_layout::Bounds>,
        changed: bool,
        placement_tick: bool,
    ) -> bool {
        if changed || self.monitor != monitor {
            self.monitor = monitor;
            self.pending = monitor.is_some();
            return true;
        }
        placement_tick && std::mem::take(&mut self.pending)
    }
}

struct Shell {
    app: App,
    #[cfg(windows)]
    cursor_wake: Option<dynamic_island::follow_display::CursorWake>,
    t0: Instant,
    interaction_interval: Duration,
    #[cfg(windows)]
    frame_at: Instant,
    #[cfg(windows)]
    had_interactive_capture: bool,
    #[cfg(windows)]
    readback_at: Option<Instant>,
    #[cfg(windows)]
    was_interactive_transition: bool,
    #[cfg(windows)]
    layered_capture_bounds: egui::Rect,
    media: smtc::Shared,
    seek_rx: Option<(&'static str, smtc::NowPlaying, std::sync::mpsc::Receiver<bool>)>,
    media_control: Option<smtc::ControlWorker>,
    _resource_monitor: Option<dynamic_island::resources::Monitor>,
    resource_at: PollClock,
    guard_notified: bool,
    #[cfg(windows)]
    renderer_watch: RendererWatch,
    media_enabled: smtc::Poller,
    media_fast_until: Option<Instant>,
    placed: bool,
    placement_at: PollClock,
    placement_scale: f32,
    #[cfg(windows)]
    placed_bounds: Option<dynamic_island::display_layout::Bounds>,
    #[cfg(windows)]
    horizontal_width: f32,
    placement_key: (String, i32, dynamic_island::model::Dock, bool, (i32, i32)),
    #[cfg(windows)]
    taskbar_watch: Option<dynamic_island::taskbar_lane::Watch>,
    #[cfg(windows)]
    placed_lane: Option<(i32, f32)>,
    #[cfg(windows)]
    placed_float: Option<(i32,i32)>,
    #[cfg(windows)]
    placed_canvas: Option<dynamic_island::display_layout::Canvas>,
    #[cfg(windows)]
    oled_shift: (i32, i32),
    win_x: f32,
    #[cfg(windows)]
    hidden: bool,
    #[cfg(windows)]
    fullscreen_order: FullscreenOrder,
    #[cfg(windows)]
    native: Option<dynamic_island::native::Window>,
    #[cfg(windows)]
    autostart: (dynamic_island::model::AutostartState, PollClock),
    #[cfg(windows)]
    activation: Option<dynamic_island::tray::Activation>,
}
impl Shell {
    #[cfg(windows)]
    fn sync_capture_exclusion(app: &mut App, window: Option<&mut dynamic_island::native::Window>) -> bool {
        let was_enabled = app.settings.exclude_from_capture;
        let requested = app.capture_exclusion_request.take();
        let desired = requested.unwrap_or(was_enabled);
        let error = match window {
            Some(window) => window.take_capture_exclusion_error().or_else(|| {
                requested.and_then(|enabled| {
                    window.set_capture_exclusion(enabled);
                    window.take_capture_exclusion_error()
                })
            }),
            None => desired.then(|| {
                dynamic_island::tr!(
                    "当前窗口无法应用截图和录屏隐藏。",
                    "This window could not be excluded from screenshots and recordings."
                )
                .into()
            }),
        };
        let applied = desired && error.is_none();
        if was_enabled != applied {
            app.settings.exclude_from_capture = applied;
            app.settings.save();
        }
        let failed = error.is_some();
        if failed {
            if was_enabled && !app.settings_open {
                app.say(dynamic_island::tr!(
                    "截图和录屏隐藏未生效",
                    "Could not exclude Dynamic Island from screen capture"
                ));
            }
            app.capture_exclusion_error = error;
        }
        requested.is_some() || failed
    }
    fn restart_app(&mut self) -> bool {
        if !diagnostics::spawn_replacement_with_args(&[]) {
            return false;
        }
        #[cfg(windows)]
        display_recovery::disarm();
        self.app.save_window_before_exit();
        std::process::exit(0);
    }

    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        diagnostics::graphics(cc);
        let running_compat = cc.wgpu_render_state.is_some();
        dynamic_island::renderer::set_compat_dx12(
            cc.wgpu_render_state
                .as_ref()
                .is_some_and(|state| state.adapter.get_info().backend == eframe::wgpu::Backend::Dx12),
        );
        diagnostics::startup("加载本地配置");
        let mut app = App::new(&cc.egui_ctx, Options::default());
        app.render_compat_running = running_compat;
        // 跟随鼠标时第一帧就按光标所在的屏幕定位，屏幕列表要在第一帧之前就绪。
        #[cfg(windows)]
        {
            app.update_displays(dynamic_island::display_layout::connected(), &cc.egui_ctx);
        }
        diagnostics::startup("迁移配置");
        let file = dynamic_island::model::config_dir().join("settings.txt");
        if !std::fs::read_to_string(file)
            .is_ok_and(|s| s.lines().any(|line| line.starts_with("island_player=")))
        {
            app.settings.save();
        }
        if std::env::args().any(|arg| arg == "--settings") {
            app.open_settings();
        }
        let media = smtc::shared();
        let media_enabled = smtc::spawn_configured_poller(media.clone(), cc.egui_ctx.clone(), &app.settings);
        // 岛体大小只作用于主窗口，在首帧之前生效，避免启动时先按 100% 闪一下。
        #[cfg(windows)]
        eframe::set_root_viewport_scale(app.settings.island_scale());
        #[cfg(windows)]
        let native = {
            let mut window = dynamic_island::native::Window::new(cc);
            if app.settings.exclude_from_capture {
                app.capture_exclusion_request = Some(true);
            }
            Self::sync_capture_exclusion(&mut app, window.as_mut());
            window
        };
        Self {
            app,
            #[cfg(windows)]
            cursor_wake: None,
            t0: Instant::now(),
            interaction_interval: dynamic_island::display_layout::DEFAULT_INTERACTION_INTERVAL,
            #[cfg(windows)]
            frame_at: Instant::now(),
            #[cfg(windows)]
            had_interactive_capture: false,
            #[cfg(windows)]
            readback_at: None,
            #[cfg(windows)]
            was_interactive_transition: false,
            #[cfg(windows)]
            layered_capture_bounds: egui::Rect::NOTHING,
            media,
            seek_rx: None,
            media_control: None,
            _resource_monitor: dynamic_island::resources::Monitor::start(
                dynamic_island::model::config_dir().join("diagnostics"),
            ),
            resource_at: PollClock::default(),
            #[cfg(windows)]
            renderer_watch: RendererWatch::new(),
            guard_notified: false,
            media_enabled,
            media_fast_until: None,
            placed: false,
            placement_at: PollClock::default(),
            placement_scale: 0.0,
            #[cfg(windows)]
            placed_bounds: None,
            #[cfg(windows)]
            horizontal_width: app::WIN_W,
            placement_key: (String::new(), 0, dynamic_island::model::Dock::Top, true, (0, 0)),
            #[cfg(windows)]
            taskbar_watch: None,
            #[cfg(windows)]
            placed_lane: None,
            #[cfg(windows)]
            placed_float: None,
            #[cfg(windows)]
            placed_canvas: None,
            #[cfg(windows)]
            oled_shift: (0, 0),
            win_x: 0.0,
            #[cfg(windows)]
            hidden: false,
            #[cfg(windows)]
            fullscreen_order: FullscreenOrder::default(),
            #[cfg(windows)]
            native,
            #[cfg(windows)]
            activation: dynamic_island::tray::Activation::start(),
            #[cfg(windows)]
            autostart: Default::default(),
        }
    }
    #[cfg(windows)]
    fn set_autostart(&mut self, on: bool) {
        use dynamic_island::model::AutostartState;
        let result = dynamic_island::tray::set_autostart(on);
        let status = dynamic_island::tray::autostart_status();
        self.autostart = (status, PollClock::now());
        if let Err(error) = result {
            self.app.say(error);
            return;
        }
        let message = match (on, status) {
            (true, AutostartState::DisabledByWindows) => {
                if open_path(std::path::Path::new("ms-settings:startupapps")).is_ok() {
                    dynamic_island::tr!("请在 Windows「启动应用」中启用{}", "Enable {} in Windows Startup apps";dynamic_island::APP_NAME)
                } else {
                    dynamic_island::tr!("请在任务管理器的「启动应用」中启用{}", "Enable {} in Task Manager's Startup apps";dynamic_island::APP_NAME)
                }
            }
            (true, AutostartState::On) => dynamic_island::tr!("已设为开机启动", "Starts with Windows").to_owned(),
            (false, AutostartState::Off) => {
                dynamic_island::tr!("已取消开机启动", "Launch at startup disabled").to_owned()
            }
            _ => dynamic_island::tr!("无法确认开机启动状态", "Could not verify startup status").to_owned(),
        };
        self.app.say(message);
    }

    #[cfg(windows)]
    fn next_horizontal_width(&self, scale: f32) -> f32 {
        let available = self.placed_bounds.map_or(app::WIN_W, |bounds| {
            ((bounds.right - bounds.left) as f32 / scale)
                .floor()
                .max(app::WIN_W)
        });
        let wanted = self.app.requested_horizontal_width();
        // 预留一小段余量，常驻数值更新时不必反复调整原生窗口。
        ((wanted / 64.0).ceil() * 64.0).min(available)
    }

    fn env(&mut self, ctx: &egui::Context) -> Env {
        let clock = local_now();
        let ppp = ctx.pixels_per_point();
        let origin = ctx
            .input(|i| i.viewport().outer_rect)
            .map(|r| r.min)
            .unwrap_or(Pos2::new(self.win_x, 0.0));
        #[cfg(windows)]
        let origin = self
            .native
            .as_ref()
            .and_then(|w| w.logical_origin(ppp))
            .unwrap_or(origin);
        // 手指按在岛上时直接把它当作光标（触摸屏没有悬停）；松手后残留的光标位置不算悬停。
        let desktop_cursor = desktop_cursor();
        let cursor = dynamic_island::touch::cursor_point()
            .map(|(x, y)| Pos2::new(x, y))
            .or_else(|| {
                desktop_cursor.map(|(x, y)| Pos2::new(x as f32 / ppp - origin.x, y as f32 / ppp - origin.y))
            })
            .filter(|p| !dynamic_island::touch::stale_point(p.x, p.y));
        #[cfg(windows)]
        let cursor = cursor.filter(|_| !self.native.as_ref().is_some_and(|w| w.holding_through_strip()));
        // 所在屏幕换算到窗口逻辑坐标，供通知详情等浮层避开屏幕边缘。
        #[cfg(windows)]
        let screen = self.placed_bounds.map(|b| {
            egui::Rect::from_min_max(
                Pos2::new(b.left as f32 / ppp - origin.x, b.top as f32 / ppp - origin.y),
                Pos2::new(b.right as f32 / ppp - origin.x, b.bottom as f32 / ppp - origin.y),
            )
        });
        #[cfg(not(windows))]
        let screen = None;
        #[cfg(windows)]
        let screen_locked = dynamic_island::system::screen_locked();
        #[cfg(not(windows))]
        let screen_locked = false;
        Env {
            t: self.t0.elapsed().as_secs_f64(),
            interaction_interval: self.interaction_interval,
            clock,
            cursor,
            desktop_cursor,
            primary_down: {
                #[cfg(windows)]
                {
                    self.app.needs_drag_input().then(|| unsafe {
                        use windows::Win32::UI::{
                            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
                            WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON},
                        };
                        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                            VK_RBUTTON
                        } else {
                            VK_LBUTTON
                        };
                        GetAsyncKeyState(key.0 as i32) < 0
                    })
                }
                #[cfg(not(windows))]
                {
                    None
                }
            },
            cancel_position_drag: {
                #[cfg(windows)]
                {
                    self.app.needs_drag_input()
                        && unsafe {
                            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
                            GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0
                        }
                }
                #[cfg(not(windows))]
                {
                    false
                }
            },
            screen_locked,
            fullscreen_hidden: {
                #[cfg(windows)]
                {
                    self.hidden && !self.app.touch_revealed()
                }
                #[cfg(not(windows))]
                {
                    false
                }
            },
            media: self.media.lock().map(|m| m.clone()).unwrap_or_default(),
            screen,
            opaque_surface: {
                #[cfg(windows)]
                {
                    self.native.as_ref().is_some_and(|w| w.opaque_surface())
                }
                #[cfg(not(windows))]
                {
                    false
                }
            },
        }
    }
}

impl eframe::App for Shell {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    #[cfg(windows)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        if self
            .activation
            .as_ref()
            .is_some_and(|listener| listener.requested())
        {
            self.app.open_settings();
        }
        // 触摸手势在触摸层里识别，这里只取走结果，下一帧按原有路径执行。
        // 原生窗口子类直接从 WM_TOUCH / 触摸提升鼠标消息识别轻点，作为全屏隐藏等状态的可靠兜底路径。
        if let Some(gestures) = dynamic_island::touch::observe_events(&input.events) {
            self.app.touch_hold();
            for gesture in gestures {
                self.app.touch_gesture(gesture);
            }
        }
        if dynamic_island::touch::take_native_tap() {
            self.app.touch_hold();
            self.app.touch_gesture(dynamic_island::touch::Gesture::NativeTap);
        }
        input.predicted_dt = self.interaction_interval.as_secs_f32();
        if self.native.is_none() {
            return;
        }
        let size = if self.app.settings.dock.is_side() {
            let side = self.app.canvas(0.0).side;
            egui::vec2(side.0, side.1)
        } else {
            let width = self.next_horizontal_width(ctx.pixels_per_point());
            if self.horizontal_width != width {
                self.horizontal_width = width;
                self.placement_at = PollClock::default();
            }
            egui::vec2(width, self.app.canvas_height())
        };
        input.screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, size));
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let update_start = Instant::now();
        dynamic_island::resources::FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let frame_start = Instant::now();
        let mut marks: Vec<(&str, Duration)> = Vec::with_capacity(10);
        macro_rules! mark {
            ($name:expr) => {
                marks.push(($name, frame_start.elapsed()));
            };
        }
        if self.resource_at.ready(Duration::from_secs(30)) {
            let (count, bytes) = {
                let textures = ctx.tex_manager();
                let textures = textures.read();
                (
                    textures.num_allocated(),
                    textures.allocated().map(|(_, info)| info.bytes_used()).sum(),
                )
            };
            dynamic_island::resources::TEXTURES.store(count, std::sync::atomic::Ordering::Relaxed);
            dynamic_island::resources::TEXTURE_BYTES.store(bytes, std::sync::atomic::Ordering::Relaxed);
            dynamic_island::resources::GALLEYS.store(
                ctx.fonts(|fonts| fonts.num_galleys_in_cache()),
                std::sync::atomic::Ordering::Relaxed,
            );
            if let Some(report) = _frame
                .wgpu_render_state()
                .and_then(|state| state.device.generate_allocator_report())
            {
                let values = [
                    report.total_allocated_bytes as usize,
                    report.total_reserved_bytes as usize,
                    report.allocations.len(),
                    report.blocks.len(),
                ];
                for (slot, value) in dynamic_island::resources::GPU_ALLOCATOR.iter().zip(values) {
                    slot.store(value, std::sync::atomic::Ordering::Relaxed);
                }
            }
            #[cfg(windows)]
            if let Some(usage) = _frame
                .wgpu_render_state()
                .and_then(|state| dxgi_memory_usage(&state.adapter))
            {
                for (slot, value) in dynamic_island::resources::GPU_SEGMENTS.iter().zip(usage) {
                    slot.store(value, std::sync::atomic::Ordering::Relaxed);
                }
            }
            self.resource_at = PollClock::now();
        }
        let music_on = self.app.settings.player.enabled;
        let guarded = dynamic_island::resources::GUARD.tripped();
        #[cfg(windows)]
        if let Some(state) = _frame.wgpu_render_state() {
            if let Some(reason) = self
                .renderer_watch
                .check(state, guarded, &self.app.settings.display_id)
            {
                diagnostics::note_renderer_restart(&reason);
                self.restart_app();
            }
        }
        if music_on && guarded && !self.guard_notified {
            // 资源保护熔断：停止音乐会话轮询（含封面、网易云日志）与歌词查询，保住用户电脑，重启后恢复。
            self.guard_notified = true;
            self.app.opts.fetch_lyrics = false;
            self.app.say(dynamic_island::tr!(
                "资源占用异常，已暂停读取音乐和歌词，重启后恢复。",
                "Music paused due to high resource usage. Restart to resume."
            ));
        }
        self.media_enabled
            .set_sources(self.app.settings.browser_audio, &self.app.settings.music_apps);
        self.media_enabled
            .store(music_on && !guarded, std::sync::atomic::Ordering::Release);
        if !music_on {
            self.seek_rx = None;
            self.media_fast_until = None;
        }
        if self.media_fast_until.is_some_and(|until| Instant::now() >= until) {
            self.media_fast_until = None;
        }
        self.media_enabled
            .set_interval(if self.media_fast_until.is_some() {
                smtc::POLL_FAST
            } else {
                self.app.media_poll_interval()
            });
        #[cfg(windows)]
        let was_fullscreen_hidden = self.hidden;
        #[cfg(windows)]
        let foreground_changed = self
            .native
            .as_mut()
            .is_some_and(|window| window.take_foreground_change());
        #[cfg(windows)]
        if foreground_changed {
            // 切到别的程序：收起，并在光标离开前不再自动展开
            self.app.foreground_changed(ctx);
        }
        #[cfg(windows)]
        let offset = self.app.placement_offset();
        #[cfg(windows)]
        let shift = self.oled_shift;
        // 拖动时位置不取整，按万分之一比例比较，窗口逐帧平滑跟随。
        #[cfg(windows)]
        let display_changed = self.native.as_ref().is_some_and(|w| w.take_display_change());
        #[cfg(windows)]
        if display_changed {
            dynamic_island::display_layout::invalidate_refresh_rates();
            self.placement_at = PollClock::default();
        }
        #[cfg(windows)]
        {
            let follow = self.app.follows_cursor();
            if follow != self.cursor_wake.is_some() {
                self.cursor_wake = follow.then(|| {
                    let ctx = ctx.clone();
                    dynamic_island::follow_display::CursorWake::start(move || ctx.request_repaint())
                });
            }
            // 光标所在的屏幕，在定位窗口之前告知，刚启动时窗口直接放到这块屏幕。
            // 被全屏程序占用的屏幕也接岛体，到了之后照常隐藏。
            let cursor_display = follow
                .then(desktop_cursor)
                .flatten()
                .and_then(|(x, y)| {
                    self.app.displays.iter().find(|d| {
                        (d.bounds.left..d.bounds.right).contains(&x)
                            && (d.bounds.top..d.bounds.bottom).contains(&y)
                    })
                })
                .map(|d| d.id.clone());
            self.app.set_cursor_display(cursor_display);
        }
        #[cfg(windows)]
        let placement_key = (
            self.app.island_display_id().to_owned(),
            (offset * 10000.0).round() as i32,
            self.app.settings.dock,
            self.app.settings.avoids_top_bar(),
            shift,
        );
        #[cfg(windows)]
        let refresh = self.placement_at.ready(Duration::from_secs(1));
        #[cfg(windows)]
        if refresh || self.placement_key.0 != placement_key.0 {
            self.placement_at = PollClock::now();
            self.app.update_displays(dynamic_island::display_layout::connected(), ctx);
        }
        #[cfg(windows)]
        let display =
            dynamic_island::display_layout::selected(&self.app.displays, self.app.island_display_id()).cloned();
        #[cfg(windows)]
        let display = display.as_ref();
        #[cfg(windows)]
        {
            // 拖动时提前读取空位，拖到任务栏上才能立即放进去。
            let in_taskbar = self.app.settings.in_taskbar();
            let wanted = in_taskbar || self.app.dragging_position();
            if wanted != self.taskbar_watch.is_some() {
                let ctx = ctx.clone();
                self.taskbar_watch = wanted.then(|| {
                    dynamic_island::taskbar_lane::Watch::start(move || ctx.request_repaint_of(egui::ViewportId::ROOT))
                });
            }
            // 自动隐藏的任务栏没有固定空位，先按底部停靠处理。
            let slot = display.filter(|d| d.auto_bottom == 0).and_then(|d| {
                self.taskbar_watch.as_ref()?.slot(
                    d,
                    self.native.as_ref()?.handle(),
                    self.app.settings.taskbar_spot,
                    self.hidden,
                )
            });
            self.app.set_taskbar_drop(slot);
            // 任务栏停在高层时挂不上去，岛体会被它挡住：先按普通底部停靠显示，挂上后再放进去。
            // 拖动期间一直挂着，任务栏中途升到高层也能随时放回去。
            let attached = self
                .native
                .as_mut()
                .is_some_and(|native| native.follow_taskbar(slot.filter(|_| wanted).map(|slot| slot.window)));
            self.app.set_taskbar_slot(slot.filter(|_| in_taskbar && attached));
            self.app
                .update_taskbar_lane(display.map(|d| d.bounds), ctx.pixels_per_point());
        }
        #[cfg(windows)]
        let lane = self.app.taskbar_placement();
        #[cfg(windows)]
        let island_scale = display.map_or_else(
            || self.app.settings.island_scale(),
            |d| self.app.island_scale_on(d, ctx.zoom_factor()),
        );
        #[cfg(windows)]
        {
            eframe::set_root_viewport_scale(island_scale);
            let period = display.map_or(dynamic_island::display_layout::DEFAULT_INTERACTION_INTERVAL, |d| {
                d.interaction_interval()
            });
            let capture_start = _frame.interactive_frame_start;
            let previous_capture =
                std::mem::replace(&mut self.had_interactive_capture, capture_start.is_some());
            // 截图回包立即交付；换屏后从新屏幕的第一帧开始计时。
            let reset = display_changed
                || self.placement_key.0 != placement_key.0
                || self.interaction_interval != period
                || previous_capture && capture_start.is_none();
            self.interaction_interval = period;
            let target = self.frame_at + period;
            let actual = if let Some(start) = capture_start {
                start
            } else {
                let wait = if reset {
                    Duration::ZERO
                } else {
                    target.saturating_duration_since(Instant::now())
                };
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                }
                Instant::now()
            };
            self.frame_at = paced_frame_start(target, actual, period, reset);
        }
        mark!("帧间隔等待");
        #[cfg(windows)]
        let bounds = display.map(|d| {
            if self.app.floating() && d.work.right>d.work.left && d.work.bottom>d.work.top {
                d.work
            } else if lane.is_some() {
                d.bounds
            } else {
                d.dock_bounds(self.app.settings.dock, self.app.settings.avoids_top_bar())
            }
        });
        #[cfg(windows)]
        if self.app.settings.dock == dynamic_island::model::Dock::Bottom
            && display.is_some_and(|d| d.auto_bottom != 0)
            && !self.hidden
        {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
        #[cfg(windows)]
        let floating = bounds.and_then(|bounds| {
            let point = (self.app.floating() && self.app.dragging_position()).then(desktop_cursor).flatten();
            let scale = display.filter(|_|self.app.dragging_position()).map_or(
                ctx.pixels_per_point(), |d| d.scale(island_scale*ctx.zoom_factor()));
            self.app.floating_center(bounds,scale,point)
        });
        // In-flight pixels use the previous coordinate system. Never display
        // an edge or taskbar frame at the centre of a newly floating host.
        #[cfg(windows)]
        let reanchor = self.placed && (self.placed_float.is_some() != floating.is_some()
            || self.placed_lane.is_some() != lane.is_some()
            || self.placement_key.2 != placement_key.2
            || self.placement_key.0 != placement_key.0);
        #[cfg(windows)]
        if !self.placed
            || refresh
            || self.placed_float != floating
            || self.placed_lane != lane
            || self.placed_canvas != Some(self.app.canvas(self.horizontal_width))
            || self.placed_bounds != bounds
            || self.placement_scale != ctx.pixels_per_point()
            || self.placement_key != placement_key
        {
            self.placement_scale = ctx.pixels_per_point();
            let moving_display =
                self.placed && (self.app.dragging_position() || self.placement_key.0 != placement_key.0);
            self.placement_key = placement_key;
            let scale = display
                .filter(|_| moving_display)
                .map_or(self.placement_scale, |d| {
                    d.scale(island_scale * ctx.zoom_factor())
                });
            if bounds.is_some_and(|b| {
                self.native.as_mut().is_some_and(|w| {
                    w.place_anchored(
                        scale,
                        b,
                        offset,
                        self.app.settings.dock,
                        shift,
                        self.app.canvas(self.horizontal_width),
                        lane,
                        floating,
                        reanchor,
                    )
                })
            }) {
                self.placed_bounds = bounds;
                self.placed_lane = lane;
                self.placed_float = floating;
                self.placed_canvas = Some(self.app.canvas(self.horizontal_width));
                if !self.placed {
                    diagnostics::startup("目标屏幕物理坐标定位完成，已请求显示");
                    self.placed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
            } else if self.t0.elapsed() >= Duration::from_secs(2) {
                // Do not leave a hidden startup window forever when monitor discovery fails.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
        }
        mark!("定位");
        #[cfg(not(windows))]
        if !self.placed {
            if let Some(mon) = ctx.input(|i| i.viewport().monitor_size) {
                self.placed = true;
                self.win_x = ((mon.x - app::WIN_W) / 2.0).round();
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(self.win_x, 0.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
        }
        #[cfg(windows)]
        let (game_guard, fullscreen_target);
        #[cfg(windows)]
        {
            let island = dynamic_island::display_layout::selected(&self.app.displays, self.app.island_display_id())
                .map(|d| d.bounds);
            let detect_games = self.app.settings.fullscreen_game_guard;
            let hide = self.app.settings.hide_fullscreen;
            let changed = foreground_changed || display_changed;
            let sample = hide || detect_games || changed || refresh || was_fullscreen_hidden;
            let activity = sample.then(|| dynamic_island::system::fullscreen(changed, detect_games)).flatten();
            (self.hidden, game_guard) = self.app.update_fullscreen(activity, island);
            fullscreen_target = if hide {
                None
            } else if sample {
                activity.map(|a| a.monitor).filter(|screen| Some(*screen) == island)
            } else {
                self.fullscreen_order.monitor.filter(|screen| Some(*screen) == island)
            };
        }
        let mut env = self.env(ctx);
        if let Some((message, origin, rx)) = &self.seek_rx {
            if let Some(success) = match rx.try_recv() {
                Ok(success) => Some(success),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(false),
                Err(_) => None,
            } {
                if !success && origin.same_seek_track(&env.media) {
                    self.app.seek_failed(message);
                }
                self.seek_rx = None;
            }
        }
        // The dedicated player draws in its own viewport. Hide the island
        // without suspending lyric clocks, per-player levels or media queries.
        let full_player = self.app.full_player_open();
        if full_player {
            env.cursor = None;
            env.desktop_cursor = None;
            env.fullscreen_hidden = false;
        }
        let music_hidden = !self.app.settings.player.enabled
            || self.app.settings.player.hide_idle && !self.app.island_has_session(&env.media);
        if music_hidden {
            env.fullscreen_hidden = true;
            env.cursor = None;
        }
        mark!("环境");
        let mut out = None;
        let pre_cost = frame_start.elapsed();
        let pre_parts = {
            let mut last = Duration::ZERO;
            marks
                .iter()
                .filter_map(|(name, at)| {
                    let part = at.saturating_sub(last);
                    last = *at;
                    (part >= Duration::from_micros(500))
                        .then(|| format!("{name} {:.1}", part.as_secs_f64() * 1000.0))
                })
                .collect::<Vec<_>>()
                .join("、")
        };
        #[cfg(windows)]
        let hidden_now = music_hidden || self.hidden && !self.app.touch_revealed();
        #[cfg(not(windows))]
        let hidden_now = music_hidden;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                if hidden_now {
                    ui.set_opacity(0.0);
                }
                // 左右停靠时画布是竖向的 SIDE_W × SIDE_H。
                #[cfg(windows)]
                let width = self.horizontal_width;
                #[cfg(not(windows))]
                let width = app::WIN_W;
                let size = if self.app.settings.dock.is_side() {
                    let side = self.app.canvas(0.0).side;
                    egui::vec2(side.0, side.1)
                } else {
                    egui::vec2(width, self.app.canvas_height())
                };
                let win = egui::Rect::from_min_size(ui.max_rect().min, size);
                let mut draw = || self.app.frame(ui, win, &env);
                out = Some(draw());
            });
        let Some(out) = out else { return };
        #[cfg(windows)]
        if !self.app.settings.dock.is_side()
            && self.next_horizontal_width(ctx.pixels_per_point()) != self.horizontal_width
        {
            ctx.request_repaint();
        }
        let draw_cost = frame_start.elapsed() - pre_cost;
        #[allow(unused_mut)]
        let mut native_cost = Duration::ZERO;
        #[allow(unused_mut)]
        let mut readback_trace = ([0_usize; 2], Duration::ZERO, false);
        #[cfg(windows)]
        let mut window_timings = None;
        // 换屏淡出和全屏隐藏共用空区域，换屏期间不开放触摸唤醒区。
        #[cfg(windows)]
        let hidden_now = hidden_now || out.handoff_hidden || full_player || self.app.full_player_open();
        #[cfg(windows)]
        let page_animating =
            self.app.render_compat_running && out.expanded && ctx.requested_repaint_last_pass();
        #[cfg(windows)]
        let interactive_transition = !hidden_now && (out.interactive_transition || page_animating);
        #[cfg(windows)]
        let active_playback = !hidden_now && out.expanded && out.animating
            && out.repaint_after < dynamic_island::layered::AMBIENT_READBACK;
        #[cfg(windows)]
        let visual_interval = if page_animating || !out.animating {
            self.interaction_interval
        } else {
            out.repaint_after.max(self.interaction_interval)
        };
        #[cfg(windows)]
        let last_transition_frame =
            std::mem::replace(&mut self.was_interactive_transition, interactive_transition);

        #[cfg(windows)]
        {
            // 先处理本帧输入和动画，再决定是否移动，避免悬停或按下的首帧仍使用旧状态。
            let hovering = env
                .cursor
                .is_some_and(|p| out.hit.contains(p) || out.resident_hit.is_some_and(|r| r.contains(p)));
            let shift = if !self.app.settings.oled_shift || lane.is_some() || floating.is_some() {
                (0, 0)
            } else if !hidden_now && !hovering && self.app.oled_shift_idle(ctx) {
                ctx.request_repaint_after(dynamic_island::oled_shift::until_next_step(self.t0.elapsed()));
                let target = dynamic_island::oled_shift::shift(true, self.app.settings.dock, self.t0.elapsed());
                dynamic_island::oled_shift::toward(self.oled_shift, target)
            } else {
                self.oled_shift
            };
            if lane.is_some() || floating.is_some() {
                self.oled_shift = shift;
            }
            if shift != self.oled_shift {
                self.oled_shift = shift;
                let display =
                    dynamic_island::display_layout::selected(&self.app.displays, self.app.island_display_id());
                if display.is_some_and(|d| {
                    self.native.as_mut().is_some_and(|w| {
                        w.place_on_display(
                            ctx.pixels_per_point(),
                            d.dock_bounds(self.app.settings.dock, self.app.settings.avoids_top_bar()),
                            self.app.placement_offset(),
                            self.app.settings.dock,
                            shift,
                            self.app.canvas(self.horizontal_width),
                            None,
                        )
                    })
                }) {
                    self.placement_key.4 = shift;
                }
                ctx.request_repaint();
            }
        }

        #[cfg(windows)]
        if let Some(native) = &mut self.native {
            if ctx.output(|out| out.num_completed_passes == 0) {
                native.begin_crop_frame(_frame.root_gl_front_ready);
            }
            // 兼容渲染：读回的画面交给分层窗口，边缘保留抗锯齿。画面变化（或有其他输入）时才请求下一次读回，
            // 读回完成本身触发的那一帧若画面没变就停下，静止时不会一直空转。
            if native.wants_frames() {
                let (shot, other_input) = ctx.input(|i| {
                    (
                        i.events.iter().rev().find_map(|e| match e {
                            egui::Event::Screenshot { image, user_data, .. } => {
                                let region = user_data
                                    .data
                                    .as_ref()
                                    .and_then(|data| {
                                        data.downcast_ref::<eframe::egui_wgpu::capture::ReadbackRegion>()
                                    })
                                    .copied();
                                Some((image.clone(), region))
                            }
                            _ => None,
                        }),
                        i.events
                            .iter()
                            .any(|e| !matches!(e, egui::Event::Screenshot { .. })),
                    )
                });
                if reanchor {
                    self.layered_capture_bounds = egui::Rect::NOTHING;
                }
                let result = shot.as_ref().filter(|_| !reanchor).and_then(|(image, region)| {
                    let start = Instant::now();
                    let result = native.present_readback(image.size, image.as_raw(), *region);
                    readback_trace = (image.size, start.elapsed(), result == Some(true));
                    result
                });
                let retry_full = !reanchor && shot.is_some() && result.is_none();
                let startup_capture = (!hidden_now && native.waiting_for_first_layered_frame())
                    .then(|| self.frame_at + self.interaction_interval);
                // 若首张截图没产生回调，也继续尝试，直到正常交接或走轮廓回退。
                if let Some(deadline) = startup_capture {
                    schedule_repaint(ctx, deadline.saturating_duration_since(Instant::now()));
                }
                // 动画刚停稳时也交付最后一帧，避免最终位置延迟到下一次闲置刷新。
                let capture_transition = interactive_transition || (last_transition_frame && !hidden_now);
                if !capture_transition {
                    self.layered_capture_bounds = egui::Rect::NOTHING;
                }
                let interactive = reanchor || other_input || capture_transition || startup_capture.is_some();
                if !hidden_now && (result != Some(false) || interactive) {
                    // 输入结束后，短暂的切换过渡仍需逐帧交付。
                    let now = Instant::now();
                    // 循环画布的下一次采样交给事件循环，等待期间仍可立即响应输入。
                    let wait = if capture_transition || active_playback {
                        transition_readback_wait(
                            self.readback_at,
                            now,
                            self.interaction_interval,
                            visual_interval,
                            reanchor || other_input || retry_full || startup_capture.is_some()
                                || !interactive_transition && !active_playback,
                        )
                    } else {
                        dynamic_island::layered::readback_delay(self.readback_at, now, interactive, out.repaint_after)
                    };
                    match wait {
                        None => {
                            self.readback_at = Some(now);
                            let data = if let Some(deadline) = startup_capture {
                                egui::UserData::new(eframe::InteractiveCapture {
                                    deadline,
                                    region: None,
                                })
                            } else if !self.app.render_compat_running && !retry_full {
                                // The taskbar host stays large enough for any zoom. Copy only
                                // actual paint, including shadows, the pill and transient toasts.
                                native.layered_readback_surface().and_then(|surface| {
                                    let painted = ctx.paint_bounds().union(out.hit)
                                        .union(out.resident_hit.unwrap_or(egui::Rect::NOTHING));
                                    self.layered_capture_bounds = self.layered_capture_bounds.union(painted);
                                    dynamic_island::layered::readback_region(
                                        surface, self.layered_capture_bounds, ctx.pixels_per_point(),
                                    )
                                }).map(egui::UserData::new).unwrap_or_default()
                            } else if capture_transition && self.app.render_compat_running {
                                let region = native
                                    .layered_readback_surface()
                                    .filter(|_| !retry_full)
                                    .and_then(|surface| {
                                        self.layered_capture_bounds = self
                                            .layered_capture_bounds
                                            .union(ctx.paint_bounds())
                                            .union(out.region);
                                        dynamic_island::layered::readback_region(
                                            surface,
                                            self.layered_capture_bounds,
                                            ctx.pixels_per_point(),
                                        )
                                    });
                                egui::UserData::new(eframe::InteractiveCapture {
                                    // 已取的帧在下个刷新周期交付，低频内容的取帧间隔单独控制。
                                    deadline: self.frame_at + self.interaction_interval,
                                    region,
                                })
                            } else {
                                Default::default()
                            };
                            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(data));
                        }
                        Some(wait) => schedule_repaint(ctx, wait),
                    }
                }
            }
            let r = |r: egui::Rect| (r.left(), r.top(), r.width(), r.height());
            // 保留主窗口的事件循环，避免全屏隐藏后设置窗口无法关闭或重新打开。
            let region = if hidden_now {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                r(out.region)
            };
            let interactive = !hidden_now;
            let hit = if !interactive || out.click_through && out.resident_hit.is_none() {
                (0.0, 0.0, 0.0, 0.0)
            } else {
                r(out.hit)
            };
            let ppp = ctx.pixels_per_point();
            let glass = if hidden_now { None } else { out.glass.as_deref() };
            // 展开后各页共用完整画布，避免连续切页反复改变窗口尺寸。收起静止后再节省合成面积。
            let tight =
                (!hidden_now && !out.expanded && native.supports_compact_bounds() && !out.click_through)
                    .then(|| {
                        let painted = ctx.paint_bounds();
                        if painted.is_positive() {
                            painted
                                .expand(2.0 / ppp)
                                .union(out.hit)
                                .union(out.resident_hit.unwrap_or(egui::Rect::NOTHING))
                                .intersect(out.region)
                        } else {
                            out.region
                        }
                    });
            native.request_crop(tight, out.geometry_transitioning);
            let native_start = Instant::now();
            let (wait, timings) = native.update(
                region,
                hit,
                out.resident_hit.filter(|_| interactive).map(r),
                glass,
                false,
                ppp,
                false,
                interactive && out.expanded,
                out.resident_clip.as_deref().filter(|_| !hidden_now),
            );
            // 游戏中隐藏时不保留触摸唤醒区，避免拦截其他进程的点击。
            let touch_only = !music_hidden && !full_player
                && !game_guard
                && !out.handoff_hidden
                && (hidden_now || out.click_through && out.resident_hit.is_none());
            let watch_blank = !hidden_now && self.app.touch_blank_watch_active();
            let has_touch = (touch_only || watch_blank)
                && !env.screen_locked
                && unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_MAXIMUMTOUCHES};
                    GetSystemMetrics(SM_MAXIMUMTOUCHES) > 0
                };
            native.set_touch_region((has_touch && touch_only).then(|| r(out.hit)), ppp, hidden_now);
            native.set_touch_blank_watch(has_touch && watch_blank);
            let repaint_start = Instant::now();
            if let Some(wait) = wait {
                ctx.request_repaint_after(wait);
            }
            let pill_hover =
                (interactive && out.resident_clip.is_some() && self.app.pill()).then_some(out.hit);
            let strip_hover = None;
            let outside_hover_cursor = env
                .desktop_cursor
                .filter(|_| interactive && out.watch_outside_hover);
            let hover_start = Instant::now();
            native.watch_outside_hover(
                pill_hover,
                strip_hover,
                outside_hover_cursor,
                ppp,
                self.app.settings.dock,
            );
            let now = Instant::now();
            native_cost = now - native_start;
            window_timings = Some((timings, hover_start - repaint_start, now - hover_start));
            _frame.root_window_offset = native.paint_offset();
            let target = fullscreen_target.filter(|_| !hidden_now && !env.screen_locked);
            let check_order = self.fullscreen_order.needs_check(
                target,
                foreground_changed || was_fullscreen_hidden || (target.is_some() && display_changed),
                refresh,
            );
            if check_order && !hidden_now && !env.screen_locked {
                if let Some(monitor) = target {
                    native.restore_fullscreen_order(monitor);
                } else if !self.app.settings.in_taskbar() {
                    native.restore_foreground_order();
                }
            }
            if let Some(slot) = self.app.taskbar_slot().filter(|_| !hidden_now) {
                native.keep_above_taskbar(slot.window);
            }
            if !hidden_now && floating.is_none() && self.app.settings.dock == dynamic_island::model::Dock::Top {
                if refresh || foreground_changed {
                    native.yield_to_meeting_bar();
                }
                let on_top = self.app.settings.avoid_top_bar && self.app.settings.top_bar_on_top;
                if let Some(display) =
                    dynamic_island::display_layout::selected(&self.app.displays, self.app.island_display_id())
                        .filter(|_| on_top)
                {
                    let notice = None;
                    native.keep_above_top_bar(display.bounds, notice);
                }
            }
        }
        let mut commands = out.cmds;
        self.app.full_player_frame(ctx, env.screen_locked, &mut commands);
        let commands = commands.into_iter().chain(
            self.app
                .music_menu_frame(ctx, env.screen_locked || env.fullscreen_hidden),
        );
        for cmd in commands {
            match cmd {
                Cmd::Media(t) => {
                    self.media_fast_until = Some(Instant::now() + Duration::from_secs(3));
                    self.media_enabled.set_interval(smtc::POLL_FAST);
                    let source = &env.media.source;
                    let message = if source.eq_ignore_ascii_case("cloudmusic.exe") {
                        dynamic_island::tr!(
                            "网易云未确认跳转，请打开主窗口后重试",
                            "Seek unconfirmed. Open NetEase Cloud Music and retry."
                        )
                    } else if source.eq_ignore_ascii_case("bodian_pc.exe") {
                        dynamic_island::tr!(
                            "波点音乐暂未适配进度跳转，请在客户端调整",
                            "Seek in the BoDian Music app"
                        )
                    } else if source.eq_ignore_ascii_case("kwmusic.exe") {
                        dynamic_island::tr!(
                            "酷我音乐暂未适配进度跳转，请在客户端调整",
                            "Seek in the Kuwo Music app"
                        )
                    } else {
                        dynamic_island::tr!(
                            "播放器未完成跳转，请打开客户端后重试",
                            "Could not seek. Open your music app and try again."
                        )
                    };
                    if self.media_control.is_none() {
                        self.media_control = smtc::ControlWorker::start(ctx.clone());
                    }
                    match self
                        .media_control
                        .as_ref()
                        .ok_or(())
                        .and_then(|worker| worker.submit_for_media(t, &env.media, self.media.clone()))
                    {
                        Ok(Some(rx)) if matches!(t, smtc::Transport::PlaybackMode(_)) => self.app.mode_reply(Some(rx)),
                        Ok(Some(rx)) => self.seek_rx = Some((message, env.media.clone(), rx)),
                        Ok(None) => {}
                        Err(()) => {
                            let busy = dynamic_island::tr!(
                                "播放器正在响应，请稍后重试",
                                "The music app is busy. Try again shortly."
                            );
                            if matches!(t, smtc::Transport::PlaybackMode(_)) {
                                self.app.mode_reply(None);
                            } else if matches!(t,smtc::Transport::Seek(_)) {
                                self.seek_rx = None;
                                self.app.seek_failed(busy);
                            } else {
                                self.app.say(busy);
                            }
                        }
                    }
                }
                #[cfg(windows)]
                Cmd::PlayFromQueue(item) => {
                    self.media_fast_until = Some(Instant::now() + Duration::from_secs(5));
                    self.media_enabled.set_interval(smtc::POLL_FAST);
                    self.app.queue_reply(smtc::play_queue::submit(ctx, item, self.media.clone()));
                }
                Cmd::OpenMusicPlayer(source) =>
                {
                    #[cfg(windows)]
                    if self.media.lock().is_ok_and(|m| m.source == source) {
                        self.app.open_music_player(ctx, source);
                    }
                }
                Cmd::MusicVolume(command, source) => {
                    self.media_fast_until = Some(Instant::now() + Duration::from_secs(3));
                    self.media_enabled.set_interval(smtc::POLL_FAST);
                    if self.media_control.is_none() {
                        self.media_control = smtc::ControlWorker::start(ctx.clone());
                    }
                    let reply = self.media_control.as_ref()
                        .and_then(|worker| worker.submit(command, source.clone()).ok().flatten());
                    self.app.volume_reply(source, command, reply);
                }
                Cmd::RestartApp => {
                    if !self.restart_app() {
                        self.app.say(dynamic_island::tr!("无法重新启动{}，请退出后手动打开", "Could not restart {}. Quit and reopen it.";dynamic_island::APP_NAME));
                    }
                }
                Cmd::Open(p) => {
                    if let Err(e) = open_path(&p) {
                        self.app.say(e);
                    }
                }
                Cmd::IslandMenu(point) => {
                    self.app.open_music_menu(ctx, point);
                }
                Cmd::QuitIsland => {
                    #[cfg(windows)]
                    display_recovery::disarm();
                    self.app.save_window_before_exit();
                    std::process::exit(0);
                }
                Cmd::SetAutostart(on) => {
                    #[cfg(windows)]
                    self.set_autostart(on);
                    #[cfg(not(windows))]
                    let _ = on;
                }
            }
        }

        #[cfg(windows)]
        let autostart = {
            if self.app.settings_open {
                if self.autostart.1.ready(Duration::from_secs(1)) {
                    self.autostart = (dynamic_island::tray::autostart_status(), PollClock::now());
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            } else {
                self.autostart.1 = PollClock::default();
            }
            self.autostart.0
        };
        #[cfg(not(windows))]
        let autostart = dynamic_island::model::AutostartState::Off;
        let settings_start = Instant::now();
        let was_free = self.app.floating();
        self.app.settings_ui(ctx, autostart);
        if was_free && !self.app.floating() && self.app.settings.player.floating_position.take().is_some() {
            self.app.settings.save();
        }
        #[cfg(windows)]
        dynamic_island::native::set_mouse_passthrough_key(self.app.active_mouse_passthrough_key());
        let settings_cost = settings_start.elapsed();
        #[cfg(windows)]
        if Self::sync_capture_exclusion(&mut self.app, self.native.as_mut()) {
            ctx.request_repaint();
        }
        // 交互切换以帧起点为准，扣掉本帧已经花费的时间。
        #[cfg(windows)]
        let repaint_after = if hidden_now {
            Duration::from_secs(1)
        } else if interactive_transition || active_playback {
            visual_interval.saturating_sub(self.frame_at.elapsed())
        } else {
            out.repaint_after
        };
        #[cfg(not(windows))]
        let repaint_after = out.repaint_after;
        let repaint_after = if repaint_after > Duration::from_secs(1) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            clock_refresh_delay(repaint_after, now, update_start.elapsed())
        } else {
            repaint_after
        };
        schedule_repaint(ctx, repaint_after);
        // 只记慢帧：卡顿反馈时能直接看出是渲染慢还是输入被吞（页面/展开状态一并记下）。
        let elapsed = frame_start.elapsed();
        if elapsed >= Duration::from_millis(60) {
            let (page, open) = self.app.debug_state();
            let timestamp = chrono::Utc::now().timestamp_millis();
            let pid = std::process::id();
            #[cfg(windows)]
            let window_details = window_timings
                .map(|(timings, repaint, hover)| {
                    format!(
                        "｜窗口分段（ms） {timings}、重绘调度 {:.1}、悬停 {:.1}",
                        repaint.as_secs_f64() * 1000.0,
                        hover.as_secs_f64() * 1000.0
                    )
                })
                .unwrap_or_default();
            #[cfg(not(windows))]
            let window_details = "";
            dynamic_island::resources::append_log(&dynamic_island::model::config_dir().join("diagnostics"),"frames",
                &format!("帧 {:.0} ms｜页面 {}｜展开 {}｜前置 {:.0}｜岛体 {:.0}｜窗口 {:.0}｜设置 {:.0}｜time_ms={timestamp} pid={pid} compat={}{window_details}",
                    elapsed.as_secs_f64()*1000.0,page,open,pre_cost.as_secs_f64()*1000.0,draw_cost.as_secs_f64()*1000.0,
                    native_cost.as_secs_f64()*1000.0,settings_cost.as_secs_f64()*1000.0,self.app.render_compat_running));
        }
        // 设了 DYNAMIC_ISLAND_FRAME_TRACE 时逐帧记下动画帧：上一帧逻辑和逻辑之外（绘制、读回、提交、等待）各占多少。
        thread_local! {
            static PREVIOUS_FRAME:std::cell::Cell<Option<(Instant,Duration,Instant)>>=const{std::cell::Cell::new(None)};
            static PREVIOUS_PARTS:std::cell::Cell<[Duration;4]>=const{std::cell::Cell::new([Duration::ZERO;4])};
        }
        let parts = PREVIOUS_PARTS.replace([
            pre_cost,
            settings_cost,
            elapsed.saturating_sub(pre_cost + draw_cost + native_cost + settings_cost),
            update_start.elapsed().saturating_sub(elapsed),
        ]);
        // 动画帧会请求很快的下一帧；闲置和定时刷新不计。
        let animating = out.repaint_after <= Duration::from_millis(34)
            || ctx.requested_repaint_last_pass() && std::env::var_os("DYNAMIC_ISLAND_FRAME_TRACE").is_some();
        if let Some((start, logic, previous_update)) = PREVIOUS_FRAME.get().filter(|_| animating) {
            let interval = frame_start.duration_since(start);
            if std::env::var_os("DYNAMIC_ISLAND_FRAME_TRACE").is_some() {
                let (page, open) = self.app.debug_state();
                dynamic_island::resources::append_log(&dynamic_island::model::config_dir().join("diagnostics"),"frames",
                    &format!("间隔 {:.0} ms｜页面 {}｜展开 {}｜上帧逻辑 {:.1}（前置 {:.1}、设置窗口 {:.1}、其余 {:.1}、其他处理 {:.1}）｜逻辑之外 {:.1}｜本帧岛体 {:.1}｜窗口 {:.1}｜本帧前置：{}｜过渡 {} 交互起点 {} 兼容 {}｜读回 {}×{}｜分层呈现 {} {:.2} ms｜屏幕目标 {:.2} ms｜更新间隔 {:.2} ms｜设置 {}",
                        interval.as_secs_f64()*1000.0,page,open,logic.as_secs_f64()*1000.0,
                        parts[0].as_secs_f64()*1000.0,parts[1].as_secs_f64()*1000.0,parts[2].as_secs_f64()*1000.0,parts[3].as_secs_f64()*1000.0,
                        interval.saturating_sub(logic).as_secs_f64()*1000.0,draw_cost.as_secs_f64()*1000.0,
                        native_cost.as_secs_f64()*1000.0,pre_parts,out.interactive_transition,
                        _frame.interactive_frame_start.is_some(),self.app.render_compat_running,
                        readback_trace.0[0], readback_trace.0[1], readback_trace.2, readback_trace.1.as_secs_f64() * 1000.0,
                        self.interaction_interval.as_secs_f64()*1000.0,update_start.duration_since(previous_update).as_secs_f64()*1000.0,self.app.settings_open));
            }
        }
        PREVIOUS_FRAME.set(Some((frame_start, elapsed, update_start)));
    }
}
#[cfg(any(windows, test))]
fn paced_frame_start(target: Instant, actual: Instant, interval: Duration, reset: bool) -> Instant {
    // 一帧内的小幅迟醒沿用原时基，错过较多则从现在起算，避免连续补帧。
    if reset || actual.saturating_duration_since(target) > interval / 4 {
        actual
    } else {
        target.min(actual)
    }
}

#[cfg(any(windows, test))]
fn transition_readback_wait(
    last: Option<Instant>,
    now: Instant,
    screen: Duration,
    visual: Duration,
    immediate: bool,
) -> Option<Duration> {
    if immediate || visual <= screen {
        return None;
    }
    let wait = visual.saturating_sub(now.saturating_duration_since(last?));
    (!wait.is_zero()).then_some(wait)
}

// The compact clock shows minutes. A frame that straddled a minute boundary
// needs a fresh timestamp immediately, even if its normal fallback is seconds away.
fn clock_refresh_delay(interval: Duration, now: Duration, spent: Duration) -> Duration {
    let elapsed = Duration::new(now.as_secs() % 60, now.subsec_nanos());
    if elapsed < spent {
        Duration::ZERO
    } else {
        interval.min(Duration::from_secs(60) - elapsed)
    }
}

fn schedule_repaint(ctx: &egui::Context, interval: Duration) {
    // egui 会预减一帧；本程序自行调度刷新，补回后才能保持实际的等待间隔。
    let predicted = ctx.input(|i| Duration::from_secs_f32(i.predicted_dt));
    ctx.request_repaint_after(interval.saturating_add(predicted));
}

#[cfg(test)]
mod repaint_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn fullscreen_mode_switch_rechecks_once_even_with_the_same_window_and_resolution() {
        use dynamic_island::display_layout::Bounds;
        let screen = Some(Bounds { left: 0, top: 0, right: 1920, bottom: 1080 });
        let mut order = FullscreenOrder::default();
        assert!(!order.needs_check(None, false, true));
        assert!(order.needs_check(screen, false, false));
        assert!(!order.needs_check(screen, false, false));
        assert!(order.needs_check(screen, false, true));
        assert!(!order.needs_check(screen, false, true));
        // A mode change can arrive on the placement tick without a focus change.
        assert!(order.needs_check(screen, true, true));
        assert!(order.needs_check(screen, false, true));
        for _ in 0..20 {
            assert!(!order.needs_check(screen, false, true));
        }
        assert!(order.needs_check(screen, true, false));
        // Hiding the island, locking the screen or leaving full screen cancels the retry.
        assert!(order.needs_check(None, false, false));
        assert!(!order.needs_check(None, false, true));
    }

    #[test]
    fn idle_repaint_never_delays_the_clock_or_input() {
        let interval = Duration::from_secs(5);
        let delay = |ms| clock_refresh_delay(interval, Duration::from_millis(ms), Duration::from_millis(3));
        assert_eq!(delay(113_000), interval);
        assert_eq!(delay(119_968), Duration::from_millis(32));
        assert_eq!(delay(120_001), Duration::ZERO);
        assert_eq!(scheduled_delay(interval, 1.0 / 120.0, true), Duration::ZERO);
    }

    fn scheduled_delay(interval: Duration, predicted_dt: f32, immediate: bool) -> Duration {
        let ctx = egui::Context::default();
        let mut delay = Duration::ZERO;
        for frame in 0..4 {
            let output = ctx.run(
                egui::RawInput {
                    time: Some(frame as f64),
                    predicted_dt,
                    ..Default::default()
                },
                |ctx| {
                    if immediate {
                        ctx.request_repaint();
                    }
                    schedule_repaint(ctx, interval);
                },
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        delay
    }

    #[test]
    fn background_repaint_keeps_the_requested_frame_interval() {
        for fps in [240.0, 144.0, 120.0, 60.0, 30.0, 20.0, 10.0, 1.0] {
            let interval = Duration::from_secs_f64(1.0 / fps);
            for screen_hz in [60.0, 120.0, 144.0] {
                let actual = scheduled_delay(interval, 1.0 / screen_hz, false);
                assert!(
                    actual.abs_diff(interval) < Duration::from_micros(1),
                    "屏幕 {screen_hz} Hz，目标 {fps} 帧：{actual:?}"
                );
            }
        }
    }

    #[test]
    fn interaction_and_service_events_still_repaint_immediately() {
        assert_eq!(
            scheduled_delay(Duration::from_secs(1), 1.0 / 144.0, true),
            Duration::ZERO
        );
    }

    #[test]
    fn slight_wakeup_jitter_does_not_drift_over_many_frames() {
        let start = Instant::now();
        for hz in [60.0, 144.0] {
            let period = Duration::from_secs_f64(1.0 / hz);
            let mut frame = start;
            for tick in 1..=240 {
                let target = frame + period;
                frame = paced_frame_start(target, target + Duration::from_millis(1), period, false);
                assert_eq!(frame, start + period * tick, "{hz} Hz 的第 {tick} 帧丢失了时基");
            }
        }
    }

    #[test]
    fn long_idle_or_a_missed_frame_starts_a_new_period() {
        let target = Instant::now();
        let period = Duration::from_secs_f64(1.0 / 120.0);
        for late in [period / 2, period * 2, Duration::from_secs(2)] {
            let now = target + late;
            assert_eq!(
                paced_frame_start(target, now, period, false) + period,
                now + period
            );
        }
        let switched = target + Duration::from_millis(1);
        assert_eq!(paced_frame_start(target, switched, period, true), switched);
    }

    #[test]
    fn layered_canvas_keeps_its_rate_and_input_can_interrupt_the_wait() {
        let at = Instant::now();
        let screen = Duration::from_secs_f64(1.0 / 144.0);
        let visual = Duration::from_secs_f64(1.0 / 30.0);
        let elapsed = Duration::from_millis(10);
        assert_eq!(
            transition_readback_wait(Some(at), at + elapsed, screen, visual, false),
            Some(visual - elapsed)
        );
        assert_eq!(
            transition_readback_wait(Some(at), at + elapsed, screen, visual, true),
            None
        );
        assert_eq!(
            transition_readback_wait(Some(at), at + visual, screen, visual, false),
            None
        );
        assert_eq!(
            transition_readback_wait(Some(at), at, screen, screen, false),
            None
        );
    }
}

#[cfg(windows)]
fn local_now() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}
#[cfg(not(windows))]
fn local_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60)
}
#[cfg(windows)]
fn desktop_cursor() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

#[cfg(not(windows))]
fn desktop_cursor() -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
fn open_path(p: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHOpenWithDialog, ShellExecuteExW, OAIF_EXEC, OPENASINFO, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let mut wide: Vec<u16> = p.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: windows::core::w!("open"),
        lpFile: PCWSTR(wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    open_path_result(p, unsafe { ShellExecuteExW(&mut info) }, || unsafe {
        SHOpenWithDialog(
            None,
            &OPENASINFO {
                pcszFile: PCWSTR(wide.as_ptr()),
                oaifInFlags: OAIF_EXEC,
                ..Default::default()
            },
        )
    })
}

#[cfg(windows)]
fn open_path_result(
    p: &std::path::Path,
    result: windows::core::Result<()>,
    choose: impl FnOnce() -> windows::core::Result<()>,
) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
    // Executables and application IDs have no document association to repair.
    let desktop = p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if desktop || p.to_string_lossy().starts_with(r"shell:AppsFolder\") {
        return match result {
            Ok(()) => Ok(()),
            Err(error) if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(()),
            Err(_) if desktop && !p.is_file() => Err(dynamic_island::tr!(
                "找不到播放器，请在音乐设置中重新添加",
                "Player not found. Add it again in Music settings."
            )
            .into()),
            Err(_) => Err(dynamic_island::tr!(
                "播放器启动失败，请先尝试直接打开",
                "Could not start the player. Try opening it directly."
            )
            .into()),
        };
    }
    let result = match result {
        Err(error)
            if error.code() == windows::core::HRESULT::from_win32(ERROR_NO_ASSOCIATION.0) && p.is_file() =>
        {
            choose()
        }
        other => other,
    };
    match result {
        Err(error) if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(()),
        other => other.map_err(|_| {
            dynamic_island::tr!(
                "无法打开，请检查文件位置和默认应用",
                "Could not open. Check the file location and default apps."
            )
            .into()
        }),
    }
}

#[cfg(not(windows))]
fn open_path(_p: &std::path::Path) -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, windows))]
mod open_path_tests {
    use super::*;
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION,
    };
    fn error(code: windows::Win32::Foundation::WIN32_ERROR) -> windows::core::Error {
        windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(code.0))
    }

    #[test]
    fn music_island_failed_executables_do_not_open_a_file_association_dialog() {
        let exe = std::env::current_exe().unwrap();
        let missing = exe.with_file_name("music-missing-test.exe");
        for target in [
            exe,
            missing,
            std::path::PathBuf::from(r"shell:AppsFolder\Tencent.QQMusic"),
        ] {
            assert!(
                open_path_result(&target, Err(error(ERROR_NO_ASSOCIATION)), || panic!(
                    "not a document"
                ))
                .is_err()
            );
            assert!(open_path_result(&target, Err(error(ERROR_CANCELLED)), || unreachable!()).is_ok());
        }
    }

    #[test]
    fn unassociated_files_offer_open_with_and_cancellation_is_normal() {
        let path = std::env::temp_dir().join(format!("灵动岛 无关联-{}.dynamic-island-open-test", std::process::id()));
        std::fs::write(&path, b"fixture").unwrap();
        for cancel in [false, true] {
            let mut chosen = false;
            let result = open_path_result(&path, Err(error(ERROR_NO_ASSOCIATION)), || {
                chosen = true;
                if cancel {
                    Err(error(ERROR_CANCELLED))
                } else {
                    Ok(())
                }
            });
            std::fs::remove_file(&path).unwrap();
            assert!(chosen, "文件没有默认关联时应提供系统打开方式");
            assert_eq!(result, Ok(()), "用户取消选择不应显示打开失败");
            if !cancel {
                std::fs::write(&path, b"fixture").unwrap();
            }
        }
    }

    #[test]
    fn default_apps_urls_and_other_errors_never_open_the_file_picker() {
        let file = std::env::temp_dir().join(format!("dynamic-island-open-errors-{}", std::process::id()));
        std::fs::write(&file, b"fixture").unwrap();
        for result in [
            Ok(()),
            Err(error(ERROR_ACCESS_DENIED)),
            Err(error(ERROR_FILE_NOT_FOUND)),
        ] {
            let success = result.is_ok();
            let actual = open_path_result(&file, result, || {
                panic!("已有默认程序或其他打开错误不应弹出选择器")
            });
            assert_eq!(actual.is_ok(), success);
        }
        assert!(
            open_path_result(&file, Err(error(ERROR_NO_ASSOCIATION)), || Err(error(
                ERROR_ACCESS_DENIED
            )))
            .is_err(),
            "选择器失败应保留错误提示"
        );
        std::fs::remove_file(file).unwrap();
        for (path, result, success) in [
            ("https://example.com", Ok(()), true),
            ("https://example.com", Err(error(ERROR_NO_ASSOCIATION)), false),
            (
                "missing.dynamic-island-open-test",
                Err(error(ERROR_NO_ASSOCIATION)),
                false,
            ),
            (
                "missing.dynamic-island-open-test",
                Err(error(ERROR_FILE_NOT_FOUND)),
                false,
            ),
            ("blocked.dynamic-island-open-test", Err(error(ERROR_ACCESS_DENIED)), false),
        ] {
            let actual = open_path_result(std::path::Path::new(path), result, || {
                panic!("非文件关联问题不能弹出打开方式")
            });
            assert_eq!(actual.is_ok(), success);
        }
    }
}

// Validate before touching preferences, starting another process or raising a window.
fn valid_startup_args<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_ref().to_str() {
            Some("--settings") => {}
            Some("--restart-after") => {
                let pid = args.next().and_then(|v| v.as_ref().to_str()?.parse::<u32>().ok());
                if !pid.is_some_and(|id| id > 0) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}
fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    if let Some(exit) = display_recovery::enter(std::env::args_os().skip(1)) {
        return exit;
    }
    if !valid_startup_args(std::env::args_os().skip(1)) {
        return std::process::ExitCode::FAILURE;
    }
    dynamic_island::locale::set(dynamic_island::model::Settings::load().language);
    diagnostics::install();
    // 收集诊断：在单实例检查、创建窗口和初始化显卡之前处理，灵动岛启动即崩溃、卡死时也能用。
    let result = run();
    #[cfg(windows)]
    display_recovery::disarm();
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            diagnostics::report(
                &dynamic_island::tr!("{}启动或运行失败。", "{} could not start or encountered an error.";dynamic_island::APP_NAME),
                &error.to_string(),
            );
            std::process::ExitCode::FAILURE
        }
    }
}

// 性能复测使用独立数据目录，避开日常灵动岛的托盘和安装信息。
/// 本进程在 DX12 适配器上的显存（本地段）与共享内存（非本地段）占用，由系统按进程统计，含驱动内部分配。
#[cfg(windows)]
fn dxgi_memory_usage(adapter: &eframe::wgpu::Adapter) -> Option<[usize; 2]> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        IDXGIAdapter3, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
    };
    let raw = unsafe {
        adapter.as_hal::<eframe::wgpu::hal::api::Dx12, _, _>(|hal| {
            hal.map(|adapter| adapter.raw_dxgi_adapter().clone())
        })
    }?;
    let adapter: IDXGIAdapter3 = raw.cast().ok()?;
    let query = |group| {
        let mut info = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe { adapter.QueryVideoMemoryInfo(0, group, &mut info) }
            .ok()
            .map(|()| info.CurrentUsage as usize)
    };
    Some([
        query(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)?,
        query(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)?,
    ])
}

/// 兼容渲染（DX12）运行中的检查，见 `graphics::select_display_adapter`。
#[cfg(windows)]
#[derive(Default)]
struct RendererWatch {
    checked: PollClock,
    startup_monitor: Option<isize>,
    mismatch: Option<(isize, u8)>,
    done: bool,
}

#[cfg(windows)]
impl RendererWatch {
    fn new() -> Self {
        Self {
            startup_monitor: graphics::island_monitor(&dynamic_island::model::Settings::load().display_id),
            ..Self::default()
        }
    }

    fn monitor_mismatch(&mut self, island: isize, owns_display: bool, other_adapter: bool) -> bool {
        if owns_display {
            self.startup_monitor = None;
        }
        // 启动时已尝试过该屏幕对应的显卡。如果仍在原屏，保留能工作的渲染器。
        if owns_display || !other_adapter || self.startup_monitor == Some(island) {
            self.mismatch = None;
            return false;
        }
        let count = self
            .mismatch
            .filter(|(monitor, _)| *monitor == island)
            .map_or(1, |(_, count)| count.saturating_add(1));
        self.mismatch = Some((island, count));
        count >= 2
    }

    /// 返回需要重启的原因。每个进程最多触发一次。`display_id` 是设置里选的屏幕。
    fn check(
        &mut self,
        state: &eframe::egui_wgpu::RenderState,
        guarded: bool,
        display_id: &str,
    ) -> Option<String> {
        if self.done || !dynamic_island::renderer::compat_dx12() {
            return None;
        }
        // 资源保护已熔断且内存严重超标：DX12 在这台电脑上内存失控（#351），下次启动时回退。
        if guarded {
            let private = dynamic_island::resources::snapshot().map_or(0, |value| value.private_bytes);
            if private >= 1536 * 1024 * 1024
                && dynamic_island::renderer::request_backend_fallback(&format!(
                    "{:.1}GB",
                    private as f64 / (1u64 << 30) as f64
                ))
            {
                self.done = true;
                return Some(format!(
                    "Direct3D 12 内存持续上涨（{} MB），重启后切换渲染方式",
                    private >> 20
                ));
            }
        }
        if !self.checked.ready(Duration::from_secs(5)) {
            return None;
        }
        self.checked = PollClock::now();
        // 跟随鼠标时岛体经常换屏，不为某一块屏幕重启换显卡，沿用启动时按光标所在屏幕选的显卡。
        if display_id == dynamic_island::follow_display::FOLLOW_CURSOR {
            self.mismatch = None;
            return None;
        }
        let Some(island) = graphics::island_monitor(display_id) else {
            self.mismatch = None;
            return None;
        };
        let owns_display = graphics::adapter_monitors(&state.adapter).contains(&island);
        let other_adapter = !owns_display
            && state
                .available_adapters
                .iter()
                .any(|adapter| graphics::adapter_monitors(adapter).contains(&island));
        // 连续两次（约 10 秒）都不一致才重启，避免拖动或插拔屏幕的过程中反复切换。
        if !self.monitor_mismatch(island, owns_display, other_adapter)
            || !diagnostics::display_adapter_restart_allowed()
        {
            return None;
        }
        self.done = true;
        Some(format!(
            "岛所在的屏幕改由另一块显卡驱动（当前 {}），重启以换用该显卡",
            state.adapter.get_info().name
        ))
    }
}

#[cfg(all(windows, test))]
#[test]
fn renderer_watch_retries_only_for_a_stable_display_change() {
    let mut watch = RendererWatch {
        startup_monitor: Some(1),
        ..Default::default()
    };
    for _ in 0..2 {
        assert!(!watch.monitor_mismatch(1, false, true));
    }
    assert!(!watch.monitor_mismatch(2, false, true));
    assert!(!watch.monitor_mismatch(3, false, true));
    assert!(watch.monitor_mismatch(3, false, true));
    assert!(!watch.monitor_mismatch(1, true, false));
    assert!(!watch.monitor_mismatch(1, false, true));
    assert!(watch.monitor_mismatch(1, false, true));
}
fn run() -> eframe::Result<()> {
    // 自动重启或「立即重启」拉起的新进程：先等旧进程退出，再做单实例检查。
    diagnostics::wait_for_previous_instance();
    // 纯音乐版使用独立的单实例互斥体。
    #[cfg(windows)]
    if !dynamic_island::tray::single_instance() {
        // A manual launch can beat recovery. It must keep its own focus.
        if std::env::args_os().any(|arg| arg == "--restart-after") {
            return Ok(());
        }
        if !dynamic_island::tray::activate_existing() {
            diagnostics::report("程序已在运行，但暂时无法打开窗口。\n请稍后重试；若仍无法打开，请在任务管理器的“详细信息”中结束应用进程 后重试。", "已有实例可能正在启动或已无响应。请稍后重试；若仍无法打开，请在任务管理器的“详细信息”中结束应用进程，再重新启动。");
        }
        return Ok(());
    }

    diagnostics::startup("初始化图形窗口");
    let viewport = egui::ViewportBuilder::default()
        .with_title(dynamic_island::APP_NAME)
        .with_icon(dynamic_island::theme::app_icon())
        .with_inner_size([app::WIN_W, app::WIN_H])
        .with_decorations(false)
        .with_transparent(true)
        .with_active(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top()
        .with_visible(false);
    let opts = eframe::NativeOptions {
        viewport,
        vsync: !cfg!(windows),
        ..Default::default()
    };
    graphics::run(opts, |opts| {
        let result = eframe::run_native(
            dynamic_island::APP_NAME,
            opts,
            Box::new(|cc| Ok(Box::new(Shell::new(cc)))),
        );
        result
    })
}
