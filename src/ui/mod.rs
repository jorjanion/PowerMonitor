pub mod capture;
pub mod compact;
pub mod renderer;
pub mod theme;

use crate::battery::{BatteryMonitor, DeviceBattery};
use crate::config::AppConfig;
use crate::i18n::{strings, Lang};
use crate::processes::game_detect::{GameDetector, ResourceSplit};
use crate::processes::optimizer::{GameOptimizer, OptimizeCandidate, OptimizeOptions};
use crate::processes::session::{GameSessionTracker, SessionSummary};
use crate::processes::{terminate_process_safe, ProcessInfo, ProcessSampler};
use crate::telemetry::cpu_ram::CpuRamSampler;
use crate::telemetry::gpu_fallback::FallbackGpuSampler;
use crate::telemetry::gpu_nvml::NvmlSampler;
use crate::telemetry::sensors::OptionalSensors;
use crate::telemetry::{HardwareSnapshot, TelemetryHistory};
use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW,
    GetClientRect, GetMessageW, GetWindowRect, LoadCursorW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, GWL_EXSTYLE, GWL_STYLE, HTCAPTION, HTCLIENT, IDC_ARROW, MSG,
    SET_WINDOW_POS_FLAGS, SWP_FRAMECHANGED, SWP_NOZORDER, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_PAINT, WM_SIZE, WM_USER, WNDCLASSW, WS_EX_TOPMOST, WS_MINIMIZEBOX,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

const WM_APP_TELEMETRY: u32 = WM_USER + 10;
const WINDOW_CLASS: PCWSTR = w!("PowerMonitorMainWindow");

enum PostClickAction {
    None,
    RelaunchAsAdmin {
        hwnd: HWND,
        exe: PathBuf,
        released_mutex: Option<HANDLE>,
    },
    ApplyWindowMode {
        hwnd: HWND,
        style: WINDOW_STYLE,
        ex_style: WINDOW_EX_STYLE,
        insert_after: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        flags: SET_WINDOW_POS_FLAGS,
    },
}

enum WorkerCmd {
    RefreshNow,
    SetGameAuto,
    SetGameManual(u32),
    ResetSession,
    RefreshBatteries,
    SetAlertSettings { threshold: u8, lang: Lang },
    Shutdown,
}

struct TelemetryUpdate {
    hw: HardwareSnapshot,
    history: TelemetryHistory,
    split: ResourceSplit,
    processes: Vec<ProcessInfo>,
    session: Option<SessionSummary>,
    active_session_duration: Option<Duration>,
    devices: Vec<DeviceBattery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTab {
    Live,
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    None,
    Optimize,
    ProcessPicker,
    Threshold,
}

#[derive(Debug, Clone)]
pub enum HitAction {
    Noop,
    ToggleLang,
    ToggleCompact,
    OpenOptimizeFromCompact,
    SetTab(UiTab),
    TogglePopover(Popover),
    ClosePopover,
    SelectGameAuto,
    SelectGameManual(u32),
    SetThreshold(u8),
    RefreshBatteries,
    ResetSession,
    KillProcessGroup {
        key: String,
        name: String,
        pids: Vec<u32>,
    },
    ToggleOptimizeCandidate(usize),
    ToggleOptBoostPriority,
    ToggleOptTrimRam,
    ToggleOptHighPerf,
    ApplyOptimization,
    RestoreOptimization,
    RelaunchAsAdmin,
}

#[derive(Debug, Clone)]
pub struct HitZone {
    pub rect: D2D_RECT_F,
    pub action: HitAction,
}

pub struct UiViewState {
    pub lang: Lang,
    pub tab: UiTab,
    pub popover: Popover,
    pub compact_mode: bool,
    pub low_battery_threshold: u8,
    pub hw: HardwareSnapshot,
    pub history: TelemetryHistory,
    pub split: ResourceSplit,
    pub processes: Vec<ProcessInfo>,
    pub session: Option<SessionSummary>,
    pub active_session_duration: Option<Duration>,
    pub devices: Vec<DeviceBattery>,
    pub optimize_plan: Vec<OptimizeCandidate>,
    pub optimize_options: OptimizeOptions,
    pub optimizer_active: bool,
    pub confirm_kill_key: Option<String>,
    pub confirm_kill_at: Option<Instant>,
    pub status_banner: Option<String>,
    pub status_banner_until: Option<Instant>,
    pub hover_pos: Option<(f32, f32)>,
}

impl UiViewState {
    pub fn hover_rect_matches(&self, rect: D2D_RECT_F) -> bool {
        if let Some((x, y)) = self.hover_pos {
            x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
        } else {
            false
        }
    }
}

pub struct ScreenshotArgs {
    pub out_path: PathBuf,
    pub width: i32,
    pub height: i32,
    pub compact: bool,
    pub optimize_popover: bool,
}

pub fn parse_screenshot_args() -> Option<ScreenshotArgs> {
    let args: Vec<String> = std::env::args().collect();
    let mut out_path = None;
    let mut width = 1080i32;
    let mut height = 1920i32;
    let mut compact = false;
    let mut optimize_popover = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                if i + 1 < args.len() {
                    out_path = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            "--width" => {
                if i + 1 < args.len() {
                    width = args[i + 1].parse().unwrap_or(1080);
                    i += 1;
                }
            }
            "--height" => {
                if i + 1 < args.len() {
                    height = args[i + 1].parse().unwrap_or(1920);
                    i += 1;
                }
            }
            "--compact" => compact = true,
            "--optimize-popover" => optimize_popover = true,
            _ => {}
        }
        i += 1;
    }

    out_path.map(|out_path| ScreenshotArgs {
        out_path,
        width: width.max(320),
        height: height.max(100),
        compact,
        optimize_popover,
    })
}

struct SharedApp {
    hwnd: HWND,
    config: AppConfig,
    view: UiViewState,
    optimizer: GameOptimizer,
    worker_tx: Sender<WorkerCmd>,
    latest_update: Arc<Mutex<Option<TelemetryUpdate>>>,
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    fonts: theme::Fonts,
    rt: Option<ID2D1HwndRenderTarget>,
    hits: Vec<HitZone>,
    last_window_rect: Option<(i32, i32)>,
    screenshot: Option<ScreenshotArgs>,
    ticks: u32,
    instance_mutex: Option<HANDLE>,
}

static APP_STATE: Mutex<Option<Arc<Mutex<SharedApp>>>> = Mutex::new(None);
// SharedApp is exclusively accessed on the main Win32 UI thread inside wnd_proc.
unsafe impl Send for SharedApp {}

fn get_app() -> Option<Arc<Mutex<SharedApp>>> {
    APP_STATE.lock().clone()
}

fn spawn_telemetry_worker(
    hwnd_raw: isize,
    cmd_rx: Receiver<WorkerCmd>,
    latest_slot: Arc<Mutex<Option<TelemetryUpdate>>>,
    initial_threshold: u8,
    initial_lang: Lang,
) {
    let _ = std::thread::Builder::new()
        .name("telemetry-worker".to_string())
        .spawn(move || {
            let mut cpu_ram = CpuRamSampler::new();
            let logical_cores = cpu_ram.logical_cores();
            let mut nvml = NvmlSampler::try_new();
            let gpu_fallback = FallbackGpuSampler::new();
            let mut sensors = OptionalSensors::new();
            let mut proc_sampler = ProcessSampler::new(logical_cores);
            let mut detector = GameDetector::new();
            let mut session_tracker = GameSessionTracker::default();
            let mut battery = BatteryMonitor::start();
            let mut history = TelemetryHistory::default();

            let mut threshold = initial_threshold;
            let mut lang = initial_lang;

            // Brief baseline warm-up so first published sample already has valid CPU/PDH deltas
            let _ = cpu_ram.sample();
            let _ = proc_sampler.sample(&std::collections::HashMap::new());
            std::thread::sleep(Duration::from_millis(220));

            loop {
                let cpu_ram_sample = cpu_ram.sample();
                let mut gpu = if let Some(ref mut nv) = nvml {
                    let mut g = nv.sample();
                    gpu_fallback.merge_per_pid_into(&mut g.per_pid);
                    g
                } else {
                    gpu_fallback.sample()
                };
                let sensor_sample = sensors.sample();
                let processes = proc_sampler.sample(&gpu.per_pid);
                gpu.per_pid.clear();

                let hw = HardwareSnapshot {
                    cpu_ram: cpu_ram_sample,
                    gpu,
                    sensors: sensor_sample,
                };
                let split = detector.analyze(&processes, proc_sampler.self_pid(), &hw);
                history.record(&hw, split.bg_cpu_pct);
                let session = session_tracker.update(&hw, &split);
                let active_session_duration = session_tracker.active_duration();
                let devices = battery.poll_and_notify(threshold, lang);

                *latest_slot.lock() = Some(TelemetryUpdate {
                    hw,
                    history: history.clone(),
                    split,
                    processes,
                    session,
                    active_session_duration,
                    devices,
                });

                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_TELEMETRY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }

                // Wait up to 1 second, waking immediately on user commands
                match cmd_rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(cmd) => {
                        let mut shutdown = false;
                        let mut handle_cmd = |c: WorkerCmd| match c {
                            WorkerCmd::RefreshNow => {}
                            WorkerCmd::SetGameAuto => detector.set_auto(),
                            WorkerCmd::SetGameManual(pid) => detector.set_manual(pid),
                            WorkerCmd::ResetSession => session_tracker.reset(),
                            WorkerCmd::RefreshBatteries => battery.trigger_refresh(),
                            WorkerCmd::SetAlertSettings {
                                threshold: t,
                                lang: l,
                            } => {
                                threshold = t;
                                lang = l;
                            }
                            WorkerCmd::Shutdown => shutdown = true,
                        };
                        handle_cmd(cmd);
                        while let Ok(extra) = cmd_rx.try_recv() {
                            handle_cmd(extra);
                        }
                        if shutdown {
                            break;
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
}

pub fn run() -> Result<(), String> {
    let screenshot = parse_screenshot_args();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Single-instance check (skip during screenshot verification runs)
        let instance_mutex = if screenshot.is_none() {
            let m = CreateMutexW(None, false, w!("Local\\PowerMonitorSingleInstance")).ok();
            if windows::Win32::Foundation::GetLastError()
                == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
            {
                if let Ok(existing) = FindWindowW(WINDOW_CLASS, None) {
                    if !existing.0.is_null() {
                        let _ = ShowWindow(existing, SW_RESTORE);
                        let _ = SetForegroundWindow(existing);
                    }
                }
                return Ok(());
            }
            m
        } else {
            None
        };

        let config = AppConfig::load();
        let lang = Lang::resolve(config.language);

        let d2d_factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| format!("DWriteCreateFactory: {e}"))?;
        let fonts = theme::Fonts::new(&dwrite_factory).map_err(|e| format!("Fonts: {e}"))?;

        let hinstance = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let icon = LoadIconW(hinstance, PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: WINDOW_CLASS,
            hCursor: cursor,
            hIcon: icon,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let (compact_init, init_w, init_h) = if let Some(ref sa) = screenshot {
            (sa.compact, sa.width, sa.height)
        } else if config.compact_mode {
            (
                true,
                compact::COMPACT_WIDTH as i32,
                compact::COMPACT_HEIGHT as i32,
            )
        } else {
            let (dw, dh) = default_dashboard_size(config.window_size);
            (false, dw, dh)
        };

        let style = if compact_init {
            WS_POPUP | WS_VISIBLE
        } else {
            WS_OVERLAPPEDWINDOW | WS_VISIBLE
        };
        let ex_style = if compact_init {
            WS_EX_TOPMOST
        } else {
            Default::default()
        };

        let mut win_rect = RECT {
            left: 0,
            top: 0,
            right: init_w,
            bottom: init_h,
        };
        if !compact_init && screenshot.is_none() {
            let _ = AdjustWindowRectEx(&mut win_rect, style, false, ex_style);
        }
        let create_w = win_rect.right - win_rect.left;
        let create_h = win_rect.bottom - win_rect.top;

        let (pos_x, pos_y) = if let Some((cx, cy)) = config.compact_pos.filter(|_| compact_init) {
            (cx, cy)
        } else if screenshot.is_some() {
            (0, 0)
        } else {
            let _ = WS_MINIMIZEBOX;
            (80, 40)
        };

        let hwnd = CreateWindowExW(
            ex_style,
            WINDOW_CLASS,
            w!("PowerMonitor"),
            style,
            pos_x,
            pos_y,
            create_w,
            create_h,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let (worker_tx, worker_rx) = crossbeam_channel::unbounded();
        let latest_update: Arc<Mutex<Option<TelemetryUpdate>>> = Arc::new(Mutex::new(None));
        let threshold = config.clamped_threshold();

        let view = UiViewState {
            lang,
            tab: UiTab::Live,
            popover: if screenshot.as_ref().is_some_and(|s| s.optimize_popover) {
                Popover::Optimize
            } else {
                Popover::None
            },
            compact_mode: compact_init,
            low_battery_threshold: threshold,
            hw: HardwareSnapshot::default(),
            history: TelemetryHistory::default(),
            split: ResourceSplit::default(),
            processes: Vec::new(),
            session: None,
            active_session_duration: None,
            devices: Vec::new(),
            optimize_plan: Vec::new(),
            optimize_options: OptimizeOptions::default(),
            optimizer_active: false,
            confirm_kill_key: None,
            confirm_kill_at: None,
            status_banner: None,
            status_banner_until: None,
            hover_pos: None,
        };

        let shared = Arc::new(Mutex::new(SharedApp {
            hwnd,
            config,
            view,
            optimizer: GameOptimizer::default(),
            worker_tx: worker_tx.clone(),
            latest_update: latest_update.clone(),
            d2d_factory,
            dwrite_factory,
            fonts,
            rt: None,
            hits: Vec::new(),
            last_window_rect: None,
            screenshot,
            ticks: 0,
            instance_mutex,
        }));

        *APP_STATE.lock() = Some(shared);

        spawn_telemetry_worker(hwnd.0 as isize, worker_rx, latest_update, threshold, lang);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = InvalidateRect(hwnd, None, false);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = worker_tx.send(WorkerCmd::Shutdown);

        // Restore priorities / power scheme on clean exit
        if let Some(app_arc) = APP_STATE.lock().take() {
            let mut app = app_arc.lock();
            app.optimizer.restore();
            if !app.view.compact_mode && app.screenshot.is_none() {
                let mut r = RECT::default();
                if GetWindowRect(app.hwnd, &mut r).is_ok() {
                    let _ = GetCurrentProcess();
                    let w = r.right - r.left;
                    let h = r.bottom - r.top;
                    if w >= 360 && h >= 420 {
                        app.config.window_size = Some((w, h));
                        app.config.save();
                    }
                }
            }
        }
    }

    Ok(())
}

fn default_dashboard_size(saved: Option<(i32, i32)>) -> (i32, i32) {
    if let Some((w, h)) = saved {
        return (w.clamp(420, 1920), h.clamp(480, 1920));
    }
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let mw = mi.rcWork.right - mi.rcWork.left;
            let mh = mi.rcWork.bottom - mi.rcWork.top;
            if mh > mw {
                return ((mw as f32 * 0.88) as i32, (mh as f32 * 0.84) as i32);
            }
            return (1040.min(mw - 40), 700.min(mh - 40));
        }
    }
    (1020, 700)
}

impl SharedApp {
    fn apply_worker_update(&mut self) {
        let Some(upd) = self.latest_update.lock().take() else {
            return;
        };
        self.ticks = self.ticks.saturating_add(1);

        let had_game = self.view.split.game.is_some();
        if had_game && upd.split.game.is_none() && self.optimizer.is_active() {
            self.optimizer.restore();
            self.view.optimizer_active = false;
            self.set_banner(strings(self.view.lang).opt_restored);
        }

        self.view.hw = upd.hw;
        self.view.history = upd.history;
        self.view.split = upd.split;
        self.view.processes = upd.processes;
        self.view.session = upd.session;
        self.view.active_session_duration = upd.active_session_duration;
        self.view.devices = upd.devices;

        if self.view.popover == Popover::Optimize {
            self.refresh_optimize_plan();
        }

        if let Some(at) = self.view.confirm_kill_at {
            if at.elapsed() >= Duration::from_secs(4) {
                self.view.confirm_kill_key = None;
                self.view.confirm_kill_at = None;
            }
        }
        if let Some(until) = self.view.status_banner_until {
            if Instant::now() >= until {
                self.view.status_banner = None;
                self.view.status_banner_until = None;
            }
        }
    }

    fn refresh_optimize_plan(&mut self) {
        let empty = std::collections::HashSet::new();
        let (game_pids, game_path) = match self.view.split.game {
            Some(ref g) => (&g.group_pids, g.exe_path.as_str()),
            None => (&empty, ""),
        };
        let prev_selected: std::collections::HashMap<String, bool> = self
            .view
            .optimize_plan
            .iter()
            .map(|c| (c.group_name.clone(), c.selected))
            .collect();
        let mut plan = GameOptimizer::build_plan(&self.view.processes, game_pids, game_path);
        for c in &mut plan {
            if let Some(&sel) = prev_selected.get(&c.group_name) {
                c.selected = sel;
            }
        }
        self.view.optimize_plan = plan;
    }

    fn set_banner(&mut self, text: impl Into<String>) {
        self.view.status_banner = Some(text.into());
        self.view.status_banner_until = Some(Instant::now() + Duration::from_secs(5));
    }

    fn ensure_render_target(&mut self) -> Option<ID2D1HwndRenderTarget> {
        if let Some(ref rt) = self.rt {
            return Some(rt.clone());
        }
        unsafe {
            let mut rect = RECT::default();
            if GetClientRect(self.hwnd, &mut rect).is_err() {
                return None;
            }
            let width = (rect.right - rect.left).max(1) as u32;
            let height = (rect.bottom - rect.top).max(1) as u32;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U { width, height },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self
                .d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .ok()?;
            self.rt = Some(rt.clone());
            Some(rt)
        }
    }

    fn render(&mut self) {
        let Some(rt) = self.ensure_render_target() else {
            return;
        };
        unsafe {
            let mut rect = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rect);
            let px_w = (rect.right - rect.left).max(1) as f32;
            let px_h = (rect.bottom - rect.top).max(1) as f32;
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            rt.SetDpi(dpi, dpi);
            let dip_w = px_w / scale;
            let dip_h = px_h / scale;

            self.hits.clear();
            rt.BeginDraw();
            if self.view.compact_mode {
                compact::render_compact(&rt, &self.fonts, &self.view, dip_w, dip_h, &mut self.hits);
            } else {
                renderer::render_dashboard(
                    &self.d2d_factory,
                    &self.dwrite_factory,
                    &rt,
                    &self.fonts,
                    &self.view,
                    dip_w,
                    dip_h,
                    &mut self.hits,
                );
            }
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
        }
    }

    fn toggle_compact(&mut self, open_optimize: bool) -> PostClickAction {
        let entering = !self.view.compact_mode;
        let post = unsafe {
            if entering {
                let mut r = RECT::default();
                if GetWindowRect(self.hwnd, &mut r).is_ok() {
                    self.last_window_rect = Some((r.right - r.left, r.bottom - r.top));
                    self.config.window_size = self.last_window_rect;
                }
                self.view.compact_mode = true;
                self.view.popover = Popover::None;
                let dpi = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0;
                let w = (compact::COMPACT_WIDTH * dpi).round() as i32;
                let h = (compact::COMPACT_HEIGHT * dpi).round() as i32;
                let (x, y) = self.config.compact_pos.unwrap_or((40, 40));
                PostClickAction::ApplyWindowMode {
                    hwnd: self.hwnd,
                    style: WS_POPUP | WS_VISIBLE,
                    ex_style: WS_EX_TOPMOST,
                    insert_after: HWND(-1isize as *mut _),
                    x,
                    y,
                    w,
                    h,
                    flags: SWP_FRAMECHANGED,
                }
            } else {
                let mut r = RECT::default();
                if GetWindowRect(self.hwnd, &mut r).is_ok() {
                    self.config.compact_pos = Some((r.left, r.top));
                }
                self.view.compact_mode = false;
                if open_optimize {
                    self.refresh_optimize_plan();
                    self.view.popover = Popover::Optimize;
                }
                let (dw, dh) = self
                    .last_window_rect
                    .unwrap_or_else(|| default_dashboard_size(self.config.window_size));
                PostClickAction::ApplyWindowMode {
                    hwnd: self.hwnd,
                    style: WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    ex_style: WINDOW_EX_STYLE(0),
                    insert_after: HWND(-2isize as *mut _),
                    x: 80,
                    y: 40,
                    w: dw,
                    h: dh,
                    flags: SWP_FRAMECHANGED | SWP_NOZORDER,
                }
            }
        };
        self.config.compact_mode = self.view.compact_mode;
        self.config.save();
        post
    }

    fn handle_click(&mut self, dip_x: f32, dip_y: f32) -> PostClickAction {
        let mut chosen = None;
        for zone in self.hits.iter().rev() {
            if dip_x >= zone.rect.left
                && dip_x <= zone.rect.right
                && dip_y >= zone.rect.top
                && dip_y <= zone.rect.bottom
            {
                chosen = Some(zone.action.clone());
                break;
            }
        }

        let Some(action) = chosen else {
            return PostClickAction::None;
        };

        let mut post = PostClickAction::None;
        match action {
            HitAction::Noop => {}
            HitAction::ToggleLang => {
                self.view.lang = self.view.lang.toggled();
                self.config.language = self.view.lang.to_setting();
                self.config.save();
                let _ = self.worker_tx.send(WorkerCmd::SetAlertSettings {
                    threshold: self.view.low_battery_threshold,
                    lang: self.view.lang,
                });
            }
            HitAction::ToggleCompact => post = self.toggle_compact(false),
            HitAction::OpenOptimizeFromCompact => post = self.toggle_compact(true),
            HitAction::SetTab(tab) => self.view.tab = tab,
            HitAction::TogglePopover(p) => {
                if self.view.popover == p {
                    self.view.popover = Popover::None;
                } else {
                    if p == Popover::Optimize {
                        self.refresh_optimize_plan();
                    }
                    self.view.popover = p;
                }
            }
            HitAction::ClosePopover => self.view.popover = Popover::None,
            HitAction::SelectGameAuto => {
                let _ = self.worker_tx.send(WorkerCmd::SetGameAuto);
                self.view.popover = Popover::None;
            }
            HitAction::SelectGameManual(pid) => {
                let _ = self.worker_tx.send(WorkerCmd::SetGameManual(pid));
                self.view.popover = Popover::None;
            }
            HitAction::SetThreshold(val) => {
                self.view.low_battery_threshold = val;
                self.config.set_threshold(val);
                self.config.save();
                let _ = self.worker_tx.send(WorkerCmd::SetAlertSettings {
                    threshold: val,
                    lang: self.view.lang,
                });
                self.view.popover = Popover::None;
            }
            HitAction::RefreshBatteries => {
                let _ = self.worker_tx.send(WorkerCmd::RefreshBatteries);
            }
            HitAction::ResetSession => {
                let _ = self.worker_tx.send(WorkerCmd::ResetSession);
                self.view.session = None;
            }
            HitAction::KillProcessGroup { key, name, pids } => {
                if self.view.confirm_kill_key.as_deref() == Some(key.as_str()) {
                    for pid in pids {
                        let _ = terminate_process_safe(pid, &name);
                    }
                    self.view.confirm_kill_key = None;
                    self.view.confirm_kill_at = None;
                    let _ = self.worker_tx.send(WorkerCmd::RefreshNow);
                } else {
                    self.view.confirm_kill_key = Some(key);
                    self.view.confirm_kill_at = Some(Instant::now());
                }
            }
            HitAction::ToggleOptimizeCandidate(idx) => {
                if let Some(c) = self.view.optimize_plan.get_mut(idx) {
                    c.selected = !c.selected;
                }
            }
            HitAction::ToggleOptBoostPriority => {
                self.view.optimize_options.boost_priority =
                    !self.view.optimize_options.boost_priority;
            }
            HitAction::ToggleOptTrimRam => {
                self.view.optimize_options.trim_ram = !self.view.optimize_options.trim_ram;
            }
            HitAction::ToggleOptHighPerf => {
                self.view.optimize_options.high_perf_power =
                    !self.view.optimize_options.high_perf_power;
            }
            HitAction::ApplyOptimization => {
                let empty = std::collections::HashSet::new();
                let (game_pid, game_pids) = match self.view.split.game {
                    Some(ref g) => (Some(g.pid), &g.group_pids),
                    None => (None, &empty),
                };
                let res = self.optimizer.apply(
                    &self.view.optimize_plan,
                    &self.view.processes,
                    game_pid,
                    game_pids,
                    &self.view.optimize_options,
                );
                self.view.optimizer_active = self.optimizer.is_active();
                self.view.popover = Popover::None;
                let s = strings(self.view.lang);
                self.set_banner(format!(
                    "{}: {} proc, ~{}",
                    s.opt_done_prefix,
                    res.closed_processes,
                    theme::fmt_mb_or_gb(res.estimated_ram_freed)
                ));
                let _ = self.worker_tx.send(WorkerCmd::RefreshNow);
            }
            HitAction::RestoreOptimization => {
                self.optimizer.restore();
                self.view.optimizer_active = false;
                self.set_banner(strings(self.view.lang).opt_restored);
            }
            HitAction::RelaunchAsAdmin => {
                if let Ok(exe) = std::env::current_exe() {
                    return PostClickAction::RelaunchAsAdmin {
                        hwnd: self.hwnd,
                        exe,
                        released_mutex: self.instance_mutex.take(),
                    };
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
        post
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            if let Some(app_arc) = get_app() {
                if let Some(mut app) = app_arc.try_lock() {
                    app.render();
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(app_arc) = get_app() {
                if let Some(app) = app_arc.try_lock() {
                    if let Some(ref rt) = app.rt {
                        let w = (lparam.0 & 0xFFFF) as u32;
                        let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                        if w > 0 && h > 0 {
                            let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                        }
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_APP_TELEMETRY => {
            if let Some(app_arc) = get_app() {
                let mut should_exit = false;
                if let Some(mut app) = app_arc.try_lock() {
                    app.apply_worker_update();
                    app.render();
                    if app.ticks >= 3 {
                        if let Some(sa) = app.screenshot.take() {
                            let _ = capture::capture_hwnd_to_png(hwnd, &sa.out_path);
                            should_exit = true;
                        }
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
                if should_exit {
                    PostQuitMessage(0);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / dpi;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / dpi;
            if let Some(app_arc) = get_app() {
                if let Some(mut app) = app_arc.try_lock() {
                    app.view.hover_pos = Some((x, y));
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            let _ = TrackMouseEvent;
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / dpi;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / dpi;
            if let Some(app_arc) = get_app() {
                let post = app_arc.lock().handle_click(x, y);
                match post {
                    PostClickAction::None => {}
                    PostClickAction::RelaunchAsAdmin {
                        hwnd,
                        exe,
                        released_mutex,
                    } => {
                        if let Some(m) = released_mutex {
                            let _ = CloseHandle(m);
                        }
                        use std::os::windows::ffi::OsStrExt;
                        let wide_exe: Vec<u16> = exe
                            .as_os_str()
                            .encode_wide()
                            .chain(std::iter::once(0))
                            .collect();
                        let res = ShellExecuteW(
                            hwnd,
                            w!("runas"),
                            PCWSTR(wide_exe.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                        if (res.0 as isize) > 32 {
                            PostQuitMessage(0);
                        } else if let Some(mut app) = app_arc.try_lock() {
                            app.instance_mutex =
                                CreateMutexW(None, false, w!("Local\\PowerMonitorSingleInstance"))
                                    .ok();
                        }
                    }
                    PostClickAction::ApplyWindowMode {
                        hwnd,
                        style,
                        ex_style,
                        insert_after,
                        x,
                        y,
                        w,
                        h,
                        flags,
                    } => {
                        let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style.0 as isize);
                        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style.0 as isize);
                        let _ = SetWindowPos(hwnd, insert_after, x, y, w, h, flags);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let default = DefWindowProcW(hwnd, msg, wparam, lparam);
            if default.0 == HTCLIENT as isize {
                if let Some(app_arc) = get_app() {
                    if let Some(app) = app_arc.try_lock() {
                        if app.view.compact_mode {
                            let screen_x = (lparam.0 & 0xFFFF) as i16;
                            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16;
                            let mut pt = POINT {
                                x: screen_x as i32,
                                y: screen_y as i32,
                            };
                            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                            let dx = pt.x as f32 / dpi;
                            let dy = pt.y as f32 / dpi;
                            let over_btn = app.hits.iter().any(|z| {
                                dx >= z.rect.left
                                    && dx <= z.rect.right
                                    && dy >= z.rect.top
                                    && dy <= z.rect.bottom
                            });
                            if !over_btn {
                                return LRESULT(HTCAPTION as isize);
                            }
                        }
                    }
                }
            }
            default
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
