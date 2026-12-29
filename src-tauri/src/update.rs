use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use lumo_core::update::{self, Asset, UpdateInfo};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tokio::sync::oneshot;

#[derive(Clone, Default, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum DownloadStatus {
    #[default]
    Idle,
    Downloading {
        received: u64,
        total: u64,
    },
    Cancelling,
    Ready,
    Installing,
    Failed {
        message: String,
    },
}

#[derive(Default)]
struct Session {
    release: Option<UpdateInfo>,
    cancel: Option<oneshot::Sender<()>>,
    status: DownloadStatus,
}

#[derive(Default)]
pub struct UpdateState(Mutex<Session>);

impl Session {
    fn busy(&self) -> bool {
        matches!(
            self.status,
            DownloadStatus::Downloading { .. }
                | DownloadStatus::Cancelling
                | DownloadStatus::Installing
        )
    }

    fn cancel_download(&mut self) {
        if let Some(sender) = self.cancel.take() {
            self.status = DownloadStatus::Cancelling;
            let _ = sender.send(());
        }
    }
}

fn installer(app: &AppHandle) -> PathBuf {
    app.state::<crate::commands::AppState>()
        .core
        .paths
        .data_dir
        .join("update")
        .join("LumoLink-setup.exe")
}

#[tauri::command]
pub async fn check_update(state: State<'_, UpdateState>) -> Result<UpdateInfo, String> {
    {
        let session = state.0.lock().unwrap();
        if session.busy() || matches!(session.status, DownloadStatus::Ready) {
            return Ok(session.release.as_ref().unwrap().clone());
        }
    }
    let info = update::check(env!("CARGO_PKG_VERSION")).await?;
    let mut session = state.0.lock().unwrap();
    if session.busy() || matches!(session.status, DownloadStatus::Ready) {
        return Ok(session.release.as_ref().unwrap().clone());
    }
    session.release = Some(info.clone());
    session.status = DownloadStatus::Idle;
    Ok(info)
}

#[tauri::command]
pub fn update_status(state: State<'_, UpdateState>) -> DownloadStatus {
    state.0.lock().unwrap().status.clone()
}

#[tauri::command]
pub fn start_update(app: AppHandle, state: State<'_, UpdateState>) -> Result<(), String> {
    let mut session = state.0.lock().unwrap();
    if session.busy() || matches!(session.status, DownloadStatus::Ready) {
        return Ok(());
    }
    let asset = session
        .release
        .as_ref()
        .and_then(|info| info.asset.clone())
        .ok_or("没有可用的安装包")?;
    let (sender, receiver) = oneshot::channel();
    session.cancel = Some(sender);
    session.status = DownloadStatus::Downloading {
        received: 0,
        total: asset.size,
    };
    tauri::async_runtime::spawn(async move {
        let state = app.state::<UpdateState>();
        let destination = installer(&app);
        let partial = destination.with_extension("part");
        let result = download_installer(&state, &asset, &partial, receiver).await;
        let error = {
            let mut session = state.0.lock().unwrap();
            match result {
                Ok(true) if !matches!(session.status, DownloadStatus::Cancelling) => {
                    match std::fs::rename(&partial, &destination) {
                        Ok(()) => {
                            session.cancel = None;
                            session.status = DownloadStatus::Ready;
                            return;
                        }
                        Err(e) => Some(e.to_string()),
                    }
                }
                Ok(_) => None,
                Err(e) => Some(e),
            }
        };
        let _ = tokio::fs::remove_file(&partial).await;
        let mut session = state.0.lock().unwrap();
        session.cancel = None;
        if matches!(session.status, DownloadStatus::Cancelling) {
            session.status = DownloadStatus::Idle;
        } else {
            session.status = error.map_or(DownloadStatus::Idle, |message| DownloadStatus::Failed {
                message,
            });
        }
    });
    Ok(())
}

async fn download_installer(
    state: &UpdateState,
    asset: &Asset,
    partial: &Path,
    receiver: oneshot::Receiver<()>,
) -> Result<bool, String> {
    tokio::fs::create_dir_all(partial.parent().unwrap())
        .await
        .map_err(|e| e.to_string())?;
    update::download(asset, partial, receiver, |received| {
        let mut session = state.0.lock().unwrap();
        if let DownloadStatus::Downloading {
            received: bytes, ..
        } = &mut session.status
        {
            *bytes = received;
        }
    })
    .await
}

#[tauri::command]
pub fn cancel_update(state: State<'_, UpdateState>) {
    state.0.lock().unwrap().cancel_download();
}

#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, UpdateState>) -> Result<(), String> {
    let asset = {
        let mut session = state.0.lock().unwrap();
        if !matches!(session.status, DownloadStatus::Ready) {
            return Err("请先下载更新".into());
        }
        session.status = DownloadStatus::Installing;
        session.release.as_ref().unwrap().asset.clone().unwrap()
    };
    let path = installer(&app);
    let result = tokio::task::spawn_blocking(move || launch_installer(&path, &asset))
        .await
        .map_err(|e| e.to_string())
        .and_then(|result| result);
    if let Err(message) = result {
        state.0.lock().unwrap().status = DownloadStatus::Failed {
            message: message.clone(),
        };
        return Err(message);
    }
    let close = app.state::<crate::commands::CloseState>();
    close
        .quitting
        .store(true, std::sync::atomic::Ordering::SeqCst);
    crate::player::shutdown(&app);
    app.exit(0);
    Ok(())
}

#[cfg(windows)]
fn launch_installer(path: &Path, asset: &Asset) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let file = std::fs::File::open(path).map_err(|e| format!("无法读取安装包：{e}"))?;
    asset.verify_reader(file)?;
    // The public Windows releases use a self-signed certificate. Verify the signature and pin
    // its certificate without requiring users to add it to their Windows trust store.
    let check = r#"
        $ErrorActionPreference = 'Stop'
        $signature = Get-AuthenticodeSignature -LiteralPath $env:LUMOLINK_INSTALLER_PATH
        if ($signature.Status -notin 'Valid', 'NotTrusted') { exit 1 }
        $sha = [Security.Cryptography.SHA256]::Create()
        $fingerprint = [BitConverter]::ToString($sha.ComputeHash($signature.SignerCertificate.RawData)).Replace('-', '')
        if ($fingerprint -ne $env:LUMOLINK_UPDATE_SIGNER) { exit 1 }
    "#;
    let system = std::env::var_os("SystemRoot").ok_or("无法定位 Windows 系统目录")?;
    let powershell = PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let verified = std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", check])
        .env("LUMOLINK_INSTALLER_PATH", path)
        .env(
            "LUMOLINK_UPDATE_SIGNER",
            include_str!("../../scripts/update-signer-sha256.txt").trim(),
        )
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("无法验证安装包签名：{e}"))?;
    if !verified.status.success() {
        return Err("安装包签名与正式发布证书不符".into());
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Let Windows handle installers that need elevation and show its normal security prompts.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err("未能打开 Windows 安装器，可重试安装".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn launch_installer(_: &Path, _: &Asset) -> Result<(), String> {
    Err("应用内安装仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_cancel_after_stream_ends_before_installer_is_ready() {
        let (cancel, receiver) = oneshot::channel();
        drop(receiver);
        let mut session = Session {
            cancel: Some(cancel),
            status: DownloadStatus::Downloading {
                received: 3,
                total: 3,
            },
            ..Session::default()
        };
        session.cancel_download();
        assert!(matches!(session.status, DownloadStatus::Cancelling));
    }
}
