use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::{io::AsyncWriteExt, sync::oneshot};

pub const REPO: &str = "AchooLuv/LumoLink";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub has_update: bool,
    pub notes: String,
    pub asset: Option<Asset>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Asset {
    pub size: u64,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    sha256: [u8; 32],
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

fn parse_version(v: &str) -> Option<[u64; 3]> {
    let mut parts = v.trim_start_matches(['v', 'V']).split('.');
    let version = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(version)
}

fn info(current: &str, release: Release) -> Result<UpdateInfo, String> {
    let version = parse_version(&release.tag_name).ok_or("GitHub 发布版本号无效")?;
    let latest = format!("{}.{}.{}", version[0], version[1], version[2]);
    let has_update = version > parse_version(current).expect("invalid app version");
    let asset = has_update
        .then(|| {
            let preferred = format!("LumoLink_v{latest}_x64-setup.exe");
            let legacy = format!("LumoLink_{latest}_x64-setup.exe");
            [preferred, legacy].iter().find_map(|name| {
                let asset = release.assets.iter().find(|a| &a.name == name)?;
                let url = format!(
                    "https://github.com/{REPO}/releases/download/{}/{name}",
                    release.tag_name
                );
                if asset.browser_download_url != url || asset.size == 0 {
                    return None;
                }
                let digest = asset.digest.as_deref()?.strip_prefix("sha256:")?;
                let mut sha256 = [0; 32];
                hex::decode_to_slice(digest, &mut sha256).ok()?;
                Some(Asset {
                    size: asset.size,
                    url,
                    sha256,
                })
            })
        })
        .flatten();
    Ok(UpdateInfo {
        current: current.into(),
        latest,
        has_update,
        notes: release.body.unwrap_or_default(),
        asset,
    })
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("LumoLink")
        .https_only(true)
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

pub async fn check(current: &str) -> Result<UpdateInfo, String> {
    let resp = client()?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("无法连接 GitHub：{e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateInfo {
            current: current.into(),
            latest: current.into(),
            has_update: false,
            notes: String::new(),
            asset: None,
        });
    }
    let release = resp
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| format!("解析版本信息失败：{e}"))?;
    info(current, release)
}

/// Returns false when the user cancels. Writes only to the supplied temporary path.
pub async fn download(
    asset: &Asset,
    path: &Path,
    mut cancel: oneshot::Receiver<()>,
    progress: impl FnMut(u64),
) -> Result<bool, String> {
    let request = client()?.get(&asset.url).send();
    let response = tokio::select! {
        biased;
        _ = &mut cancel => return Ok(false),
        res = request => res.and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("下载安装包失败：{e}"))?,
    };
    save_response(asset, path, response, cancel, progress).await
}

async fn save_response(
    asset: &Asset,
    path: &Path,
    mut response: reqwest::Response,
    mut cancel: oneshot::Receiver<()>,
    mut progress: impl FnMut(u64),
) -> Result<bool, String> {
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut received = 0;
    loop {
        let chunk = tokio::select! {
            biased;
            _ = &mut cancel => return Ok(false),
            res = response.chunk() => res.map_err(|e| format!("下载中断：{e}"))?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        received += chunk.len() as u64;
        if received > asset.size {
            return Err("安装包大小校验失败".into());
        }
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        digest.update(&chunk);
        progress(received);
    }
    file.flush().await.map_err(|e| e.to_string())?;
    asset.verify(received, digest.finalize().into())?;
    Ok(true)
}

impl Asset {
    fn verify(&self, size: u64, digest: [u8; 32]) -> Result<(), String> {
        if size != self.size || digest != self.sha256 {
            return Err("安装包校验失败，请重新下载".into());
        }
        Ok(())
    }

    pub fn verify_reader(&self, mut reader: impl std::io::Read) -> Result<(), String> {
        let mut digest = Sha256::new();
        let size = std::io::copy(&mut reader, &mut digest).map_err(|e| e.to_string())?;
        self.verify(size, digest.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(name: &str, url: &str) -> Release {
        Release {
            tag_name: "v0.10.0".into(),
            body: Some("更新内容".into()),
            assets: vec![ReleaseAsset {
                name: name.into(),
                size: 3,
                browser_download_url: url.into(),
                digest: Some(format!("sha256:{}", hex::encode(Sha256::digest(b"abc")))),
            }],
        }
    }

    #[test]
    fn selects_official_windows_asset_and_verifies_payload() {
        for name in [
            "LumoLink_v0.10.0_x64-setup.exe",
            "LumoLink_0.10.0_x64-setup.exe",
        ] {
            let url = format!("https://github.com/{REPO}/releases/download/v0.10.0/{name}");
            let update = info("0.9.2", release(name, &url)).unwrap();
            assert!(update.has_update);
            assert_eq!(update.notes, "更新内容");
            let asset = update.asset.unwrap();
            assert!(asset.verify_reader(&b"abc"[..]).is_ok());
            assert!(asset.verify_reader(&b"def"[..]).is_err());
            assert!(asset.verify_reader(&b"ab"[..]).is_err());
            assert!(!info("0.10.0", release(name, &url)).unwrap().has_update);
            assert!(
                info("0.9.2", release(name, "https://example.com/setup.exe"))
                    .unwrap()
                    .asset
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn saves_verified_downloads_and_honors_cancellation() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new()
            .route("/valid", axum::routing::get(|| async { "abc" }))
            .route("/wrong", axum::routing::get(|| async { "def" }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let response = |path| http.get(format!("{url}/{path}")).send();
        let asset = Asset { size: 3, url: String::new(), sha256: Sha256::digest(b"abc").into() };
        let path = std::env::temp_dir().join(format!("LumoLink-{}.part", uuid::Uuid::new_v4()));
        let (_cancel, receiver) = oneshot::channel();
        let mut received = 0;
        assert!(save_response(&asset, &path, response("valid").await.unwrap(), receiver, |n| received = n).await.unwrap());
        assert_eq!(received, asset.size);
        assert_eq!(tokio::fs::read(&path).await.unwrap(), b"abc");

        let (_cancel, receiver) = oneshot::channel();
        assert!(save_response(&asset, &path, response("wrong").await.unwrap(), receiver, |_| {}).await.is_err());

        let (cancel, receiver) = oneshot::channel();
        let mut cancel = Some(cancel);
        assert!(!save_response(&asset, &path, response("valid").await.unwrap(), receiver, |_| {
            if let Some(cancel) = cancel.take() {
                cancel.send(()).unwrap();
            }
        }).await.unwrap());
        server.abort();
        tokio::fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "downloads the published installer from GitHub"]
    async fn downloads_published_asset_and_honors_cancellation() {
        let asset = check("0.0.0").await.unwrap().asset.unwrap();
        let path = std::env::temp_dir().join(format!("LumoLink-{}.part", uuid::Uuid::new_v4()));
        let (cancel, receiver) = oneshot::channel();
        let mut cancel = Some(cancel);
        assert!(!download(&asset, &path, receiver, |_| {
            if let Some(cancel) = cancel.take() {
                cancel.send(()).unwrap();
            }
        })
        .await
        .unwrap());
        tokio::fs::remove_file(&path).await.unwrap();
        let (_cancel, receiver) = oneshot::channel();
        let result = download(&asset, &path, receiver, |_| {}).await;
        tokio::fs::remove_file(&path).await.unwrap();
        assert!(result.unwrap());
    }
}
