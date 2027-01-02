#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod player;
mod player_menu;
mod screenshot;
mod transfer;
mod update;

use std::sync::atomic::Ordering;

use lumo_core::Core;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};

fn webview_browser_args(app: &tauri::AppHandle) -> &str {
    app.config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .unwrap()
        .additional_browser_args
        .as_deref()
        .unwrap_or_default()
}

#[cfg(windows)]
fn shell_open(target: &std::ffi::OsStr) -> bool {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

const TRAY_W: f64 = 208.0;
const TRAY_H: f64 = 148.0;

fn hide_tray_menu(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("tray-menu") {
        let _ = win.hide();
    }
}

fn show_tray_menu(app: &tauri::AppHandle, cursor: tauri::PhysicalPosition<f64>) {
    let Some(win) = app.get_webview_window("tray-menu") else {
        return;
    };
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }
    let monitor = app.monitor_from_point(cursor.x, cursor.y).ok().flatten();
    let scale = monitor
        .as_ref()
        .map(|m| m.scale_factor())
        .unwrap_or_else(|| win.scale_factor().unwrap_or(1.0));
    let w = TRAY_W * scale;
    let h = TRAY_H * scale;
    let mut x = cursor.x - w + 20.0 * scale;
    let mut y = cursor.y - h - 8.0 * scale;
    if let Some(m) = monitor {
        let wa = m.work_area();
        let left = wa.position.x as f64;
        let top = wa.position.y as f64;
        let right = left + wa.size.width as f64;
        let bottom = top + wa.size.height as f64;
        // 任务栏在底部（光标位于工作区之外）时向上弹出，顶部任务栏则向下
        y = if cursor.y >= bottom {
            bottom - h - 6.0 * scale
        } else if cursor.y <= top {
            top + 6.0 * scale
        } else {
            cursor.y + 6.0 * scale
        };
        x = x.clamp(left + 4.0, right - w - 4.0);
        y = y.clamp(top + 4.0, bottom - h - 4.0);
    }
    let _ = win.set_position(tauri::PhysicalPosition::new(
        x.round() as i32,
        y.round() as i32,
    ));
    let _ = win.show();
    let _ = win.set_focus();
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !transfer::handle_args(app, args) {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .setup(|app| {
            // 开机自启时带 --hidden 启动：只驻留托盘，不显示主窗口
            if !std::env::args().any(|a| a == "--hidden" || a == "--send-to") {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            let core = tauri::async_runtime::block_on(Core::init())?;
            let handle = app.handle().clone();
            let mut rx = core.events.subscribe();
            let event_core = core.clone();
            transfer::launch_service(&core);
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            use lumo_core::events::AppEvent;
                            match &ev {
                                AppEvent::TransferDevicePaired { id, name } => {
                                    if let Err(e) = transfer::create_shortcut(&event_core, id, name)
                                    {
                                        transfer::notify(
                                            &handle,
                                            "流光 · 设备已配对",
                                            &format!("无法添加发送到菜单：{e}"),
                                        );
                                    }
                                }
                                AppEvent::TransferDeviceUnpaired { id } => {
                                    if let Err(e) = transfer::remove_shortcut(&event_core, id) {
                                        eprintln!("Unable to remove Send To shortcut: {e}");
                                    }
                                }
                                AppEvent::TransferCompleted {
                                    name,
                                    count,
                                    incoming,
                                } => {
                                    let title = if *incoming {
                                        "流光 · 接收完成"
                                    } else {
                                        "流光 · 发送完成"
                                    };
                                    let body = if *count == 1 {
                                        name.clone()
                                    } else {
                                        format!("{count} 项已保存")
                                    };
                                    transfer::notify(&handle, title, &body);
                                }
                                _ => {}
                            }
                            let _ = handle.emit("app-event", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            app.manage(commands::CloseState::load(&core.db));
            app.manage(player::PlayerState::default());
            app.manage(commands::AppState { core });
            app.manage(update::UpdateState::default());
            app.manage(player_menu::MenuState::default());
            screenshot::init(app.handle())?;

            let mut tray = TrayIconBuilder::with_id("main-tray")
                .tooltip("流光 LumoLink")
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {
                        hide_tray_menu(tray.app_handle());
                        show_main(tray.app_handle());
                    }
                    TrayIconEvent::Click {
                        button: MouseButton::Right,
                        button_state: MouseButtonState::Up,
                        position,
                        ..
                    } => show_tray_menu(tray.app_handle(), position),
                    _ => {}
                });
            let icon = app.default_window_icon().cloned().or_else(|| {
                tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png")).ok()
            });
            if let Some(icon) = icon {
                tray = tray.icon(icon);
            }
            app.manage(tray.build(app)?);
            transfer::handle_args(app.handle(), std::env::args());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label().starts_with("pin-") {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    screenshot::close_pin(window.app_handle(), window.label());
                }
                return;
            }
            if window.label() == "screenshot" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = screenshot::screenshot_cancel(
                        window.app_handle().clone(),
                        window.state::<screenshot::ScreenshotState>(),
                    );
                }
                return;
            }
            if window.label() == "player-menu" {
                if matches!(event, tauri::WindowEvent::Focused(false)) {
                    let _ = player_menu::player_menu_hide(window.app_handle().clone());
                }
                return;
            }
            if window.label() == "tray-menu" {
                if let tauri::WindowEvent::Focused(false) = event {
                    let _ = window.hide();
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let Some(close) = app.try_state::<commands::CloseState>() else {
                    return;
                };
                if close.quitting.load(Ordering::SeqCst) {
                    return;
                }
                let action = *close.action.lock().unwrap();
                match action {
                    commands::CloseAction::Tray => {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                    commands::CloseAction::Quit => {
                        api.prevent_close();
                        close.quitting.store(true, Ordering::SeqCst);
                        player::shutdown(app);
                        app.exit(0);
                    }
                    commands::CloseAction::Ask => {
                        api.prevent_close();
                        let _ = window.emit("close-requested", ());
                        let _ = window.set_focus();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::list_roots,
            commands::add_root,
            commands::remove_root,
            commands::update_root_depth,
            commands::rescan_root,
            commands::query_items,
            commands::get_image_detail,
            commands::list_recipes,
            commands::get_recipe_params,
            commands::export_recipe_image,
            commands::get_video_playlist,
            commands::dav_status,
            commands::dav_start,
            commands::dav_stop,
            commands::list_accounts,
            commands::save_account,
            commands::delete_account,
            commands::cache_stats,
            commands::clear_cache,
            commands::set_default_depth,
            update::check_update,
            update::update_status,
            update::start_update,
            update::cancel_update,
            update::install_update,
            commands::open_in_explorer,
            commands::open_project_home,
            commands::get_close_action,
            commands::set_close_action,
            commands::get_autostart,
            commands::set_autostart,
            commands::close_window,
            commands::tray_action,
            commands::hide_tray_menu,
            commands::set_theme_icon,
            transfer::transfer_pair_code,
            transfer::transfer_devices,
            transfer::transfer_records,
            transfer::transfer_clear_history,
            transfer::transfer_receive_dir,
            transfer::transfer_save_dir,
            transfer::transfer_open_dir,
            transfer::transfer_queue,
            transfer::transfer_cancel,
            transfer::transfer_read_text,
            transfer::transfer_revoke,
            transfer::transfer_shortcut,
            player::player_open,
            player::player_set_rect,
            player::player_cmd,
            player::player_close,
            player_menu::player_menu_open,
            player_menu::player_menu_data,
            player_menu::player_menu_hide,
            player_menu::player_menu_select,
            screenshot::screenshot_config,
            screenshot::screenshot_set_enabled,
            screenshot::screenshot_record_shortcut,
            screenshot::screenshot_save_directory,
            screenshot::screenshot_set_shortcut,
            screenshot::screenshot_set_directory,
            screenshot::screenshot_start,
            screenshot::screenshot_load,
            screenshot::screenshot_ready,
            screenshot::screenshot_cancel,
            screenshot::screenshot_copy,
            screenshot::screenshot_save,
            screenshot::screenshot_pin,
            screenshot::screenshot_pin_data,
            screenshot::screenshot_pin_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LumoLink");
}
