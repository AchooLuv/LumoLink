use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::catalog::{self, file_ext_lower, Item};
use crate::events::AppEvent;
use crate::media;
use crate::Core;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeData {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_ms: Option<i64>,
    pub v_codec: Option<String>,
    pub a_codec: Option<String>,
    pub pix_fmt: Option<String>,
    pub fps: Option<f64>,
    pub bitrate: Option<i64>,
    pub container: String,
    pub taken_at: Option<i64>,
}

/// 读取元数据时向 mpv 查询的属性（顺序与 `build_probe` 对应）
pub const PROBE_PROPS: [&str; 9] = [
    "duration",
    "width",
    "height",
    "container-fps",
    "video-params",
    "track-list",
    "file-format",
    "file-size",
    "metadata",
];

fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
}

static PIPE_SEQ: AtomicU64 = AtomicU64::new(0);

fn probe_pipe_path() -> String {
    let n = PIPE_SEQ.fetch_add(1, Ordering::SeqCst);
    format!(r"\\.\pipe\lumolink-probe-{}-{}", std::process::id(), n)
}

fn connect_pipe(pipe: &str, timeout: Duration) -> Option<std::fs::File> {
    let start = Instant::now();
    loop {
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(pipe) {
            return Some(f);
        }
        if start.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn wait_or_kill(child: &mut Child, wait: Duration) {
    let start = Instant::now();
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        if start.elapsed() >= wait {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn pretty_container(fmt: &str) -> String {
    let f = fmt.to_lowercase();
    if f.contains("matroska") || f == "mkv" || f == "webm" {
        "Matroska / WebM".into()
    } else if f.contains("mp4") || f.contains("mov") {
        "MP4 / MOV".into()
    } else if f.contains("avi") {
        "AVI".into()
    } else if f.contains("mpegts") || f.contains("mpeg") {
        "MPEG".into()
    } else if f.contains("flv") {
        "FLV".into()
    } else {
        f.split(',').next().unwrap_or("").to_string()
    }
}

/// 把 mpv 返回的属性值（`PROBE_PROPS` 顺序）整理成 `ProbeData`
pub fn build_probe(got: &[Option<Value>]) -> Result<ProbeData, String> {
    let get = |i: usize| got.get(i).and_then(|v| v.as_ref());
    let duration_s = get(0).and_then(|v| v.as_f64());
    let width = get(1).and_then(|v| v.as_i64());
    let height = get(2).and_then(|v| v.as_i64());
    let fps = get(3).and_then(|v| v.as_f64()).filter(|f| *f > 0.0);
    // 硬解时 mpv 的 pixelformat 会报成硬件后端名（d3d11/cuda/…），不是真正的像素格式
    let pix_fmt = get(4)
        .and_then(|v| v.get("pixelformat"))
        .and_then(|v| v.as_str())
        .filter(|f| {
            !matches!(
                *f,
                "d3d11" | "dxva2" | "cuda" | "nvdec" | "vaapi" | "vdpau" | "videotoolbox"
                    | "mediacodec" | "vulkan" | "drm"
            )
        })
        .map(String::from);

    let mut v_codec: Option<String> = None;
    let mut a_codec: Option<String> = None;
    let mut has_video = false;
    if let Some(list) = get(5).and_then(|v| v.as_array()) {
        for t in list {
            let kind = t.get("type").and_then(|x| x.as_str()).unwrap_or("");
            // 部分 MP4 / Matroska 会把封面图作为 video track 暴露出来，
            // 不能把它当成真正的视频流。
            if kind == "video"
                && (t.get("image").and_then(|x| x.as_bool()) == Some(true)
                    || t.get("albumart").and_then(|x| x.as_bool()) == Some(true))
            {
                continue;
            }
            let codec = t.get("codec").and_then(|x| x.as_str()).map(String::from);
            match kind {
                "video" if !has_video => {
                    has_video = true;
                    v_codec = codec;
                }
                "audio" if a_codec.is_none() => a_codec = codec,
                _ => {}
            }
        }
    }
    if !has_video {
        return Err("未找到视频流".into());
    }

    let container = get(6)
        .and_then(|v| v.as_str())
        .map(pretty_container)
        .unwrap_or_default();

    let file_size = get(7).and_then(|v| v.as_u64());
    let bitrate = match (file_size, duration_s) {
        (Some(sz), Some(d)) if d > 0.0 => Some(((sz as f64 * 8.0) / d) as i64),
        _ => None,
    };
    let taken_at = get(8)
        .and_then(|v| v.get("creation_time"))
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis());

    Ok(ProbeData {
        width,
        height,
        duration_ms: duration_s.map(|s| (s * 1000.0) as i64),
        v_codec,
        a_codec,
        pix_fmt,
        fps,
        bitrate,
        container,
        taken_at,
    })
}

fn run_probe(pipe: &str) -> Result<ProbeData, String> {
    let mut conn = connect_pipe(pipe, Duration::from_secs(3))
        .ok_or_else(|| "连接 mpv 控制通道失败".to_string())?;

    // mpv 在连接建立后还要打开文件，属性只有在 file-loaded 之后才可读。
    // 用独立线程按行读取 IPC 输出，主线程带超时等待事件/响应，避免卡死。
    let reader_conn = conn.try_clone().map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader_conn);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });

    let load_deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let left = load_deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("读取视频信息超时".into());
        }
        match rx.recv_timeout(left) {
            Ok(v) => match v.get("event").and_then(|e| e.as_str()) {
                Some("file-loaded") => break,
                Some("end-file") => {
                    let reason = v
                        .get("reason")
                        .and_then(|r| r.as_str())
                        .unwrap_or("unknown");
                    return Err(format!("无法打开视频文件（{reason}）"));
                }
                _ => {}
            },
            Err(_) => return Err("读取视频信息超时".into()),
        }
    }

    for (i, p) in PROBE_PROPS.iter().enumerate() {
        let line = json!({ "command": ["get_property", p], "request_id": i + 1 });
        conn.write_all(format!("{line}\n").as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let _ = conn.flush();

    let mut got: Vec<Option<Value>> = vec![None; PROBE_PROPS.len()];
    let mut remaining = PROBE_PROPS.len();
    let deadline = Instant::now() + Duration::from_secs(4);
    while remaining > 0 {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let Ok(v) = rx.recv_timeout(left) else { break };
        let Some(rid) = v.get("request_id").and_then(|r| r.as_u64()) else {
            continue;
        };
        let idx = (rid as usize).saturating_sub(1);
        if idx < PROBE_PROPS.len() && got[idx].is_none() {
            got[idx] = Some(if v.get("error").and_then(|e| e.as_str()) == Some("success") {
                v.get("data").cloned().unwrap_or(Value::Null)
            } else {
                Value::Null
            });
            remaining -= 1;
        }
    }
    let _ = conn.write_all(b"{\"command\":[\"quit\"]}\n");
    let _ = conn.flush();
    if remaining > 0 {
        return Err("读取视频信息超时".into());
    }
    build_probe(&got)
}

/// 用 mpv 的 JSON IPC 读取元数据（不真正播放：vo/ao 置空并暂停）
pub fn probe_sync(core: &Core, path: &Path) -> Result<ProbeData, String> {
    let exe = core.mpv.exe()?;
    let pipe = probe_pipe_path();
    let mut cmd = Command::new(exe);
    cmd.args([
        "--no-config",
        "--no-terminal",
        "--vo=null",
        "--ao=null",
        "--pause",
        "--idle=no",
        "--osd-level=0",
        "--cursor-autohide=no",
        "--input-default-bindings=no",
        "--input-vo-keyboard=no",
        "--sub-auto=no",
        "--sid=no",
    ])
    .arg(format!("--input-ipc-server={pipe}"))
    .arg("--")
    .arg(path)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    hide_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("启动 mpv 失败：{e}"))?;

    let res = run_probe(&pipe);
    wait_or_kill(&mut child, Duration::from_millis(500));
    res
}

pub fn spawn_probe_workers(core: Arc<Core>, rx: tokio::sync::mpsc::UnboundedReceiver<i64>) {
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    for _ in 0..2 {
        let core = core.clone();
        let rx = rx.clone();
        tokio::spawn(async move {
            loop {
                let id = {
                    let mut guard = rx.lock().await;
                    guard.recv().await
                };
                let Some(id) = id else { break };
                let Some(item) = catalog::get_item(&core, id) else { continue };
                if item.kind != "video" || item.probe_state != 0 {
                    continue;
                }
                let path = PathBuf::from(&item.path);
                let core2 = core.clone();
                let res = tokio::task::spawn_blocking(move || probe_sync(&core2, &path)).await;
                match res {
                    Ok(Ok(p)) => {
                        catalog::set_probe_result(
                            &core,
                            id,
                            p.width,
                            p.height,
                            p.duration_ms,
                            p.v_codec.as_deref(),
                            p.a_codec.as_deref(),
                            p.taken_at,
                            true,
                        );
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("probe failed for {id}: {e}");
                        catalog::set_probe_result(&core, id, None, None, None, None, None, None, false);
                    }
                    Err(e) => {
                        tracing::warn!("probe task failed for {id}: {e}");
                        continue;
                    }
                }
                core.events.emit(AppEvent::VideoProbed { id });
            }
        });
    }
}

pub async fn video_thumb_bytes(core: &Arc<Core>, item: &Item) -> Result<Vec<u8>, String> {
    let key = media::cache_key(&item.path, item.size, item.mtime_ms);
    let dest = core.paths.video_thumbs_dir.join(format!("{key}.jpg"));
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let lock = core.thumbs.lock_for(&key);
    let _guard = lock.lock().await;
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let _permit = core.thumbs.sem.acquire().await.map_err(|e| e.to_string())?;
    let core2 = core.clone();
    let item2 = item.clone();
    tokio::task::spawn_blocking(move || {
        let start = item2
            .duration_ms
            .map(|d| (d as f64 / 1000.0 * 0.1).min(1.0))
            .unwrap_or(1.0);
        let res = (|| -> Result<Vec<u8>, String> {
            let exe = core2.mpv.exe()?;
            // mpv 的编码模式输出单帧 PNG（480 宽），再在 Rust 侧转成 JPEG 缓存
            let tmp_png = std::env::temp_dir().join(format!("lumolink-vthumb-{key}.png"));
            let _ = std::fs::remove_file(&tmp_png);
            let mut cmd = Command::new(exe);
            cmd.arg("--no-config")
                .arg("--no-terminal")
                .arg(format!("--o={}", tmp_png.display()))
                .args([
                    "--of=image2",
                    "--ofopts=update=1",
                    "--frames=1",
                    &format!("--start={start:.2}"),
                    "--vf=scale=480:-2",
                ])
                .arg("--")
                .arg(&item2.path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            hide_console(&mut cmd);
            let status = cmd.status().map_err(|e| e.to_string())?;
            let png = std::fs::read(&tmp_png).ok();
            let _ = std::fs::remove_file(&tmp_png);
            if !status.success() || png.is_none() {
                return Err("mpv 截图失败".into());
            }
            let img = image::load_from_memory(&png.unwrap())
                .map_err(|e| e.to_string())?
                .to_rgb8();
            let jpeg = media::encode_jpeg(&img, 82);
            let _ = std::fs::create_dir_all(dest.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(&dest, &jpeg);
            Ok(jpeg)
        })();
        match res {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!("video thumb failed {}: {e}", item2.path);
                let ph = media::placeholder_jpeg(480);
                // Cache the placeholder so a failing video doesn't spawn mpv on every request.
                let _ = std::fs::write(&dest, &ph);
                ph
            }
        }
    })
    .await
    .map_err(|e| e.to_string())
}

pub async fn preview_file(core: &Arc<Core>, item: &Item) -> Result<PathBuf, String> {
    let key = media::cache_key(&item.path, item.size, item.mtime_ms);
    let dest = core.paths.video_previews_dir.join(format!("{key}.mp4"));
    let guard = core.thumbs.lock_for(&format!("{key}.mp4")).lock_owned().await;
    if tokio::fs::try_exists(&dest).await.map_err(|e| e.to_string())? {
        return Ok(dest);
    }
    let permit = core.thumbs.sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
    let core2 = core.clone();
    let item2 = item.clone();
    tokio::task::spawn_blocking(move || -> Result<PathBuf, String> {
        // Encoding can outlive the request. Keep the cache lock and permit until mpv exits.
        let (_guard, _permit) = (guard, permit);
        let dur = item2.duration_ms.unwrap_or(0) as f64 / 1000.0;
        let start = if dur > 0.0 {
            (dur * 0.1).min(1.5)
        } else {
            1.0
        };
        let end = start + 4.0;
        let exe = core2.mpv.exe()?;
        std::fs::create_dir_all(&core2.paths.video_previews_dir).map_err(|e| e.to_string())?;
        let partial = dest.with_extension("part");
        let mut cmd = Command::new(exe);
        cmd.arg("--no-config")
            .arg("--no-terminal")
            .arg(format!("--o={}", partial.display()))
            .args([
                "--of=mp4",
                "--ovc=libx264",
                "--ovcopts=preset=veryfast,crf=30",
                "--ofopts=movflags=+faststart",
                "--no-audio",
                &format!("--start={start:.2}"),
                &format!("--end={end:.2}"),
                "--vf=scale=-2:480,format=yuv420p",
            ])
            .arg("--")
            .arg(&item2.path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console(&mut cmd);
        let result = cmd.status().map_err(|e| e.to_string()).and_then(|status| {
            if !status.success() {
                return Err("mpv 预览生成失败".into());
            }
            std::fs::rename(&partial, &dest).map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            let _ = std::fs::remove_file(partial);
            return Err(e);
        }
        Ok(dest)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub size: i64,
    pub duration_ms: i64,
    pub width: i64,
    pub height: i64,
    pub fps: Option<f64>,
    pub bitrate: Option<i64>,
    pub v_codec: String,
    pub a_codec: Option<String>,
    pub pix_fmt: Option<String>,
    pub container: String,
}

/// 同目录下与视频同名的外挂字幕文件（srt / ass / ssa / vtt），返回文件名并排序
pub fn external_subtitles(path: &Path) -> Vec<String> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = file_ext_lower(&p);
        if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
            continue;
        }
        let Some(file_stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        let lower = file_stem.to_lowercase();
        if lower == stem || lower.starts_with(&format!("{stem}.")) {
            if let Some(name) = p.file_name() {
                out.push(name.to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

pub async fn video_info(core: &Arc<Core>, item: &Item) -> Result<VideoInfo, String> {
    let core2 = core.clone();
    let path = PathBuf::from(&item.path);
    let probe = tokio::task::spawn_blocking(move || probe_sync(&core2, &path))
        .await
        .map_err(|e| e.to_string())??;

    Ok(VideoInfo {
        id: item.id,
        name: item.name.clone(),
        path: item.path.clone(),
        size: item.size,
        duration_ms: probe.duration_ms.or(item.duration_ms).unwrap_or(0),
        width: probe.width.or(item.width).unwrap_or(0),
        height: probe.height.or(item.height).unwrap_or(0),
        fps: probe.fps,
        bitrate: probe.bitrate,
        v_codec: probe.v_codec.or_else(|| item.v_codec.clone()).unwrap_or_default(),
        a_codec: probe.a_codec.or_else(|| item.a_codec.clone()),
        pix_fmt: probe.pix_fmt,
        container: probe.container,
    })
}
