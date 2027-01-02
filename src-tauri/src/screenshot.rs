use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use base64::{engine::general_purpose::STANDARD, Engine};
use lumo_core::accounts;
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use windows::core::BOOL;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands::AppState;

static APP: OnceLock<AppHandle> = OnceLock::new();
static PIN_ID: AtomicU64 = AtomicU64::new(0);
const HOTKEY_ID: i32 = 0x4c01;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub image: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub windows: Vec<WindowRect>,
}

#[derive(Clone, Serialize)]
pub struct WindowRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    enabled: bool,
    shortcut: String,
    registered: bool,
    directory: String,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Pin {
    image: String,
    width: u32,
    height: u32,
}

pub struct ScreenshotState {
    hotkey_id: AtomicI32,
    recording: AtomicBool,
    capture: Mutex<Option<Capture>>,
    config: Mutex<Config>,
    pins: Mutex<HashMap<String, Pin>>,
    active: AtomicBool,
}

unsafe extern "system" fn hotkey_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_HOTKEY && (wp.0 == HOTKEY_ID as usize || wp.0 == (HOTKEY_ID + 1) as usize) {
        if let Some(app) = APP.get() {
            if app
                .state::<ScreenshotState>()
                .recording
                .load(Ordering::Relaxed)
            {
                return LRESULT(0);
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = screenshot_start(app.clone()).await {
                    crate::transfer::notify(&app, "流光 · 截图失败", &error);
                }
            });
        }
        return LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

pub fn init(app: &AppHandle) -> Result<(), String> {
    let core = &app.state::<AppState>().core;
    let shortcut =
        accounts::get_setting(&core.db, "screenshotShortcut").unwrap_or_else(|| "F1".into());
    let directory = accounts::get_setting(&core.db, "screenshotDirectory").unwrap_or_else(|| {
        dirs::picture_dir()
            .unwrap_or_else(|| core.paths.data_dir.clone())
            .join("LumoLink")
            .join("Screenshots")
            .to_string_lossy()
            .into_owned()
    });
    let win = app.get_webview_window("main").unwrap();
    let hwnd = win.hwnd().map_err(|e| e.to_string())?;
    APP.set(app.clone())
        .map_err(|_| "截图服务已经初始化".to_string())?;
    unsafe {
        SetWindowSubclass(hwnd, Some(hotkey_proc), HOTKEY_ID as usize, 0)
            .ok()
            .map_err(|e| e.to_string())?;
    }
    let enabled = accounts::get_setting(&core.db, "screenshotEnabled").as_deref() == Some("1");
    let registration = if enabled {
        register_hotkey(hwnd, HOTKEY_ID, &shortcut)
    } else {
        Ok(())
    };
    app.manage(ScreenshotState {
        hotkey_id: AtomicI32::new(HOTKEY_ID),
        recording: AtomicBool::new(false),
        capture: Mutex::new(None),
        pins: Mutex::new(HashMap::new()),
        active: AtomicBool::new(false),
        config: Mutex::new(Config {
            enabled,
            shortcut,
            directory,
            registered: enabled && registration.is_ok(),
            error: registration.err(),
        }),
    });
    Ok(())
}

fn parse_shortcut(text: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        match part {
            "Ctrl" => modifiers |= MOD_CONTROL,
            "Alt" => modifiers |= MOD_ALT,
            "Shift" => modifiers |= MOD_SHIFT,
            "Win" => modifiers |= MOD_WIN,
            other => {
                if key.is_some() {
                    return Err("快捷键只能包含一个主按键".into());
                }
                key = Some(
                    if let Some(number) = other
                        .strip_prefix('F')
                        .and_then(|s| s.parse::<u32>().ok())
                        .filter(|n| (1..=24).contains(n))
                    {
                        0x70 + number - 1
                    } else if other.len() == 1 && other.as_bytes()[0].is_ascii_alphanumeric() {
                        other.as_bytes()[0].to_ascii_uppercase() as u32
                    } else if other == "PrintScreen" {
                        0x2c
                    } else {
                        return Err("请使用 F1–F24、字母、数字或 PrintScreen，可搭配 Ctrl / Alt / Shift / Win".into());
                    },
                );
            }
        }
    }
    key.map(|key| (modifiers, key))
        .ok_or_else(|| "请选择快捷键".into())
}

#[tauri::command]
pub fn screenshot_config(state: State<'_, ScreenshotState>) -> Config {
    state.config.lock().unwrap().clone()
}

fn register_hotkey(hwnd: HWND, id: i32, shortcut: &str) -> Result<(), String> {
    let (mods, key) = parse_shortcut(shortcut)?;
    unsafe { RegisterHotKey(Some(hwnd), id, mods | MOD_NOREPEAT, key) }
        .map_err(|_| "快捷键已被其他程序占用，请选择其他快捷键".to_string())
}

async fn change_config(
    app: AppHandle,
    change: impl FnOnce(&AppHandle, &ScreenshotState, &mut Config, HWND) -> Result<(), String>
        + Send
        + 'static,
) -> Result<Config, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let state = handle.state::<ScreenshotState>();
        let mut cfg = state.config.lock().unwrap();
        let result = handle
            .get_webview_window("main")
            .unwrap()
            .hwnd()
            .map_err(|e| e.to_string())
            .and_then(|hwnd| change(&handle, &state, &mut cfg, hwnd))
            .map(|()| cfg.clone());
        if let Ok(config) = &result {
            let _ = handle.emit("screenshot-config-changed", config);
        }
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn screenshot_set_enabled(app: AppHandle, enabled: bool) -> Result<Config, String> {
    change_config(app, move |app, state, cfg, hwnd| {
        if cfg.enabled == enabled && (!enabled || cfg.registered) {
            return Ok(());
        }
        let id = state.hotkey_id.load(Ordering::Relaxed);
        if enabled {
            register_hotkey(hwnd, id, &cfg.shortcut)?;
        }
        if let Err(e) = accounts::set_setting(
            &app.state::<AppState>().core.db,
            "screenshotEnabled",
            if enabled { "1" } else { "0" },
        ) {
            if enabled {
                unsafe {
                    let _ = UnregisterHotKey(Some(hwnd), id);
                }
            }
            return Err(e.to_string());
        }
        if !enabled && cfg.registered {
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), id);
            }
        }
        cfg.enabled = enabled;
        cfg.registered = enabled;
        cfg.error = None;
        state.recording.store(false, Ordering::Relaxed);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn screenshot_record_shortcut(app: AppHandle, recording: bool) -> Result<Config, String> {
    change_config(app, move |_, state, cfg, hwnd| {
        let id = state.hotkey_id.load(Ordering::Relaxed);
        if recording && cfg.registered {
            unsafe {
                UnregisterHotKey(Some(hwnd), id).map_err(|e| e.to_string())?;
            }
            cfg.registered = false;
        } else if !recording && cfg.enabled && !cfg.registered {
            register_hotkey(hwnd, id, &cfg.shortcut)?;
            cfg.registered = true;
            cfg.error = None;
        }
        state.recording.store(recording, Ordering::Relaxed);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn screenshot_save_directory(state: State<'_, ScreenshotState>) -> Result<String, String> {
    let directory = state.config.lock().unwrap().directory.clone();
    std::fs::create_dir_all(&directory).map_err(|e| format!("无法创建截图保存目录：{e}"))?;
    Ok(directory)
}

#[tauri::command]
pub async fn screenshot_set_shortcut(app: AppHandle, shortcut: String) -> Result<Config, String> {
    parse_shortcut(&shortcut)?;
    change_config(app, move |handle, state, cfg, hwnd| {
        if cfg.shortcut == shortcut && cfg.registered {
            state.recording.store(false, Ordering::Relaxed);
            return Ok(());
        }
        unsafe {
            let old_id = state.hotkey_id.load(Ordering::Relaxed);
            let new_id = if old_id == HOTKEY_ID {
                HOTKEY_ID + 1
            } else {
                HOTKEY_ID
            };
            // Keep the current binding until the new shortcut is registered and saved.
            if cfg.enabled {
                register_hotkey(hwnd, new_id, &shortcut)?;
            }
            if let Err(error) = accounts::set_setting(
                &handle.state::<AppState>().core.db,
                "screenshotShortcut",
                &shortcut,
            ) {
                if cfg.enabled {
                    let _ = UnregisterHotKey(Some(hwnd), new_id);
                }
                return Err(error.to_string());
            }
            if cfg.registered {
                let _ = UnregisterHotKey(Some(hwnd), old_id);
            }
            state.hotkey_id.store(new_id, Ordering::Relaxed);
        }
        cfg.shortcut = shortcut;
        cfg.registered = cfg.enabled;
        cfg.error = None;
        state.recording.store(false, Ordering::Relaxed);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn screenshot_set_directory(
    directory: String,
    state: State<'_, ScreenshotState>,
    core: State<'_, AppState>,
) -> Result<Config, String> {
    let path = std::path::Path::new(&directory);
    if !path.is_dir() {
        return Err("请选择存在的文件夹".into());
    }
    accounts::set_setting(&core.core.db, "screenshotDirectory", &directory)
        .map_err(|e| e.to_string())?;
    let mut cfg = state.config.lock().unwrap();
    cfg.directory = directory;
    Ok(cfg.clone())
}

unsafe extern "system" fn collect_window(hwnd: HWND, lp: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
        let mut cloaked = 0u32;
        let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
            &mut cloaked as *mut _ as _,
            4,
        );
        let mut rect = RECT::default();
        if cloaked == 0
            && GetWindowRect(hwnd, &mut rect).is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            let list = &mut *(lp.0 as *mut Vec<WindowRect>);
            list.push(WindowRect {
                x: rect.left,
                y: rect.top,
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
            });
        }
    }
    BOOL(1)
}

fn desktop_capture() -> Result<Capture, String> {
    unsafe {
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (width, height) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("无法获取桌面画面".into());
        }
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if dc.is_invalid() || bitmap.is_invalid() {
            if !dc.is_invalid() {
                let _ = DeleteDC(dc);
            }
            if !bitmap.is_invalid() {
                let _ = DeleteObject(bitmap.into());
            }
            ReleaseDC(None, screen);
            return Err("无法创建截图缓冲区".into());
        }
        let old = SelectObject(dc, bitmap.into());
        let copied = BitBlt(
            dc,
            0,
            0,
            width,
            height,
            Some(screen),
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        );
        SelectObject(dc, old);
        let mut bytes = vec![0u8; width as usize * height as usize * 4];
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let lines = if copied.is_ok() {
            GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                Some(bytes.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        copied.map_err(|e| format!("截取桌面失败：{e}"))?;
        if lines != height {
            return Err("读取截图失败".into());
        }
        for pixel in bytes.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let image = image::RgbaImage::from_raw(width as u32, height as u32, bytes).unwrap();
        let mut png = Cursor::new(Vec::new());
        image
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let mut windows = Vec::<WindowRect>::new();
        EnumWindows(
            Some(collect_window),
            LPARAM(&mut windows as *mut _ as isize),
        )
        .map_err(|e| e.to_string())?;
        Ok(Capture {
            image: STANDARD.encode(png.into_inner()),
            x,
            y,
            width: width as u32,
            height: height as u32,
            windows,
        })
    }
}

#[tauri::command]
pub async fn screenshot_start(app: AppHandle) -> Result<(), String> {
    let state = app.state::<ScreenshotState>();
    if !state.config.lock().unwrap().enabled {
        return Err("请先在设置中开启截图与贴图".into());
    }
    if state.active.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = async {
        let capture = tauri::async_runtime::spawn_blocking(desktop_capture)
            .await
            .map_err(|e| e.to_string())??;
        let (x, y, width, height) = (capture.x, capture.y, capture.width, capture.height);
        *state.capture.lock().unwrap() = Some(capture);
        let existing = app.get_webview_window("screenshot");
        let reused = existing.is_some();
        let win = if let Some(win) = existing {
            win
        } else {
            WebviewWindowBuilder::new(&app, "screenshot", WebviewUrl::App("index.html".into()))
                .additional_browser_args(crate::webview_browser_args(&app))
                .title("流光 · 截图")
                .decorations(false)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .zoom_hotkeys_enabled(false)
                .build()
                .map_err(|e| e.to_string())?
        };
        win.set_position(PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        win.set_size(PhysicalSize::new(width, height))
            .map_err(|e| e.to_string())?;
        if reused {
            win.emit("screenshot-new", ()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        state.active.store(false, Ordering::SeqCst);
        state.capture.lock().unwrap().take();
    }
    result
}

#[tauri::command]
pub fn screenshot_load(state: State<'_, ScreenshotState>) -> Option<Capture> {
    state.capture.lock().unwrap().clone()
}

#[tauri::command]
pub fn screenshot_ready(window: WebviewWindow) -> Result<(), String> {
    window
        .show()
        .and_then(|_| window.set_focus())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn screenshot_cancel(app: AppHandle, state: State<'_, ScreenshotState>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("screenshot") {
        win.hide().map_err(|e| e.to_string())?;
    }
    state.capture.lock().unwrap().take();
    state.active.store(false, Ordering::SeqCst);
    Ok(())
}

fn decode(data: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(data)
        .map_err(|e| format!("图片数据无效：{e}"))
}

fn copy_image(window: &WebviewWindow, bytes: &[u8]) -> Result<(), String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (width, height) = image.dimensions();
    let header = BITMAPINFOHEADER {
        biSize: 40,
        biWidth: width as i32,
        biHeight: height as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut dib = Vec::with_capacity(40 + (width * height * 4) as usize);
    unsafe {
        dib.extend_from_slice(std::slice::from_raw_parts(
            &header as *const _ as *const u8,
            40,
        ));
    }
    for y in (0..height).rev() {
        for x in 0..width {
            let p = image.get_pixel(x, y).0;
            dib.extend_from_slice(&[p[2], p[1], p[0], 0]);
        }
    }
    unsafe {
        OpenClipboard(Some(window.hwnd().map_err(|e| e.to_string())?))
            .map_err(|_| "剪贴板正被其他程序使用，请重试".to_string())?;
        let result = (|| {
            EmptyClipboard().map_err(|e| e.to_string())?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, dib.len()).map_err(|e| e.to_string())?;
            let dest = GlobalLock(memory);
            if dest.is_null() {
                let _ = windows::Win32::Foundation::GlobalFree(Some(memory));
                return Err("无法分配剪贴板内存".into());
            }
            std::ptr::copy_nonoverlapping(dib.as_ptr(), dest.cast(), dib.len());
            let _ = GlobalUnlock(memory);
            if let Err(error) = SetClipboardData(8, Some(HANDLE(memory.0))) {
                let _ = windows::Win32::Foundation::GlobalFree(Some(memory));
                return Err(error.to_string());
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

#[tauri::command]
pub async fn screenshot_copy(window: WebviewWindow, data: String) -> Result<(), String> {
    copy_image(&window, &decode(&data)?)
}

#[tauri::command]
pub async fn screenshot_save(data: String, path: String) -> Result<(), String> {
    let bytes = decode(&data)?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn screenshot_pin(app: AppHandle, data: String, x: i32, y: i32) -> Result<(), String> {
    let bytes = decode(&data)?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let label = format!("pin-{}", PIN_ID.fetch_add(1, Ordering::Relaxed));
    let monitor = app
        .monitor_from_point(x as f64, y as f64)
        .map_err(|e| e.to_string())?;
    let scale = monitor.as_ref().map_or(1., |m| m.scale_factor());
    let factor = monitor.as_ref().map_or(1., |m| {
        (m.work_area().size.width as f64 / image.width() as f64)
            .min(m.work_area().size.height as f64 / image.height() as f64)
            .min(1.)
    });
    let state = app.state::<ScreenshotState>();
    state.pins.lock().unwrap().insert(
        label.clone(),
        Pin {
            image: data,
            width: image.width(),
            height: image.height(),
        },
    );
    let result = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("index.html".into()))
        .additional_browser_args(crate::webview_browser_args(&app))
        .title("流光 · 桌面贴图")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .background_color(tauri::window::Color(7, 8, 12, 255))
        .inner_size(
            image.width() as f64 * factor / scale,
            image.height() as f64 * factor / scale,
        )
        .min_inner_size(80., 60.)
        .visible(false)
        .zoom_hotkeys_enabled(false)
        .build();
    match result {
        Ok(win) => {
            win.set_position(PhysicalPosition::new(x, y))
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            state.pins.lock().unwrap().remove(&label);
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub fn screenshot_pin_data(
    window: WebviewWindow,
    state: State<'_, ScreenshotState>,
) -> Result<Pin, String> {
    state
        .pins
        .lock()
        .unwrap()
        .get(window.label())
        .cloned()
        .ok_or_else(|| "贴图已关闭".into())
}

pub fn close_pin(app: &AppHandle, label: &str) {
    if let Some(state) = app.try_state::<ScreenshotState>() {
        state.pins.lock().unwrap().remove(label);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinSettings {
    top: bool,
    opacity: f64,
}

#[tauri::command]
pub fn screenshot_pin_settings(window: WebviewWindow, settings: PinSettings) -> Result<(), String> {
    if !settings.opacity.is_finite() || !(0.2..=1.).contains(&settings.opacity) {
        return Err("透明度应为 20%–100%".into());
    }
    window
        .set_always_on_top(settings.top)
        .map_err(|e| e.to_string())?;
    unsafe {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as i32);
        SetLayeredWindowAttributes(
            hwnd,
            windows::Win32::Foundation::COLORREF(0),
            (settings.opacity * 255.).round() as u8,
            LWA_ALPHA,
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_keys() {
        assert_eq!(parse_shortcut("F1").unwrap().1, 0x70);
        assert_eq!(parse_shortcut("Ctrl + Shift + F24").unwrap().1, 0x87);
        assert!(parse_shortcut("Ctrl + A + B").is_err());
        assert!(parse_shortcut("F25").is_err());
        assert!(parse_shortcut("Ctrl").is_err());
    }
}
