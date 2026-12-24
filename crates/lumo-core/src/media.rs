use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::catalog::{self, file_ext_lower, is_raw_ext, Item};
use crate::Core;

pub struct ThumbService {
    pub sem: Arc<Semaphore>,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    proxy_mem: Mutex<VecDeque<((i64, u32), Arc<RgbImage>)>>,
}

impl ThumbService {
    pub fn new() -> Self {
        let permits = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 6);
        Self {
            sem: Arc::new(Semaphore::new(permits)),
            locks: Mutex::new(HashMap::new()),
            proxy_mem: Mutex::new(VecDeque::new()),
        }
    }

    pub fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.locks.lock().unwrap();
        if map.len() > 512 {
            map.retain(|_, v| Arc::strong_count(v) > 1);
        }
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub fn cached_proxy(&self, id: i64, size: u32) -> Option<Arc<RgbImage>> {
        let mem = self.proxy_mem.lock().unwrap();
        mem.iter()
            .find(|((item_id, s), _)| *item_id == id && *s == size)
            .map(|(_, img)| img.clone())
    }

    pub fn put_proxy(&self, id: i64, size: u32, img: Arc<RgbImage>) {
        let mut mem = self.proxy_mem.lock().unwrap();
        mem.retain(|((item_id, s), _)| !(*item_id == id && *s == size));
        mem.push_back(((id, size), img));
        while mem.len() > 6 {
            mem.pop_front();
        }
    }
}

impl Default for ThumbService {
    fn default() -> Self {
        Self::new()
    }
}

pub fn cache_key(path: &str, size: i64, mtime_ms: i64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    hasher.update(b"|");
    hasher.update(size.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(mtime_ms.to_string().as_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..12])
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    let _ = enc.encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8);
    buf
}

fn fit_within(img: &RgbImage, max_side: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if w <= max_side && h <= max_side {
        return img.clone();
    }
    let scale = max_side as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(img, nw, nh, FilterType::Triangle)
}

pub fn placeholder_jpeg(size: u32) -> Vec<u8> {
    let w = size.max(64);
    let h = (w * 2) / 3;
    let mut img = RgbImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let t = (x as f32 / w as f32 + y as f32 / h as f32) * 0.5;
        let r = (18.0 + 18.0 * t) as u8;
        let g = (20.0 + 16.0 * t) as u8;
        let b = (30.0 + 26.0 * t) as u8;
        *px = image::Rgb([r, g, b]);
    }
    encode_jpeg(&img, 78)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// RAW files (NEF / CR2 / ARW / DNG / ...) embed a JPEG preview; pick the largest one.
fn decode_raw_preview(path: &Path) -> Option<RgbImage> {
    let file = std::fs::File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(64 * 1024 * 1024).read_to_end(&mut data).ok()?;

    let mut best: Option<(usize, usize)> = None;
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 && data[i + 2] == 0xFF {
            if let Some(pos) = find_subslice(&data[i + 3..], &[0xFF, 0xD9]) {
                let end = i + 3 + pos + 2;
                let len = end - i;
                if len > 4096 && best.map_or(true, |(bs, be)| len > be - bs) {
                    best = Some((i, end));
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    let (start, end) = best?;
    let img = image::load_from_memory(&data[start..end]).ok()?;
    Some(img.to_rgb8())
}

pub fn decode_image_rgb(path: &Path) -> Result<RgbImage, String> {
    let ext = file_ext_lower(path);
    if is_raw_ext(&ext) {
        if let Some(img) = decode_raw_preview(path) {
            return Ok(img);
        }
    }
    let reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    img.apply_orientation(orientation);
    Ok(img.to_rgb8())
}

fn write_cache_file(dest: &Path, bytes: &[u8]) {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(dest, bytes).is_err() {
        tracing::warn!("failed to write thumb cache: {}", dest.display());
    }
}

fn generate_thumb_blocking(src: &Path, dest: &Path, size: u32, quality: u8) -> Vec<u8> {
    let bytes = match decode_image_rgb(src) {
        Ok(img) => {
            let resized = fit_within(&img, size);
            encode_jpeg(&resized, quality)
        }
        Err(e) => {
            tracing::warn!("decode failed {}: {e}", src.display());
            placeholder_jpeg(size)
        }
    };
    // Cache failures as placeholder too, so a broken/unsupported file isn't decoded on every request.
    write_cache_file(dest, &bytes);
    bytes
}

/// Returns thumbnail bytes for an image item. Videos are handled in `video`.
pub async fn thumb_bytes(core: &Arc<Core>, id: i64, size: u32) -> Result<Vec<u8>, String> {
    let item = catalog::get_item(core, id).ok_or_else(|| "not found".to_string())?;
    if item.kind == "video" {
        return crate::video::video_thumb_bytes(core, &item).await;
    }
    let size = size.clamp(64, 1280);
    let key = cache_key(&item.path, item.size, item.mtime_ms);
    let dest = core.paths.thumbs_dir.join(format!("{key}_{size}.jpg"));
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let lock = core.thumbs.lock_for(&key);
    let _guard = lock.lock().await;
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let _permit = core.thumbs.sem.acquire().await.map_err(|e| e.to_string())?;
    let src = item.path.clone();
    tokio::task::spawn_blocking(move || generate_thumb_blocking(Path::new(&src), &dest, size, 82))
        .await
        .map_err(|e| e.to_string())
}

/// Detail proxy: downscaled copy (max side `max_side`) used by the viewer and filter preview.
pub async fn proxy_bytes(core: &Arc<Core>, id: i64, max_side: u32) -> Result<Vec<u8>, String> {
    let item = catalog::get_item(core, id).ok_or_else(|| "not found".to_string())?;
    if item.kind != "image" {
        return Err("not an image".into());
    }
    let max_side = max_side.clamp(256, 4096);
    let key = cache_key(&item.path, item.size, item.mtime_ms);
    let dest = core.paths.thumbs_dir.join(format!("{key}_{max_side}.jpg"));
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let lock = core.thumbs.lock_for(&key);
    let _guard = lock.lock().await;
    if let Ok(bytes) = tokio::fs::read(&dest).await {
        return Ok(bytes);
    }
    let _permit = core.thumbs.sem.acquire().await.map_err(|e| e.to_string())?;
    let src = item.path.clone();
    tokio::task::spawn_blocking(move || generate_thumb_blocking(Path::new(&src), &dest, max_side, 88))
        .await
        .map_err(|e| e.to_string())
}

/// Decoded proxy image kept in a tiny in-memory LRU for filter rendering.
pub async fn proxy_rgb(core: &Arc<Core>, id: i64, max_side: u32) -> Result<Arc<RgbImage>, String> {
    if let Some(img) = core.thumbs.cached_proxy(id, max_side) {
        return Ok(img);
    }
    let bytes = proxy_bytes(core, id, max_side).await?;
    let img = tokio::task::spawn_blocking(move || image::load_from_memory(&bytes).map(|d| d.to_rgb8()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let img = Arc::new(img);
    core.thumbs.put_proxy(id, max_side, img.clone());
    Ok(img)
}

// ---------------------------------------------------------------------------
// EXIF / image detail
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DetailRow {
    pub label: String,
    pub value: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImageDetail {
    pub item: Item,
    pub file_rows: Vec<DetailRow>,
    pub camera_rows: Vec<DetailRow>,
    pub extra_rows: Vec<DetailRow>,
}

pub fn format_size(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{:.0} B", b)
    }
}

fn fmt_ts(ms: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

fn trim_num(v: f64) -> String {
    if (v.fract()).abs() < 0.05 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

fn rat(v: &exif::Rational) -> f64 {
    if v.denom == 0 {
        0.0
    } else {
        v.num as f64 / v.denom as f64
    }
}

fn first_rat(value: &exif::Value) -> Option<f64> {
    match value {
        exif::Value::Rational(arr) => arr.first().map(rat),
        exif::Value::SRational(arr) => arr.first().map(|r| {
            if r.denom == 0 {
                0.0
            } else {
                r.num as f64 / r.denom as f64
            }
        }),
        _ => None,
    }
}

fn field_text(exif: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let f = exif.get_field(tag, exif::In::PRIMARY)?;
    let s = f.display_value().to_string();
    let s = s.trim().trim_matches('"').trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn parse_gps_coord(exif: &exif::Exif, coord_tag: exif::Tag, ref_tag: exif::Tag) -> Option<f64> {
    let f = exif.get_field(coord_tag, exif::In::PRIMARY)?;
    let exif::Value::Rational(arr) = &f.value else {
        return None;
    };
    if arr.len() < 3 {
        return None;
    }
    let mut deg = rat(&arr[0]) + rat(&arr[1]) / 60.0 + rat(&arr[2]) / 3600.0;
    if let Some(r) = exif.get_field(ref_tag, exif::In::PRIMARY) {
        let text = r.display_value().to_string().to_uppercase();
        if text.contains('S') || text.contains('W') {
            deg = -deg;
        }
    }
    Some(deg)
}

pub fn image_detail(core: &Core, id: i64) -> Result<ImageDetail, String> {
    let item = catalog::get_item(core, id).ok_or_else(|| "图片不存在".to_string())?;

    let mut file_rows = vec![
        DetailRow { label: "文件名".into(), value: item.name.clone() },
        DetailRow { label: "根目录".into(), value: item.root_name.clone() },
    ];
    if let Some(parent) = Path::new(&item.rel_path).parent() {
        let p = parent.to_string_lossy();
        if !p.is_empty() {
            file_rows.push(DetailRow { label: "子目录".into(), value: p.to_string() });
        }
    }
    if let (Some(w), Some(h)) = (item.width, item.height) {
        file_rows.push(DetailRow { label: "尺寸".into(), value: format!("{w} × {h}") });
    }
    file_rows.push(DetailRow { label: "大小".into(), value: format_size(item.size) });
    file_rows.push(DetailRow {
        label: "格式".into(),
        value: file_ext_lower(Path::new(&item.name)).to_uppercase(),
    });
    file_rows.push(DetailRow { label: "修改时间".into(), value: fmt_ts(item.mtime_ms) });
    if let Some(t) = item.taken_at {
        file_rows.push(DetailRow { label: "拍摄时间".into(), value: fmt_ts(t) });
    }
    file_rows.push(DetailRow { label: "完整路径".into(), value: item.path.clone() });

    let mut camera_rows: Vec<DetailRow> = Vec::new();
    let mut extra_rows: Vec<DetailRow> = Vec::new();

    let exif_data = std::fs::File::open(&item.path)
        .ok()
        .and_then(|file| {
            let mut reader = std::io::BufReader::new(file);
            exif::Reader::new().read_from_container(&mut reader).ok()
        });

    if let Some(exif) = exif_data {
        use exif::Tag;
        // Camera
        let make = field_text(&exif, Tag::Make).unwrap_or_default();
        let model = field_text(&exif, Tag::Model).unwrap_or_default();
        let camera = match (make.is_empty(), model.is_empty()) {
            (false, false) => {
                if model.to_lowercase().starts_with(&make.to_lowercase()) {
                    model.clone()
                } else {
                    format!("{make} {model}")
                }
            }
            (false, true) => make.clone(),
            (true, false) => model.clone(),
            _ => String::new(),
        };
        if !camera.is_empty() {
            camera_rows.push(DetailRow { label: "相机".into(), value: camera });
        }
        if let Some(lens) = field_text(&exif, Tag::LensModel).or_else(|| field_text(&exif, Tag::LensMake)) {
            camera_rows.push(DetailRow { label: "镜头".into(), value: lens });
        }
        // Focal length
        if let Some(f) = exif.get_field(Tag::FocalLength, exif::In::PRIMARY) {
            if let Some(v) = first_rat(&f.value) {
                let mut s = format!("{} mm", trim_num(v));
                if let Some(eq) = exif.get_field(Tag::FocalLengthIn35mmFilm, exif::In::PRIMARY) {
                    if let exif::Value::Short(v) = &eq.value {
                        if let Some(eq_mm) = v.first().filter(|n| **n > 0) {
                            s.push_str(&format!("（等效 {eq_mm} mm）"));
                        }
                    }
                }
                camera_rows.push(DetailRow { label: "焦距".into(), value: s });
            }
        }
        // Aperture
        if let Some(f) = exif.get_field(Tag::FNumber, exif::In::PRIMARY) {
            if let Some(v) = first_rat(&f.value) {
                camera_rows.push(DetailRow { label: "光圈".into(), value: format!("f/{}", trim_num(v)) });
            }
        }
        // Shutter
        if let Some(f) = exif.get_field(Tag::ExposureTime, exif::In::PRIMARY) {
            if let Some(v) = first_rat(&f.value) {
                let s = if v > 0.0 && v < 1.0 {
                    format!("1/{} s", (1.0 / v).round() as i64)
                } else {
                    format!("{} s", trim_num(v))
                };
                camera_rows.push(DetailRow { label: "快门".into(), value: s });
            }
        }
        // ISO
        if let Some(f) = exif.get_field(Tag::PhotographicSensitivity, exif::In::PRIMARY) {
            let s = match &f.value {
                exif::Value::Short(v) => v.first().map(|n| format!("ISO {n}")),
                exif::Value::Long(v) => v.first().map(|n| format!("ISO {n}")),
                _ => Some(f.display_value().to_string()),
            };
            if let Some(s) = s {
                camera_rows.push(DetailRow { label: "ISO".into(), value: s });
            }
        }
        // Exposure bias
        if let Some(f) = exif.get_field(Tag::ExposureBiasValue, exif::In::PRIMARY) {
            if let Some(v) = first_rat(&f.value) {
                if v.abs() > 0.001 {
                    camera_rows.push(DetailRow { label: "曝光补偿".into(), value: format!("{v:+.1} EV") });
                }
            }
        }
        // Color space
        if let Some(f) = exif.get_field(Tag::ColorSpace, exif::In::PRIMARY) {
            if let exif::Value::Short(v) = &f.value {
                let s = match v.first() {
                    Some(1) => "sRGB",
                    Some(0xFFFF) => "未校准",
                    _ => "其它",
                };
                camera_rows.push(DetailRow { label: "色彩空间".into(), value: s.to_string() });
            }
        }
        if let Some(sw) = field_text(&exif, Tag::Software) {
            camera_rows.push(DetailRow { label: "软件".into(), value: sw });
        }
        // Extra
        if let Some(a) = field_text(&exif, Tag::Artist) {
            extra_rows.push(DetailRow { label: "作者".into(), value: a });
        }
        if let Some(c) = field_text(&exif, Tag::Copyright) {
            extra_rows.push(DetailRow { label: "版权".into(), value: c });
        }
        if let Some(lat) = parse_gps_coord(&exif, Tag::GPSLatitude, Tag::GPSLatitudeRef) {
            extra_rows.push(DetailRow { label: "GPS 纬度".into(), value: format!("{lat:.6}") });
        }
        if let Some(lon) = parse_gps_coord(&exif, Tag::GPSLongitude, Tag::GPSLongitudeRef) {
            extra_rows.push(DetailRow { label: "GPS 经度".into(), value: format!("{lon:.6}") });
        }
    }

    Ok(ImageDetail {
        item,
        file_rows,
        camera_rows,
        extra_rows,
    })
}

/// Remove cached files when the cache directory exceeds the configured limit.
pub fn cleanup_cache(core: &Arc<Core>, max_bytes: u64) -> u64 {
    fn walk(dir: &Path, out: &mut Vec<(u64, std::time::SystemTime, std::path::PathBuf)>, total: &mut u64) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(&path, out, total);
            } else if meta.is_file() {
                let size = meta.len();
                *total += size;
                out.push((size, meta.modified().unwrap_or(std::time::UNIX_EPOCH), path));
            }
        }
    }
    let mut files = Vec::new();
    let mut total = 0u64;
    walk(&core.paths.cache_dir, &mut files, &mut total);
    if total <= max_bytes {
        return 0;
    }
    files.sort_by_key(|(_, t, _)| *t);
    let mut freed = 0u64;
    for (size, _, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
            freed += size;
        }
    }
    freed
}

pub fn cache_stats(core: &Core) -> (u64, u64) {
    fn walk(dir: &Path, files: &mut u64, bytes: &mut u64) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                walk(&path, files, bytes);
            } else if meta.is_file() {
                *files += 1;
                *bytes += meta.len();
            }
        }
    }
    let mut files = 0;
    let mut bytes = 0;
    walk(&core.paths.cache_dir, &mut files, &mut bytes);
    (bytes, files)
}

pub fn clear_cache(core: &Core) -> u64 {
    fn remove_dir_contents(dir: &Path) -> u64 {
        let mut freed = 0;
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                freed += remove_dir_contents(&path);
                let _ = std::fs::remove_dir(&path);
            } else if std::fs::remove_file(&path).is_ok() {
                freed += meta.len();
            }
        }
        freed
    }
    remove_dir_contents(&core.paths.cache_dir)
}
