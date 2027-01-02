use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl,
    WebviewWindowBuilder,
};

#[derive(Default)]
pub struct MenuState(pub Mutex<Option<MenuPayload>>);

#[derive(Deserialize)]
pub struct Anchor {
    x: f64,
    y: f64,
    width: f64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MenuKind {
    Speed,
    Subtitle,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SubTrack {
    id: i64,
    title: String,
    lang: String,
    external: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct MenuPayload {
    kind: MenuKind,
    rate: f64,
    selected: i64,
    delay: f64,
    tracks: Vec<SubTrack>,
}

#[tauri::command]
pub async fn player_menu_open(
    app: AppHandle,
    anchor: Anchor,
    payload: MenuPayload,
) -> Result<(), String> {
    let main = app.get_webview_window("main").unwrap();
    let scale = main.scale_factor().map_err(|e| e.to_string())?;
    let position = main.inner_position().map_err(|e| e.to_string())?;
    let subtitles = payload.kind == MenuKind::Subtitle;
    let width = if subtitles { 260. } else { 164. };
    let count = if subtitles {
        payload.tracks.len() + 1
    } else {
        7
    };
    let desired_height = if subtitles {
        52. + count as f64 * 34. + if payload.selected > 0 { 90. } else { 0. }
    } else {
        294.
    };
    let monitor = main
        .current_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("未找到播放窗口所在屏幕")?;
    let area = monitor.work_area();
    let height = desired_height.min(area.size.height as f64 / scale - 16.);
    let x = (position.x as f64 + (anchor.x + anchor.width) * scale - width * scale).clamp(
        area.position.x as f64,
        (area.position.x + area.size.width as i32) as f64 - width * scale,
    );
    let y = (position.y as f64 + anchor.y * scale - height * scale - 8. * scale).clamp(
        area.position.y as f64,
        (area.position.y + area.size.height as i32) as f64 - height * scale,
    );
    *app.state::<MenuState>().0.lock().unwrap() = Some(payload);
    let existing = app.get_webview_window("player-menu");
    let reused = existing.is_some();
    let win = if let Some(win) = existing {
        win
    } else {
        WebviewWindowBuilder::new(&app, "player-menu", WebviewUrl::App("index.html".into()))
            .additional_browser_args(crate::webview_browser_args(&app))
            .title("流光 · 播放菜单")
            .owner(&main)
            .map_err(|e| e.to_string())?
            .decorations(false)
            .resizable(false)
            .skip_taskbar(true)
            .visible(false)
            .shadow(false)
            .background_color(tauri::window::Color(17, 20, 28, 255))
            .build()
            .map_err(|e| e.to_string())?
    };
    win.set_size(PhysicalSize::new(
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    ))
    .map_err(|e| e.to_string())?;
    win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32))
        .map_err(|e| e.to_string())?;
    if reused {
        win.emit("player-menu-new", ()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn player_menu_data(state: State<'_, MenuState>) -> Option<MenuPayload> {
    state.0.lock().unwrap().clone()
}

#[tauri::command]
pub fn player_menu_hide(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("player-menu") {
        win.hide().map_err(|e| e.to_string())?;
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit("player-menu-closed", ());
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub struct MenuAction {
    action: String,
    value: f64,
}

#[tauri::command]
pub fn player_menu_select(app: AppHandle, selection: MenuAction) -> Result<(), String> {
    app.get_webview_window("main")
        .unwrap()
        .emit("player-menu-select", selection)
        .map_err(|e| e.to_string())?;
    player_menu_hide(app)
}
