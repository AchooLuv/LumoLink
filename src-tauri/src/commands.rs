use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lumo_core::{accounts, catalog, dav, media, recipe, video, Core};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

pub struct AppState {
    pub core: Arc<Core>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    Ask,
    Tray,
    Quit,
}

impl CloseAction {
    pub fn parse(s: &str) -> Self {
        match s {
            "tray" => Self::Tray,
            "quit" => Self::Quit,
            _ => Self::Ask,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Tray => "tray",
            Self::Quit => "quit",
        }
    }
}

pub struct CloseState {
    pub action: Mutex<CloseAction>,
    pub quitting: AtomicBool,
}

impl CloseState {
    pub fn load(db: &lumo_core::db::Db) -> Self {
        let action = accounts::get_setting(db, "closeAction")
            .map(|v| CloseAction::parse(&v))
            .unwrap_or(CloseAction::Ask);
        Self {
            action: Mutex::new(action),
            quitting: AtomicBool::new(false),
        }
    }
}

#[tauri::command]
pub fn get_close_action(close: State<'_, CloseState>) -> String {
    close.action.lock().unwrap().as_str().to_string()
}

#[tauri::command]
pub fn set_close_action(
    state: State<'_, AppState>,
    close: State<'_, CloseState>,
    action: String,
) -> Result<String, String> {
    let a = CloseAction::parse(&action);
    *close.action.lock().unwrap() = a;
    accounts::set_setting(&state.core.db, "closeAction", a.as_str()).map_err(|e| e.to_string())?;
    Ok(a.as_str().to_string())
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable().map_err(|e| e.to_string())?;
    } else {
        launcher.disable().map_err(|e| e.to_string())?;
    }
    launcher.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_window(
    app: AppHandle,
    close: State<'_, CloseState>,
    action: String,
    remember: bool,
) -> Result<(), String> {
    let a = CloseAction::parse(&action);
    if remember {
        *close.action.lock().unwrap() = a;
        let state = app.state::<AppState>();
        let _ = accounts::set_setting(&state.core.db, "closeAction", a.as_str());
    }
    match a {
        CloseAction::Quit => {
            close.quitting.store(true, Ordering::SeqCst);
            crate::player::shutdown(&app);
            app.exit(0);
        }
        _ => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.hide();
            }
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub http_port: u16,
    pub http_token: String,
    pub mpv: bool,
    pub mpv_version: Option<String>,
    pub data_dir: String,
    pub cache_dir: String,
    pub default_depth: i64,
    pub version: String,
}

#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> Result<AppInfo, String> {
    let core = &state.core;
    Ok(AppInfo {
        http_port: core.port(),
        http_token: core.token(),
        mpv: core.mpv.exe.is_some(),
        mpv_version: core.mpv.version(),
        data_dir: core.paths.data_dir.to_string_lossy().to_string(),
        cache_dir: core.paths.cache_dir.to_string_lossy().to_string(),
        default_depth: accounts::get_setting(&core.db, "defaultDepth")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
pub async fn list_roots(state: State<'_, AppState>, scope: String) -> Result<Vec<catalog::Root>, String> {
    catalog::list_roots(&state.core, &scope)
}

#[tauri::command]
pub async fn add_root(
    state: State<'_, AppState>,
    scope: String,
    path: String,
    max_depth: Option<i64>,
) -> Result<catalog::Root, String> {
    let depth = max_depth.unwrap_or_else(|| {
        accounts::get_setting(&state.core.db, "defaultDepth")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5)
    });
    let root = catalog::add_root(&state.core, &scope, &path, depth)?;
    state.core.trigger_scan(root.id);
    Ok(root)
}

#[tauri::command]
pub async fn remove_root(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    catalog::remove_root(&state.core, id)
}

#[tauri::command]
pub async fn update_root_depth(state: State<'_, AppState>, id: i64, depth: i64) -> Result<(), String> {
    catalog::update_root_depth(&state.core, id, depth)?;
    state.core.trigger_scan(id);
    Ok(())
}

#[tauri::command]
pub async fn rescan_root(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    if catalog::get_root(&state.core, id).is_none() {
        return Err("文件夹不存在".into());
    }
    catalog::retry_failed_probes(&state.core, id)?;
    state.core.trigger_scan(id);
    Ok(())
}

#[tauri::command]
pub async fn query_items(
    state: State<'_, AppState>,
    params: catalog::QueryParams,
) -> Result<catalog::QueryResult, String> {
    let core = state.core.clone();
    tokio::task::spawn_blocking(move || catalog::query_items(&core, &params))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_image_detail(state: State<'_, AppState>, id: i64) -> Result<media::ImageDetail, String> {
    let core = state.core.clone();
    tokio::task::spawn_blocking(move || media::image_detail(&core, id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_recipes(state: State<'_, AppState>, refresh: bool) -> Result<Vec<recipe::Recipe>, String> {
    recipe::list_recipes(&state.core, refresh).await
}

#[tauri::command]
pub async fn get_recipe_params(
    state: State<'_, AppState>,
    id: String,
) -> Result<HashMap<String, String>, String> {
    recipe::ensure_params(&state.core, &id).await
}

#[tauri::command]
pub async fn export_recipe_image(
    state: State<'_, AppState>,
    id: i64,
    recipe_id: String,
    strength: f32,
    dest: String,
) -> Result<(), String> {
    let bytes = recipe::export_bytes(&state.core, id, &recipe_id, strength).await?;
    let path = std::path::PathBuf::from(&dest);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| e.to_string())?;
    }
    tokio::fs::write(&path, bytes).await.map_err(|e| format!("写入失败：{e}"))
}

#[tauri::command]
pub async fn get_video_info(state: State<'_, AppState>, id: i64) -> Result<video::VideoInfo, String> {
    let item = catalog::get_item(&state.core, id).ok_or_else(|| "视频不存在".to_string())?;
    video::video_info(&state.core, &item).await
}

#[tauri::command]
pub async fn get_video_playlist(
    state: State<'_, AppState>,
    params: catalog::QueryParams,
) -> Result<Vec<catalog::Item>, String> {
    let mut p = params;
    p.scope = "video".into();
    p.offset = 0;
    p.limit = 500;
    let res = catalog::query_items(&state.core, &p)?;
    Ok(res.items)
}

#[tauri::command]
pub async fn dav_status(state: State<'_, AppState>) -> Result<dav::DavStatus, String> {
    Ok(dav::status(&state.core.dav))
}

#[tauri::command]
pub async fn dav_start(state: State<'_, AppState>, port: Option<u16>) -> Result<dav::DavStatus, String> {
    let port = port.unwrap_or_else(|| {
        accounts::get_setting(&state.core.db, "davPort")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5180)
    });
    if port < 1024 {
        return Err("端口需在 1024–65535 之间".into());
    }
    state.core.dav.start(&state.core, port).await?;
    let _ = accounts::set_setting(&state.core.db, "davPort", &port.to_string());
    Ok(dav::status(&state.core.dav))
}

#[tauri::command]
pub async fn dav_stop(state: State<'_, AppState>) -> Result<dav::DavStatus, String> {
    state.core.dav.stop();
    Ok(dav::status(&state.core.dav))
}

#[tauri::command]
pub async fn list_accounts(state: State<'_, AppState>) -> Result<Vec<accounts::Account>, String> {
    accounts::list_accounts(&state.core.db).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_account(
    state: State<'_, AppState>,
    id: Option<i64>,
    username: String,
    password: Option<String>,
    can_write: bool,
    enabled: bool,
) -> Result<Vec<accounts::Account>, String> {
    let list = accounts::save_account(&state.core.db, id, &username, password.as_deref(), can_write, enabled)?;
    state.core.dav.invalidate_auth();
    Ok(list)
}

#[tauri::command]
pub async fn delete_account(state: State<'_, AppState>, id: i64) -> Result<Vec<accounts::Account>, String> {
    let list = accounts::delete_account(&state.core.db, id)?;
    state.core.dav.invalidate_auth();
    Ok(list)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub bytes: u64,
    pub files: u64,
}

#[tauri::command]
pub async fn cache_stats(state: State<'_, AppState>) -> Result<CacheStats, String> {
    let core = state.core.clone();
    let (bytes, files) = tokio::task::spawn_blocking(move || media::cache_stats(&core))
        .await
        .map_err(|e| e.to_string())?;
    Ok(CacheStats { bytes, files })
}

#[tauri::command]
pub async fn clear_cache(state: State<'_, AppState>) -> Result<u64, String> {
    let core = state.core.clone();
    tokio::task::spawn_blocking(move || media::clear_cache(&core))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_default_depth(state: State<'_, AppState>, depth: i64) -> Result<i64, String> {
    let depth = depth.clamp(1, 10);
    accounts::set_setting(&state.core.db, "defaultDepth", &depth.to_string()).map_err(|e| e.to_string())?;
    Ok(depth)
}

#[tauri::command]
pub async fn check_update() -> Result<lumo_core::update::UpdateInfo, String> {
    lumo_core::update::check(env!("CARGO_PKG_VERSION")).await
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn open_in_explorer(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn tray_action(app: AppHandle, action: String) {
    if let Some(win) = app.get_webview_window("tray-menu") {
        let _ = win.hide();
    }
    match action.as_str() {
        "show" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
        "quit" => {
            app.state::<CloseState>().quitting.store(true, Ordering::SeqCst);
            crate::player::shutdown(&app);
            app.exit(0);
        }
        _ => {}
    }
}

#[tauri::command]
pub fn hide_tray_menu(app: AppHandle) {
    if let Some(win) = app.get_webview_window("tray-menu") {
        let _ = win.hide();
    }
}

/// 按主题切换托盘与主窗口图标（暗色 / 浅色两套资源）
#[tauri::command]
pub async fn set_theme_icon(app: AppHandle, theme: String) {
    let light = theme == "light";
    let (tray_bytes, win_bytes): (&[u8], &[u8]) = if light {
        (
            include_bytes!("../icons/theme/light-32.png"),
            include_bytes!("../icons/theme/light-64.png"),
        )
    } else {
        (
            include_bytes!("../icons/theme/dark-32.png"),
            include_bytes!("../icons/theme/dark-64.png"),
        )
    };
    if let Ok(img) = tauri::image::Image::from_bytes(tray_bytes) {
        if let Some(tray) = app.tray_by_id("main-tray") {
            let _ = tray.set_icon(Some(img));
        }
    }
    if let Ok(img) = tauri::image::Image::from_bytes(win_bytes) {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_icon(img);
        }
    }
}
