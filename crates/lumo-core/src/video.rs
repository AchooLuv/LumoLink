use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use serde::Serialize;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio_stream::wrappers::ReceiverStream;

use crate::catalog::{self, file_ext_lower, Item};
use crate::events::AppEvent;
use crate::media;
use crate::Core;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrack {
    pub key: String,
    pub label: String,
    pub lang: String,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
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
    pub format_long_name: String,
    pub direct_play: bool,
    pub subtitles: Vec<SubtitleTrack>,
    pub video_index: Option<i64>,
    pub audio_index: Option<i64>,
    pub taken_at: Option<i64>,
}

fn parse_rate(s: &str) -> Option<f64> {
    if let Some((n, d)) = s.split_once('/') {
        let n: f64 = n.parse().ok()?;
        let d: f64 = d.parse().ok()?;
        if d == 0.0 || n == 0.0 {
            return None;
        }
        Some(n / d)
    } else {
        s.parse::<f64>().ok()
    }
}

fn lang_display(code: &str) -> String {
    match code.to_lowercase().as_str() {
        "zh" | "zh-cn" | "zh-hans" | "chs" | "chi" | "zho" | "cn" => "中文".into(),
        "zh-tw" | "zh-hant" | "cht" => "繁體中文".into(),
        "en" | "eng" => "English".into(),
        "ja" | "jpn" | "jp" => "日本語".into(),
        "ko" | "kor" => "한국어".into(),
        _ => code.to_string(),
    }
}

fn compute_direct_play(
    ext: &str,
    format_name: &str,
    v_codec: &str,
    pix_fmt: &str,
    a_codec: Option<&str>,
) -> bool {
    let is_mp4 = format_name.contains("mp4") || format_name.contains("mov");
    let is_webm = ext == "webm";
    if !is_mp4 && !is_webm {
        return false;
    }
    let v_ok = match v_codec {
        "h264" => matches!(pix_fmt, "yuv420p" | "yuvj420p"),
        "vp8" | "vp9" | "av1" => pix_fmt == "yuv420p",
        _ => false,
    };
    if !v_ok {
        return false;
    }
    match a_codec {
        None => true,
        Some(a) if is_mp4 => matches!(a, "aac" | "mp3"),
        Some(a) => matches!(a, "opus" | "vorbis"),
    }
}

fn parse_probe(v: &Value, ext: &str) -> ProbeData {
    let format = &v["format"];
    let format_name = format["format_name"].as_str().unwrap_or("").to_string();
    let format_long_name = format["format_long_name"].as_str().unwrap_or("").to_string();
    let mut duration_s = format["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok());
    let mut bitrate = format["bit_rate"].as_str().and_then(|s| s.parse::<i64>().ok());
    let taken_at = format["tags"]["creation_time"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis());

    let mut pd = ProbeData {
        container: format_name.clone(),
        format_long_name,
        taken_at,
        ..Default::default()
    };

    if let Some(streams) = v["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str().unwrap_or("") {
                "video" if pd.video_index.is_none() => {
                    if s["disposition"]["attached_pic"].as_i64().unwrap_or(0) == 1 {
                        continue;
                    }
                    pd.video_index = s["index"].as_i64();
                    pd.width = s["width"].as_i64();
                    pd.height = s["height"].as_i64();
                    pd.v_codec = s["codec_name"].as_str().map(String::from);
                    pd.pix_fmt = s["pix_fmt"].as_str().map(String::from);
                    pd.fps = s["avg_frame_rate"]
                        .as_str()
                        .and_then(parse_rate)
                        .or_else(|| s["r_frame_rate"].as_str().and_then(parse_rate));
                    if duration_s.is_none() {
                        duration_s = s["duration"].as_str().and_then(|x| x.parse::<f64>().ok());
                    }
                    if bitrate.is_none() {
                        bitrate = s["bit_rate"].as_str().and_then(|x| x.parse::<i64>().ok());
                    }
                }
                "audio" if pd.audio_index.is_none() => {
                    pd.audio_index = s["index"].as_i64();
                    pd.a_codec = s["codec_name"].as_str().map(String::from);
                }
                "subtitle" => {
                    let codec = s["codec_name"].as_str().unwrap_or("");
                    if matches!(codec, "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text") {
                        let idx = s["index"].as_i64().unwrap_or(0);
                        let lang = s["tags"]["language"].as_str().unwrap_or("").to_string();
                        let title = s["tags"]["title"].as_str().unwrap_or("").to_string();
                        let label = if !title.is_empty() {
                            title
                        } else if !lang.is_empty() {
                            lang_display(&lang)
                        } else {
                            format!("内嵌字幕 {}", pd.subtitles.len() + 1)
                        };
                        pd.subtitles.push(SubtitleTrack {
                            key: format!("emb:{idx}"),
                            label,
                            lang,
                            source: "embedded".into(),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    pd.duration_ms = duration_s.map(|s| (s * 1000.0) as i64);
    pd.bitrate = bitrate;
    if let (Some(vc), Some(pf)) = (pd.v_codec.as_deref(), pd.pix_fmt.as_deref()) {
        pd.direct_play = compute_direct_play(ext, &format_name, vc, pf, pd.a_codec.as_deref());
    }
    pd
}

pub fn probe_sync(core: &Core, path: &Path) -> Result<ProbeData, String> {
    let exe = core.ffmpeg.ffprobe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    Ok(parse_probe(&value, &file_ext_lower(path)))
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
                            p.direct_play,
                            p.taken_at,
                            true,
                        );
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("probe failed for {id}: {e}");
                        catalog::set_probe_result(&core, id, None, None, None, None, None, false, None, false);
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

fn ffmpeg_no_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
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
        let res = (|| -> Result<(), String> {
            let exe = core2.ffmpeg.ffmpeg()?;
            let mut cmd = std::process::Command::new(exe);
            cmd.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{start:.2}"),
                "-i",
                &item2.path,
                "-frames:v",
                "1",
                "-vf",
                "scale=480:-2",
                "-q:v",
                "3",
                "-y",
                &dest.to_string_lossy(),
            ]);
            ffmpeg_no_window(&mut cmd);
            let status = cmd.status().map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("ffmpeg thumb failed".into());
            }
            Ok(())
        })();
        match res {
            Ok(()) => std::fs::read(&dest).unwrap_or_else(|_| media::placeholder_jpeg(480)),
            Err(e) => {
                tracing::warn!("video thumb failed {}: {e}", item2.path);
                let ph = media::placeholder_jpeg(480);
                // Cache the placeholder so a failing video doesn't spawn ffmpeg on every request.
                let _ = std::fs::write(&dest, &ph);
                ph
            }
        }
    })
    .await
    .map_err(|e| e.to_string())
}

pub async fn preview_bytes(core: &Arc<Core>, item: &Item) -> Result<Vec<u8>, String> {
    let key = media::cache_key(&item.path, item.size, item.mtime_ms);
    let dest = core.paths.video_previews_dir.join(format!("{key}.mp4"));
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
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let start = item2
            .duration_ms
            .map(|d| (d as f64 / 1000.0 * 0.1).min(1.5))
            .unwrap_or(1.0);
        let exe = core2.ffmpeg.ffmpeg()?;
        let mut cmd = std::process::Command::new(exe);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{start:.2}"),
            "-i",
            &item2.path,
            "-t",
            "4",
            "-an",
            "-vf",
            "scale=-2:480",
            "-c:v",
            "libopenh264",
            "-b:v",
            "900k",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-y",
            &dest.to_string_lossy(),
        ]);
        ffmpeg_no_window(&mut cmd);
        let status = cmd.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("ffmpeg preview failed".into());
        }
        std::fs::read(&dest).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Live transcode stream: fragmented MP4 starting at `t` seconds.
pub fn stream_response(core: &Arc<Core>, item: &Item, t: f64) -> Result<Response, String> {
    let exe = core.ffmpeg.ffmpeg()?.clone();
    let t = t.max(0.0);
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{t:.3}"),
        "-i",
        &item.path,
        "-map",
        "0:v:0",
        "-map",
        "0:a:0?",
        "-c:v",
        "libopenh264",
        "-b:v",
        "2500k",
        "-maxrate",
        "4000k",
        "-bufsize",
        "8000k",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "48",
        "-c:a",
        "aac",
        "-b:a",
        "160k",
        "-ac",
        "2",
        "-movflags",
        "frag_keyframe+empty_moov+default_base_moof",
        "-f",
        "mp4",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(64);
    tokio::spawn(async move {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(Ok(Bytes::copy_from_slice(&buf[..n]))).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e)).await;
                    break;
                }
            }
        }
        let _ = child.kill().await;
        let _ = child.wait().await;
    });
    let body = Body::from_stream(ReceiverStream::new(rx));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .map_err(|e| e.to_string())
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
    pub direct_play: bool,
    pub subtitles: Vec<SubtitleTrack>,
}

fn external_subtitles(path: &Path) -> Vec<SubtitleTrack> {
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
        let (lang, label) = if lower == stem {
            (String::new(), format!("外挂字幕 ({})", ext.to_uppercase()))
        } else if let Some(rest) = lower.strip_prefix(&format!("{stem}.")) {
            (rest.to_string(), format!("{} ({})", lang_display(rest), rest))
        } else {
            continue;
        };
        let file_name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        out.push(SubtitleTrack {
            key: format!("ext:{file_name}"),
            label,
            lang,
            source: "external".into(),
        });
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

pub async fn video_info(core: &Arc<Core>, item: &Item) -> Result<VideoInfo, String> {
    let core2 = core.clone();
    let path = PathBuf::from(&item.path);
    let probe = tokio::task::spawn_blocking(move || probe_sync(&core2, &path))
        .await
        .map_err(|e| e.to_string())??;

    let mut subtitles = external_subtitles(Path::new(&item.path));
    subtitles.extend(probe.subtitles.iter().cloned());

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
        container: if probe.format_long_name.is_empty() {
            probe.container
        } else {
            probe.format_long_name
        },
        direct_play: probe.direct_play,
        subtitles,
    })
}

fn srt_to_vtt(text: &str) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for line in text.lines() {
        if line.contains("-->") {
            out.push_str(&line.replace(',', "."));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn ass_time_to_vtt(s: &str) -> String {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() != 3 {
        return "00:00:00.000".into();
    }
    let h: u32 = parts[0].parse().unwrap_or(0);
    let m: u32 = parts[1].parse().unwrap_or(0);
    let (sec, frac) = match parts[2].split_once('.') {
        Some((a, b)) => (a, b),
        None => (parts[2], "0"),
    };
    let sec: u32 = sec.parse().unwrap_or(0);
    let frac_digits: String = frac.chars().take(2).collect();
    let frac_num: u32 = frac_digits.parse().unwrap_or(0);
    let ms = if frac_digits.len() == 1 { frac_num * 100 } else { frac_num * 10 };
    format!("{h:02}:{m:02}:{sec:02}.{ms:03}")
}

fn strip_ass_tags(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut in_tag = false;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '{' {
            in_tag = true;
            i += 1;
            continue;
        }
        if c == '}' && in_tag {
            in_tag = false;
            i += 1;
            continue;
        }
        if in_tag {
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'N' | 'n' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                'h' => {
                    out.push(' ');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn ass_to_vtt(text: &str) -> String {
    let mut out = String::from("WEBVTT\n\n");
    let mut in_events = false;
    let mut field_count = 10usize;
    let (mut start_i, mut end_i, mut text_i) = (1usize, 2usize, 9usize);
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.starts_with('[') {
            in_events = line.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Format:") {
            let fields: Vec<String> = rest.split(',').map(|s| s.trim().to_lowercase()).collect();
            if !fields.is_empty() {
                field_count = fields.len();
                start_i = fields.iter().position(|f| f == "start").unwrap_or(1);
                end_i = fields.iter().position(|f| f == "end").unwrap_or(2);
                text_i = fields.iter().position(|f| f == "text").unwrap_or(fields.len() - 1);
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(field_count.max(2), ',').collect();
        if parts.len() <= start_i || parts.len() <= end_i || parts.len() <= text_i {
            continue;
        }
        let start = ass_time_to_vtt(parts[start_i]);
        let end = ass_time_to_vtt(parts[end_i]);
        let clean = strip_ass_tags(parts[text_i]);
        if clean.trim().is_empty() {
            continue;
        }
        out.push_str(&format!("{start} --> {end}\n{clean}\n\n"));
    }
    out
}

pub async fn subtitle_vtt(core: &Arc<Core>, item: &Item, key: &str) -> Result<String, String> {
    if let Some(file_name) = key.strip_prefix("ext:") {
        if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
            return Err("invalid subtitle key".into());
        }
        let path = Path::new(&item.path)
            .parent()
            .ok_or_else(|| "no parent".to_string())?
            .join(file_name);
        let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
        let text = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                let raw = e.into_bytes();
                let (decoded, _, _) = encoding_rs::GBK.decode(&raw);
                decoded.into_owned()
            }
        };
        let text = text.trim_start_matches('\u{feff}').to_string();
        let ext = file_ext_lower(&path);
        return Ok(match ext.as_str() {
            "vtt" => {
                if text.trim_start().starts_with("WEBVTT") {
                    text
                } else {
                    format!("WEBVTT\n\n{text}")
                }
            }
            "srt" => srt_to_vtt(&text),
            "ass" | "ssa" => ass_to_vtt(&text),
            _ => return Err("unsupported subtitle".into()),
        });
    }
    if let Some(idx) = key.strip_prefix("emb:") {
        let idx: i64 = idx.parse().map_err(|_| "invalid subtitle index".to_string())?;
        let core2 = core.clone();
        let path = PathBuf::from(&item.path);
        let text = tokio::task::spawn_blocking(move || -> Result<String, String> {
            let exe = core2.ffmpeg.ffmpeg()?;
            let mut cmd = std::process::Command::new(exe);
            cmd.args([
                "-v",
                "error",
                "-i",
                &path.to_string_lossy(),
                "-map",
                &format!("0:{idx}"),
                "-f",
                "webvtt",
                "pipe:1",
            ])
            .stdin(Stdio::null());
            ffmpeg_no_window(&mut cmd);
            let out = cmd.output().map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err("subtitle extract failed".into());
            }
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        })
        .await
        .map_err(|e| e.to_string())??;
        return Ok(text);
    }
    Err("unknown subtitle key".into())
}
