use std::path::PathBuf;
use std::sync::Arc;

use lumo_core::{accounts, transfer, Core};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::commands::AppState;

#[tauri::command]
pub fn transfer_pair_code(state: State<'_, AppState>) -> Result<String, String> {
    transfer::pair_code(&state.core)
}

#[tauri::command]
pub fn transfer_devices(state: State<'_, AppState>) -> Result<Vec<transfer::Device>, String> {
    transfer::devices(&state.core)
}

#[tauri::command]
pub fn transfer_records(state: State<'_, AppState>) -> Result<Vec<transfer::Transfer>, String> {
    transfer::records(&state.core)
}

#[tauri::command]
pub fn transfer_clear_history(state: State<'_, AppState>) -> Result<(), String> {
    transfer::clear_history(&state.core)
}

#[tauri::command]
pub fn transfer_receive_dir(state: State<'_, AppState>) -> String {
    transfer::receive_dir(&state.core)
        .to_string_lossy()
        .into_owned()
}

#[tauri::command]
pub fn transfer_save_dir(state: State<'_, AppState>, path: String) -> Result<(), String> {
    transfer::set_receive_dir(&state.core, &path)
}

#[tauri::command]
pub async fn transfer_open_dir(state: State<'_, AppState>) -> Result<(), String> {
    let path = transfer::receive_dir(&state.core);
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    crate::commands::open_in_explorer(path.to_string_lossy().into_owned()).await
}

#[tauri::command]
pub async fn transfer_queue(
    state: State<'_, AppState>,
    device: String,
    paths: Vec<PathBuf>,
    text: Option<String>,
) -> Result<usize, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || transfer::queue(&core, &device, paths, text))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn transfer_cancel(state: State<'_, AppState>, id: String) -> Result<(), String> {
    transfer::cancel(&state.core, &id)
}

#[tauri::command]
pub fn transfer_read_text(state: State<'_, AppState>, id: String) -> Result<String, String> {
    transfer::text(&state.core, &id)
}

#[tauri::command]
pub fn transfer_revoke(state: State<'_, AppState>, device: String) -> Result<(), String> {
    transfer::revoke(&state.core, &device)?;
    remove_shortcut(&state.core, &device)
}

#[tauri::command]
pub fn transfer_shortcut(state: State<'_, AppState>, device: String) -> Result<(), String> {
    let device = transfer::devices(&state.core)?
        .into_iter()
        .find(|d| d.id == device)
        .ok_or("设备尚未配对")?;
    create_shortcut(&state.core, &device.id, &device.name)
}

pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("Unable to show transfer notification: {e}");
    }
}

pub fn handle_args(app: &AppHandle, args: impl IntoIterator<Item = String>) -> bool {
    let mut args = args.into_iter().skip(1);
    if args.next().as_deref() != Some("--send-to") {
        return false;
    }
    let Some(device) = args.next() else {
        return true;
    };
    let paths = args.map(PathBuf::from).collect();
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let core = state.core.clone();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        match transfer::queue(&core, &device, paths, None) {
            Ok(count) => {
                let online = transfer::devices(&core)
                    .is_ok_and(|list| list.iter().any(|d| d.id == device && d.online));
                if !online {
                    notify(
                        &app,
                        "流光 · 等待设备连接",
                        &format!("{count} 个文件已排队，设备连上后会自动接收。"),
                    );
                }
            }
            Err(e) => notify(&app, "流光 · 无法发送", &e),
        }
    });
    true
}

pub fn launch_service(core: &Arc<Core>) {
    if accounts::get_setting(&core.db, "davEnabled").as_deref() == Some("1") {
        let port = accounts::get_setting(&core.db, "davPort")
            .and_then(|p| p.parse().ok())
            .unwrap_or(5180);
        if let Err(e) = tauri::async_runtime::block_on(core.dav.start(core, port)) {
            eprintln!("{e}");
        }
    }
}

#[cfg(windows)]
fn with_shell_link<T: Send>(
    f: impl FnOnce(&windows::Win32::UI::Shell::IShellLinkW) -> Result<T, String> + Send,
) -> Result<T, String> {
    use windows::Win32::{System::Com::*, UI::Shell::ShellLink};
    // The main thread can already be using STA. A dedicated thread gives COM a known apartment.
    std::thread::scope(|scope| {
        scope
            .spawn(move || unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                    .ok()
                    .map_err(|e| e.to_string())?;
                let result = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())
                    .and_then(|link| f(&link));
                CoUninitialize();
                result
            })
            .join()
            .map_err(|_| "无法访问 Windows 发送到菜单".to_owned())?
    })
}

#[cfg(windows)]
fn sendto_folder() -> Result<PathBuf, String> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_SendTo, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_SendTo, KF_FLAG_DEFAULT, None)
            .map_err(|e| e.to_string())?;
        let result = path
            .to_string()
            .map(PathBuf::from)
            .map_err(|e| e.to_string());
        CoTaskMemFree(Some(path.0.cast()));
        result
    }
}

#[cfg(windows)]
fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn create_shortcut(core: &Core, id: &str, name: &str) -> Result<(), String> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::System::Com::IPersistFile,
    };
    let folder = sendto_folder()?;
    let key = format!("transferShortcut-{id}");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let base = name
        .chars()
        .map(|c| {
            if c.is_control() || [60, 62, 58, 34, 47, 92, 124, 63, 42].contains(&(c as u32)) {
                '_'
            } else {
                c
            }
        })
        .collect::<String>();
    let base = base.trim_matches([' ', '.']);
    let base = if base.is_empty() { "Android" } else { base };
    let existing = accounts::get_setting(&core.db, &key).map(PathBuf::from);
    let path = if let Some(path) = existing.filter(|p| {
        p.parent() == Some(folder.as_path()) && (!p.exists() || matches_shortcut(p, id))
    }) {
        path
    } else {
        (0..100)
            .map(|n| {
                folder.join(match n {
                    0 => format!("{base}.lnk"),
                    1 => format!("{base}（流光）.lnk"),
                    _ => format!("{base}（流光 {n}）.lnk"),
                })
            })
            .find(|p| !p.exists())
            .ok_or("有过多同名的快捷方式")?
    };
    let target = wide(exe.as_os_str());
    let arguments = wide(std::ffi::OsStr::new(&format!("--send-to {id}")));
    let filename = wide(path.as_os_str());
    with_shell_link(move |link| unsafe {
        link.SetPath(PCWSTR(target.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetArguments(PCWSTR(arguments.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetIconLocation(PCWSTR(target.as_ptr()), 0)
            .map_err(|e| e.to_string())?;
        link.cast::<IPersistFile>()
            .map_err(|e| e.to_string())?
            .Save(PCWSTR(filename.as_ptr()), true)
            .map_err(|e| e.to_string())
    })?;
    accounts::set_setting(&core.db, &key, &path.to_string_lossy()).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn matches_shortcut(path: &std::path::Path, id: &str) -> bool {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::System::Com::{IPersistFile, STGM_READ},
    };
    let filename = wide(path.as_os_str());
    with_shell_link(|link| unsafe {
        link.cast::<IPersistFile>()
            .map_err(|e| e.to_string())?
            .Load(PCWSTR(filename.as_ptr()), STGM_READ)
            .map_err(|e| e.to_string())?;
        let mut args = [0u16; 260];
        link.GetArguments(&mut args).map_err(|e| e.to_string())?;
        Ok(String::from_utf16_lossy(
            &args[..args.iter().position(|&c| c == 0).unwrap_or(args.len())],
        ) == format!("--send-to {id}"))
    })
    .unwrap_or(false)
}

#[cfg(windows)]
pub fn remove_shortcut(core: &Core, id: &str) -> Result<(), String> {
    if let Some(path) =
        accounts::get_setting(&core.db, &format!("transferShortcut-{id}")).map(PathBuf::from)
    {
        if path.parent() == Some(sendto_folder()?.as_path()) && matches_shortcut(&path, id) {
            std::fs::remove_file(path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn create_shortcut(_: &Core, _: &str, _: &str) -> Result<(), String> {
    Err("该操作仅适用于 Windows".into())
}
#[cfg(not(windows))]
pub fn remove_shortcut(_: &Core, _: &str) -> Result<(), String> {
    Ok(())
}
