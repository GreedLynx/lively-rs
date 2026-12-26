#![windows_subsystem = "windows"]

mod config;
mod renderer;
mod sys_util;
mod video;
mod workerw;

use config::DisplayMode;
use windows_sys::Win32::UI::WindowsAndMessaging::{MF_POPUP, MessageBoxW, MB_ICONWARNING};

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetSystemMetrics, LoadIconW, PeekMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, CW_USEDEFAULT, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_QUIT, WM_RBUTTONUP,
    WM_SIZE, WNDCLASSW, WINDOWPOS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_OVERLAPPED, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE, HTTRANSPARENT,
    MA_NOACTIVATE, SWP_NOACTIVATE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST,
    WM_WINDOWPOSCHANGING,
};

extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> *mut c_void;
}

const APP_ICON: *const u16 = 1 as *const u16; // Resource ID in assets/lively-rs.rc
const WM_TRAYICON: u32 = WM_APP + 1;
const ID_TRAY_PAUSE: usize = 1001;
const ID_TRAY_RELOAD: usize = 1002;
const ID_TRAY_OPEN_FOLDER: usize = 1003;
const ID_TRAY_EXIT: usize = 1004;
const ID_TRAY_CHOOSE_WALLPAPER: usize = 1005;
const ID_TRAY_AUTOSTART: usize = 1006;
const DISPLAY_MODES: [(usize, DisplayMode, &str); 3] = [
    (1007, DisplayMode::Fit, "Fit"),
    (1008, DisplayMode::Fill, "Fill"),
    (1009, DisplayMode::Stretch, "Stretch"),
];

struct AppState {
    is_windowed: bool,
    paused: bool,
    display_mode: DisplayMode,
    requested_mode: Option<DisplayMode>,
    autostart_enabled: bool,
    choose_wallpaper_requested: bool,
    toggle_autostart_requested: bool,
    reload_requested: bool,
    open_folder_requested: bool,
    quit_requested: bool,
    explorer_restarted: bool,
    taskbar_created_msg: u32,
    pending_resize: Option<(u32, u32)>,
}

impl AppState {
    fn new(is_windowed: bool) -> Self {
        let taskbar_created_msg =
            unsafe { RegisterWindowMessageW(wide_str("TaskbarCreated").as_ptr()) };
        Self {
            is_windowed,
            paused: false,
            display_mode: DisplayMode::Stretch,
            requested_mode: None,
            autostart_enabled: sys_util::is_autostart_enabled(),
            choose_wallpaper_requested: false,
            toggle_autostart_requested: false,
            reload_requested: false,
            open_folder_requested: false,
            quit_requested: false,
            explorer_restarted: false,
            taskbar_created_msg,
            pending_resize: None,
        }
    }
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn resolve_base_dir() -> PathBuf {
    let exe = exe_dir();
    if exe.join("config.json").exists() || exe.join("assets").is_dir() {
        return exe;
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("config.json").exists() || cwd.join("assets").is_dir() {
            return cwd;
        }
    }
    exe
}

fn resolve_asset_path(base_dir: &Path, path_str: &str) -> PathBuf {
    let p = Path::new(path_str);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

enum ActiveRenderer {
    Video(video::VideoPlayer),
    Shader(renderer::Renderer),
}

impl ActiveRenderer {
    fn create(
        hwnd: HWND,
        hinstance: *mut c_void,
        width: u32,
        height: u32,
        base_dir: &Path,
        cfg: &config::Config,
    ) -> Result<Self, String> {
        if let Some(ref vid) = cfg.video {
            if !vid.is_empty() {
                let video_path = resolve_asset_path(base_dir, vid);
                if video_path.exists() {
                    match video::VideoPlayer::open(hwnd, &video_path) {
                        Ok(player) => {
                            let _ = std::fs::remove_file(base_dir.join("video-error.log"));
                            return Ok(Self::Video(player));
                        }
                        Err(e) => {
                            let _ = std::fs::write(base_dir.join("video-error.log"), &e);
                        }
                    }
                }
            }
        }
        let image_path = resolve_asset_path(base_dir, &cfg.image);
        let r = renderer::Renderer::new(hwnd, hinstance, width, height, &image_path)?;
        Ok(Self::Shader(r))
    }

    fn resize(&mut self, w: u32, h: u32) {
        if let Self::Shader(r) = self {
            r.resize(w, h);
        }
    }

    fn render(&mut self, elapsed: f32, mx: f32, my: f32, cfg: &config::Config) -> Result<(), String> {
        match self {
            Self::Video(v) => v.render_next_frame(cfg.display_mode.unwrap_or(DisplayMode::Stretch)),
            Self::Shader(r) => r.render(elapsed, mx, my, cfg),
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows_sys::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *mut AppState;

    match msg {
        WM_SIZE => {
            if !state_ptr.is_null() {
                let width = (lparam & 0xFFFF) as u32;
                let height = ((lparam >> 16) & 0xFFFF) as u32;
                if width > 0 && height > 0 {
                    (*state_ptr).pending_resize = Some((width, height));
                }
            }
            0
        }
        WM_TRAYICON => {
            let event = (lparam & 0xFFFF) as u32;
            if !state_ptr.is_null() && (event == WM_RBUTTONUP || event == WM_LBUTTONUP) {
                show_tray_menu(hwnd, (*state_ptr).paused, (*state_ptr).autostart_enabled,
                    (*state_ptr).display_mode);
            }
            0
        }
        WM_COMMAND => {
            if !state_ptr.is_null() {
                let id = wparam & 0xFFFF;
                match id {
                    ID_TRAY_CHOOSE_WALLPAPER => {
                        (*state_ptr).choose_wallpaper_requested = true;
                    }
                    ID_TRAY_AUTOSTART => {
                        (*state_ptr).toggle_autostart_requested = true;
                    }
                    ID_TRAY_PAUSE => {
                        (*state_ptr).paused = !(*state_ptr).paused;
                    }
                    ID_TRAY_RELOAD => {
                        (*state_ptr).reload_requested = true;
                    }
                    ID_TRAY_OPEN_FOLDER => {
                        (*state_ptr).open_folder_requested = true;
                    }
                    ID_TRAY_EXIT => {
                        (*state_ptr).quit_requested = true;
                        PostQuitMessage(0);
                    }
                    _ => {
                        if let Some(&(_, mode, _)) = DISPLAY_MODES.iter().find(|item| item.0 == id) {
                            (*state_ptr).requested_mode = Some(mode);
                        }
                    }
                }
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_WINDOWPOSCHANGING => {
            if !state_ptr.is_null() && !(*state_ptr).is_windowed {
                let wp = lparam as *mut WINDOWPOS;
                if !wp.is_null() {
                    (*wp).hwndInsertAfter = 1 as HWND;
                    (*wp).flags |= SWP_NOACTIVATE;
                }
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => {
            if !state_ptr.is_null()
                && (*state_ptr).taskbar_created_msg != 0
                && msg == (*state_ptr).taskbar_created_msg
            {
                (*state_ptr).explorer_restarted = true;
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe fn show_tray_menu(hwnd: HWND, paused: bool, autostart: bool, current: DisplayMode) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }

    let choose_label = wide_str("Choose Wallpaper...");
    let pause_label = wide_str(if paused { "Resume" } else { "Pause" });
    let reload_label = wide_str("Reload Config");
    let open_label = wide_str("Open Folder");
    let autostart_label = wide_str("Start with Windows");
    let exit_label = wide_str("Exit");

    let pause_flags = MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED };
    let autostart_flags = MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(menu, MF_STRING, ID_TRAY_CHOOSE_WALLPAPER, choose_label.as_ptr());
    let modes = CreatePopupMenu();
    if !modes.is_null() {
        for (id, mode, label) in DISPLAY_MODES {
            let flags = if mode == current { MF_CHECKED } else { MF_UNCHECKED };
            AppendMenuW(modes, MF_STRING | flags, id, wide_str(label).as_ptr());
        }
        if AppendMenuW(menu, MF_POPUP, modes as usize, wide_str("Display Mode").as_ptr()) == 0 {
            DestroyMenu(modes);
        }
    }
    AppendMenuW(menu, pause_flags, ID_TRAY_PAUSE, pause_label.as_ptr());
    AppendMenuW(menu, MF_STRING, ID_TRAY_RELOAD, reload_label.as_ptr());
    AppendMenuW(menu, MF_STRING, ID_TRAY_OPEN_FOLDER, open_label.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, autostart_flags, ID_TRAY_AUTOSTART, autostart_label.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, exit_label.as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
}

unsafe fn add_tray_icon(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = LoadIconW(GetModuleHandleW(null()), APP_ICON);

    let tip = wide_str("Lively-RS Wallpaper");
    let len = tip.len().min(nid.szTip.len());
    nid.szTip[..len].copy_from_slice(&tip[..len]);

    Shell_NotifyIconW(NIM_ADD, &nid);
    nid
}

unsafe fn remove_tray_icon(nid: &NOTIFYICONDATAW) {
    Shell_NotifyIconW(NIM_DELETE, nid);
}

unsafe fn create_app_window(
    title: &str,
    width: i32,
    height: i32,
    ex_style: u32,
    style: u32,
    state: *mut AppState,
) -> Option<HWND> {
    let hinstance = GetModuleHandleW(null());
    let class_name = wide_str("LivelyRsWindowClass");
    let window_title = wide_str(title);

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: LoadIconW(hinstance, APP_ICON),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };

    RegisterClassW(&wc);

    let hwnd = CreateWindowExW(
        ex_style,
        class_name.as_ptr(),
        window_title.as_ptr(),
        style,
        if style & WS_POPUP != 0 { 0 } else { CW_USEDEFAULT },
        if style & WS_POPUP != 0 { 0 } else { CW_USEDEFAULT },
        width,
        height,
        null_mut(),
        null_mut(),
        hinstance,
        null::<c_void>(),
    );

    if hwnd.is_null() {
        return None;
    }

    windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
        hwnd,
        windows_sys::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        state as isize,
    );

    Some(hwnd)
}

fn run_check(base_dir: &Path) -> Result<(), String> {
    let config_path = base_dir.join("config.json");
    let cfg = config::load_config(&config_path);

    let mut state = Box::new(AppState::new(true));
    let state_ptr = &mut *state as *mut AppState;

    let hwnd = unsafe {
        create_app_window("Lively-RS Check", 640, 360, 0, WS_OVERLAPPEDWINDOW, state_ptr)
    }
    .ok_or_else(|| "Failed to create hidden check window".to_string())?;

    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_HIDE);
    }

    let hinstance = unsafe { GetModuleHandleW(null()) };
    let mut active = ActiveRenderer::create(hwnd, hinstance, 640, 360, base_dir, &cfg)
        .map_err(|e| format!("ActiveRenderer::create failed: {e}"))?;
    if let Some(ref vid) = cfg.video {
        if !vid.is_empty() && resolve_asset_path(base_dir, vid).exists() && !matches!(active, ActiveRenderer::Video(_)) {
            return Err("Video configured and exists, but fell back to Shader (see video-error.log)".to_string());
        }
    }
    active.render(0.0, 0.5, 0.5, &cfg)?;
    active.render(0.033, 0.5, 0.5, &cfg)?;

    unsafe {
        DestroyWindow(hwnd);
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let is_windowed = args.iter().any(|a| a == "--windowed");
    let is_check = args.iter().any(|a| a == "--check");

    let base_dir = resolve_base_dir();

    if is_check {
        match run_check(&base_dir) {
            Ok(()) => std::process::exit(0),
            Err(err) => {
                let log_path = base_dir.join("check-error.log");
                let _ = std::fs::write(log_path, err);
                std::process::exit(1);
            }
        }
    }

    let _instance_mutex = if !is_windowed {
        let mutex_name = wide_str("Local\\LivelyRsWallpaperMutex");
        let handle = unsafe { CreateMutexW(null(), 0, mutex_name.as_ptr()) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return;
        }
        Some(handle)
    } else {
        None
    };

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let config_path = base_dir.join("config.json");
    let mut cfg = config::load_config(&config_path);

    let (width, height, ex_style, style) = if is_windowed {
        (1280u32, 720u32, 0u32, WS_OVERLAPPEDWINDOW | WS_VISIBLE)
    } else {
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
        (
            w,
            h,
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            WS_POPUP,
        )
    };

    let mut state = Box::new(AppState::new(is_windowed));
    let state_ptr = &mut *state as *mut AppState;

    let hwnd = unsafe {
        create_app_window(
            "Lively-RS",
            width as i32,
            height as i32,
            ex_style,
            style,
            state_ptr,
        )
    }
    .expect("Failed to create window");

    if !is_windowed {
        workerw::attach_to_desktop(hwnd, width as i32, height as i32);
    }

    let hinstance = unsafe { GetModuleHandleW(null()) };
    let mut active = ActiveRenderer::create(hwnd, hinstance, width, height, &base_dir, &cfg)
        .expect("Failed to initialize renderer");

    let (tray_hwnd, mut tray_icon) = if !is_windowed {
        let thwnd = unsafe {
            create_app_window("Lively-RS Tray", 0, 0, 0, WS_OVERLAPPED, state_ptr)
        }
        .expect("Failed to create tray helper window");
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(thwnd, SW_HIDE);
        }
        let nid = unsafe { add_tray_icon(thwnd) };
        (Some(thwnd), Some(nid))
    } else {
        (None, None)
    };

    let start_time = Instant::now();
    let mut last_fs_check = Instant::now() - Duration::from_millis(300);
    let mut last_bottom_check = Instant::now();
    let mut last_progman = workerw::current_progman();
    let mut cached_fs = false;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    let mut consecutive_render_errors: u32 = 0;
    let mut last_recovery_attempt = Instant::now() - Duration::from_secs(10);
    let render_err_log = base_dir.join("render-error.log");

    'main_loop: loop {
        state.display_mode = cfg.display_mode.unwrap_or(match &active {
            ActiveRenderer::Video(_) => DisplayMode::Stretch,
            ActiveRenderer::Shader(_) => DisplayMode::Fill,
        });
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_QUIT {
                break 'main_loop;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if state.quit_requested {
            break 'main_loop;
        }

        if let Some((w, h)) = state.pending_resize.take() {
            active.resize(w, h);
        }

        if state.choose_wallpaper_requested {
            state.choose_wallpaper_requested = false;
            let wallpapers_dir = base_dir.join("wallpapers");
            let picker_dir = if wallpapers_dir.is_dir() {
                wallpapers_dir.as_path()
            } else {
                base_dir.as_path()
            };
            if let Some(chosen) = sys_util::pick_wallpaper_file(tray_hwnd.unwrap_or(hwnd), picker_dir)
            {
                let mut candidate_cfg = cfg.clone();
                let stored = match chosen.strip_prefix(&base_dir) {
                    Ok(rel) => rel.to_string_lossy().to_string(),
                    Err(_) => chosen.to_string_lossy().to_string(),
                };
                let is_video = sys_util::is_video_extension(&chosen);
                if is_video {
                    candidate_cfg.video = Some(stored);
                } else {
                    candidate_cfg.video = None;
                    candidate_cfg.image = stored;
                }
                if let Ok(new_active) =
                    ActiveRenderer::create(hwnd, hinstance, width, height, &base_dir, &candidate_cfg)
                {
                    if !is_video || matches!(&new_active, ActiveRenderer::Video(_)) {
                        active = new_active;
                        cfg = candidate_cfg;
                        let _ = config::save_config(&config_path, &cfg);
                        consecutive_render_errors = 0;
                        let _ = std::fs::remove_file(&render_err_log);
                    }
                }
            }
        }

        if let Some(mode) = state.requested_mode.take() {
            cfg.display_mode = Some(mode);
            if let Err(err) = config::save_config(&config_path, &cfg) {
                unsafe {
                    MessageBoxW(tray_hwnd.unwrap_or(hwnd), wide_str(&err).as_ptr(),
                        wide_str("Lively-RS").as_ptr(), MB_ICONWARNING);
                }
            }
        }

        if state.toggle_autostart_requested {
            state.toggle_autostart_requested = false;
            let target = !state.autostart_enabled;
            if sys_util::set_autostart(target).is_ok() {
                state.autostart_enabled = target;
            } else {
                state.autostart_enabled = sys_util::is_autostart_enabled();
            }
        }

        if state.reload_requested {
            state.reload_requested = false;
            cfg = config::load_config(&config_path);
            if let Ok(new_active) =
                ActiveRenderer::create(hwnd, hinstance, width, height, &base_dir, &cfg)
            {
                active = new_active;
                consecutive_render_errors = 0;
                let _ = std::fs::remove_file(&render_err_log);
            }
        }

        if state.open_folder_requested {
            state.open_folder_requested = false;
            let op = wide_str("open");
            let dir_w = wide_str(&base_dir.to_string_lossy());
            unsafe {
                ShellExecuteW(
                    null_mut(),
                    op.as_ptr(),
                    dir_w.as_ptr(),
                    null(),
                    null(),
                    SW_SHOW as i32,
                );
            }
        }

        let fallback_duration = Duration::from_secs_f64(1.0 / cfg.fps.max(1) as f64);
        let frame_duration = match &active {
            ActiveRenderer::Video(v) => v.frame_duration().unwrap_or(fallback_duration),
            ActiveRenderer::Shader(_) => fallback_duration,
        };

        let now = Instant::now();
        if !is_windowed && now.duration_since(last_bottom_check) >= Duration::from_secs(2) {
            let cur_progman = workerw::current_progman();
            if !cur_progman.is_null() && cur_progman != last_progman {
                state.explorer_restarted = true;
            }
            workerw::keep_at_bottom(hwnd);
            last_bottom_check = now;
        }
        if !is_windowed && state.explorer_restarted {
            state.explorer_restarted = false;
            let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
            let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
            workerw::attach_to_desktop(hwnd, w as i32, h as i32);
            last_progman = workerw::current_progman();
            if let Some(thwnd) = tray_hwnd {
                tray_icon = Some(unsafe { add_tray_icon(thwnd) });
            }
        }
        if cfg.pause_on_fullscreen && now.duration_since(last_fs_check) >= Duration::from_millis(300)
        {
            cached_fs = workerw::is_foreground_fullscreen(hwnd);
            last_fs_check = now;
        } else if !cfg.pause_on_fullscreen {
            cached_fs = false;
        }

        let should_pause = state.paused || cached_fs;

        if should_pause {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }

        let frame_start = Instant::now();
        let elapsed = start_time.elapsed().as_secs_f32();

        let (mx, my) = if cfg.mouse_parallax {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            let nx = (pt.x as f32 / width.max(1) as f32).clamp(0.0, 1.0);
            let ny = (pt.y as f32 / height.max(1) as f32).clamp(0.0, 1.0);
            (nx, ny)
        } else {
            (0.5, 0.5)
        };

        match active.render(elapsed, mx, my, &cfg) {
            Ok(()) => {
                if consecutive_render_errors > 0 {
                    consecutive_render_errors = 0;
                    let _ = std::fs::remove_file(&render_err_log);
                }
            }
            Err(err) => {
                consecutive_render_errors = consecutive_render_errors.saturating_add(1);
                if consecutive_render_errors == 5 {
                    let _ = std::fs::write(&render_err_log, &err);
                }
                if consecutive_render_errors >= 5
                    && now.duration_since(last_recovery_attempt) >= Duration::from_secs(5)
                {
                    last_recovery_attempt = now;
                    if let Ok(new_active) =
                        ActiveRenderer::create(hwnd, hinstance, width, height, &base_dir, &cfg)
                    {
                        active = new_active;
                        consecutive_render_errors = 0;
                        let _ = std::fs::remove_file(&render_err_log);
                    }
                }
            }
        }

        let render_time = frame_start.elapsed();
        if render_time < frame_duration {
            std::thread::sleep(frame_duration - render_time);
        }
    }

    if let Some(ref nid) = tray_icon {
        unsafe { remove_tray_icon(nid) };
    }
    if let Some(thwnd) = tray_hwnd {
        unsafe { DestroyWindow(thwnd) };
    }

    if !is_windowed {
        workerw::refresh_desktop();
    }
}
