use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::db::Db;
use crate::events::AppEvent;
use crate::video::ProbeData;
use crate::Core;

pub const PALETTE: [&str; 8] = [
    "#6EE7F9", "#8B5CF6", "#F472B6", "#34D399", "#FBBF24", "#60A5FA", "#FB7185", "#A3E635",
];

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "avif", "nef", "nrw", "cr2",
    "cr3", "arw", "raf", "dng", "orf", "rw2",
];

const VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "avi", "webm", "wmv", "flv", "mts", "m2ts", "ts", "3gp", "mpg",
    "mpeg",
];

pub fn is_image_ext(ext: &str) -> bool {
    IMAGE_EXTS.contains(&ext)
}

pub fn is_video_ext(ext: &str) -> bool {
    VIDEO_EXTS.contains(&ext)
}

pub fn is_raw_ext(ext: &str) -> bool {
    matches!(
        ext,
        "nef" | "nrw" | "cr2" | "cr3" | "arw" | "raf" | "dng" | "orf" | "rw2"
    )
}

pub fn file_ext_lower(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn system_time_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: i64,
    pub scope: String,
    pub path: String,
    pub name: String,
    pub color: String,
    pub max_depth: i64,
    pub created_at: i64,
    pub count: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub root_id: i64,
    pub root_name: String,
    pub root_color: String,
    pub scope: String,
    pub rel_path: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: i64,
    pub mtime_ms: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub taken_at: Option<i64>,
    pub duration_ms: Option<i64>,
    pub v_codec: Option<String>,
    pub a_codec: Option<String>,
    pub probe_state: i64,
}

fn file_name_of(rel: &str) -> String {
    rel.rsplit(['\\', '/']).next().unwrap_or(rel).to_string()
}

fn map_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    let rel_path: String = row.get(5)?;
    let root_path: String = row.get(16)?;
    let abs = Path::new(&root_path).join(&rel_path);
    Ok(Item {
        id: row.get(0)?,
        root_id: row.get(1)?,
        root_name: row.get(2)?,
        root_color: row.get(3)?,
        scope: row.get(4)?,
        name: file_name_of(&rel_path),
        rel_path,
        path: abs.to_string_lossy().to_string(),
        kind: row.get(6)?,
        size: row.get(7)?,
        mtime_ms: row.get(8)?,
        width: row.get(9)?,
        height: row.get(10)?,
        taken_at: row.get(11)?,
        duration_ms: row.get(12)?,
        v_codec: row.get(13)?,
        a_codec: row.get(14)?,
        probe_state: row.get(15)?,
    })
}

const ITEM_SELECT: &str = "SELECT i.id, i.root_id, r.name, r.color, r.scope, i.rel_path, i.kind, i.size, i.mtime_ms, i.width, i.height, i.taken_at, i.duration_ms, i.v_codec, i.a_codec, i.probe_state, r.path FROM items i JOIN roots r ON r.id = i.root_id";

pub fn list_roots(core: &Core, scope: &str) -> Result<Vec<Root>, String> {
    core.db
        .with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT r.id, r.scope, r.path, r.name, r.color, r.max_depth, r.created_at,
                        (SELECT COUNT(*) FROM items i WHERE i.root_id = r.id) AS cnt
                 FROM roots r WHERE r.scope = ?1 ORDER BY r.id",
            )?;
            let rows = stmt.query_map([scope], |row| {
                Ok(Root {
                    id: row.get(0)?,
                    scope: row.get(1)?,
                    path: row.get(2)?,
                    name: row.get(3)?,
                    color: row.get(4)?,
                    max_depth: row.get(5)?,
                    created_at: row.get(6)?,
                    count: row.get(7)?,
                })
            })?;
            rows.collect()
        })
        .map_err(|e| e.to_string())
}

pub fn get_root(core: &Core, id: i64) -> Option<Root> {
    core.db
        .with(|conn| {
            conn.query_row(
                "SELECT r.id, r.scope, r.path, r.name, r.color, r.max_depth, r.created_at,
                        (SELECT COUNT(*) FROM items i WHERE i.root_id = r.id)
                 FROM roots r WHERE r.id = ?1",
                [id],
                |row| {
                    Ok(Root {
                        id: row.get(0)?,
                        scope: row.get(1)?,
                        path: row.get(2)?,
                        name: row.get(3)?,
                        color: row.get(4)?,
                        max_depth: row.get(5)?,
                        created_at: row.get(6)?,
                        count: row.get(7)?,
                    })
                },
            )
            .optional()
        })
        .ok()
        .flatten()
}

fn norm_path(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

fn overlaps(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a_child = a.starts_with(b) && a.as_bytes().get(b.len()).is_some_and(|c| *c == b'\\' || *c == b'/');
    let b_child = b.starts_with(a) && b.as_bytes().get(a.len()).is_some_and(|c| *c == b'\\' || *c == b'/');
    a_child || b_child
}

pub fn add_root(core: &Core, scope: &str, raw_path: &str, max_depth: i64) -> Result<Root, String> {
    if scope != "image" && scope != "video" {
        return Err("无效的媒体类型".into());
    }
    let depth = max_depth.clamp(1, 10);
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("路径为空".into());
    }
    let canonical = dunce::canonicalize(Path::new(trimmed)).map_err(|_| "文件夹不存在或无法访问".to_string())?;
    if !canonical.is_dir() {
        return Err("所选路径不是文件夹".into());
    }
    let new_norm = norm_path(&canonical);

    let existing = list_roots(core, scope)?;
    for root in &existing {
        let old_norm = norm_path(Path::new(&root.path));
        if old_norm == new_norm {
            return Err(format!("该文件夹已在列表中：{}", root.name));
        }
        if overlaps(&new_norm, &old_norm) {
            return Err(format!(
                "不能添加已有目录的子目录或父目录（与「{}」重叠）",
                root.name
            ));
        }
    }

    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| canonical.to_string_lossy().to_string());
    let color = PALETTE[existing.len() % PALETTE.len()].to_string();
    let path_str = canonical.to_string_lossy().to_string();

    let id = core
        .db
        .with(|conn| {
            conn.execute(
                "INSERT INTO roots(scope, path, name, color, max_depth, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![scope, path_str, name, color, depth, now_ms()],
            )?;
            Ok(conn.last_insert_rowid())
        })
        .map_err(|e| e.to_string())?;

    get_root(core, id).ok_or_else(|| "创建失败".to_string())
}

pub fn remove_root(core: &Core, id: i64) -> Result<(), String> {
    core.db
        .with(|conn| conn.execute("DELETE FROM roots WHERE id = ?1", [id]))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_root_depth(core: &Core, id: i64, depth: i64) -> Result<(), String> {
    let depth = depth.clamp(1, 10);
    core.db
        .with(|conn| conn.execute("UPDATE roots SET max_depth = ?1 WHERE id = ?2", params![depth, id]))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_item(core: &Core, id: i64) -> Option<Item> {
    get_item_from_db(&core.db, id).ok().flatten()
}

fn get_item_from_db(db: &Db, id: i64) -> rusqlite::Result<Option<Item>> {
    db.with(|conn| {
        conn.query_row(&format!("{ITEM_SELECT} WHERE i.id = ?1"), [id], map_item)
            .optional()
    })
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueryParams {
    pub scope: String,
    #[serde(default)]
    pub root_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub offset: i64,
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_limit() -> i64 {
    200
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub total: i64,
    pub items: Vec<Item>,
}

pub fn query_items(core: &Core, params: &QueryParams) -> Result<QueryResult, String> {
    // `i.kind` mirrors `r.scope` and lets SQLite use the (kind, ...) indexes for sorting.
    let mut cond = String::from(" WHERE i.kind = ? AND r.scope = ?");
    let mut args: Vec<Value> = vec![params.scope.clone().into(), params.scope.clone().into()];

    if let Some(ids) = params.root_ids.as_ref().filter(|ids| !ids.is_empty()) {
        let placeholders = vec!["?"; ids.len()].join(",");
        cond.push_str(&format!(" AND i.root_id IN ({placeholders})"));
        for id in ids {
            args.push((*id).into());
        }
    }
    if let Some(search) = params.search.as_ref() {
        let q = search.trim();
        if !q.is_empty() {
            cond.push_str(" AND i.rel_path LIKE ? ESCAPE '\\'");
            let escaped = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            args.push(format!("%{escaped}%").into());
        }
    }

    let order = match params.sort.as_deref().unwrap_or("mtime") {
        "taken" => "COALESCE(i.taken_at, i.mtime_ms) DESC, i.id DESC",
        "name" => "i.rel_path COLLATE NOCASE ASC, i.id ASC",
        "size" => "i.size DESC, i.id DESC",
        "oldest" => "i.mtime_ms ASC, i.id ASC",
        _ => "i.mtime_ms DESC, i.id DESC",
    };

    let limit = params.limit.clamp(1, 500);
    let offset = params.offset.max(0);

    core.db
        .with(|conn| {
            let total: i64 = conn.query_row(
                &format!("SELECT COUNT(*) FROM items i JOIN roots r ON r.id = i.root_id{cond}"),
                params_from_iter(args.iter()),
                |row| row.get(0),
            )?;
            let mut stmt = conn.prepare(&format!(
                "{ITEM_SELECT}{cond} ORDER BY {order} LIMIT ? OFFSET ?"
            ))?;
            let mut query_args = args.clone();
            query_args.push(limit.into());
            query_args.push(offset.into());
            let items = stmt
                .query_map(params_from_iter(query_args.iter()), map_item)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(QueryResult { total, items })
        })
        .map_err(|e| e.to_string())
}

pub fn pending_video_ids(core: &Core, root_id: Option<i64>) -> Vec<i64> {
    pending_video_ids_in_db(&core.db, root_id)
}

fn pending_video_ids_in_db(db: &Db, root_id: Option<i64>) -> Vec<i64> {
    db
        .with(|conn| {
            let (sql, args): (&str, Vec<Value>) = match root_id {
                Some(rid) => (
                    "SELECT id FROM items WHERE kind = 'video' AND probe_state = 0 AND root_id = ?1 ORDER BY id",
                    vec![rid.into()],
                ),
                None => (
                    "SELECT id FROM items WHERE kind = 'video' AND probe_state = 0 ORDER BY id",
                    vec![],
                ),
            };
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params_from_iter(args.iter()), |r| r.get::<_, i64>(0))?;
            rows.collect()
        })
        .unwrap_or_default()
}

pub(crate) fn set_probe_result(
    db: &Db,
    item: &Item,
    probe: Option<&ProbeData>,
) -> rusqlite::Result<bool> {
    let state = if probe.is_some() { 1 } else { 2 };
    db.with(|conn| {
        conn.execute(
            "UPDATE items SET width = COALESCE(?1, width), height = COALESCE(?2, height), duration_ms = ?3,
                    v_codec = ?4, a_codec = ?5, taken_at = COALESCE(taken_at, ?6), probe_state = ?7
             WHERE id = ?8 AND size = ?9 AND mtime_ms = ?10 AND kind = 'video' AND probe_state = 0",
            params![
                probe.and_then(|p| p.width),
                probe.and_then(|p| p.height),
                probe.and_then(|p| p.duration_ms),
                probe.and_then(|p| p.v_codec.as_deref()),
                probe.and_then(|p| p.a_codec.as_deref()),
                probe.and_then(|p| p.taken_at),
                state,
                item.id,
                item.size,
                item.mtime_ms
            ],
        )
        .map(|updated| updated != 0)
    })
}

pub fn retry_failed_probes(core: &Core, root_id: i64) -> Result<(), String> {
    retry_failed_probes_in_db(&core.db, root_id)
}

fn retry_failed_probes_in_db(db: &Db, root_id: i64) -> Result<(), String> {
    db
        .with(|conn| {
            conn.execute(
                "UPDATE items SET probe_state = 0 WHERE root_id = ?1 AND kind = 'video' AND probe_state = 2",
                [root_id],
            )?;
            Ok(())
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn unseen_rel_paths(
    existing: &HashMap<String, (i64, i64)>,
    seen: &HashSet<String>,
    scan_complete: bool,
) -> Vec<String> {
    if !scan_complete {
        return Vec::new();
    }
    existing
        .keys()
        .filter(|rel| !seen.contains(*rel))
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

struct ScanRow {
    rel_path: String,
    kind: String,
    size: i64,
    mtime_ms: i64,
    width: Option<i64>,
    height: Option<i64>,
    taken_at: Option<i64>,
}

fn should_skip(entry: &walkdir::DirEntry) -> bool {
    is_excluded_directory(&entry.file_name().to_string_lossy(), entry.file_type().is_dir())
        || entry.metadata().is_ok_and(|md| is_hidden_or_system(&md))
}

pub(crate) fn is_excluded_directory(name: &str, directory: bool) -> bool {
    if directory {
        let lower = name.to_lowercase();
        if matches!(
            lower.as_str(),
            "$recycle.bin"
                | "system volume information"
                | ".git"
                | "node_modules"
                | "$windows.~bt"
                | ".thumbnails"
        ) {
            return true;
        }
    }
    false
}

pub(crate) fn is_hidden_or_system(_metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        return _metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
    }
    #[cfg(not(windows))]
    { false }
}

fn read_taken_at(path: &Path) -> Option<i64> {
    use chrono::{Local, NaiveDateTime, TimeZone};
    use exif::{In, Tag};

    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let exif = exif::Reader::new().read_from_container(&mut reader).ok()?;
    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        let Some(field) = exif.get_field(tag, In::PRIMARY) else {
            continue;
        };
        let raw = field.display_value().to_string();
        let raw = raw.trim().trim_matches('"');
        if raw.len() < 19 {
            continue;
        }
        let normalized = format!("{}-{}-{} {}", &raw[0..4], &raw[5..7], &raw[8..10], &raw[11..19]);
        if let Ok(ndt) = NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%d %H:%M:%S") {
            if let Some(dt) = Local.from_local_datetime(&ndt).single() {
                return Some(dt.timestamp_millis());
            }
        }
    }
    None
}

fn flush_batch(core: &Core, root_id: i64, batch: &mut Vec<ScanRow>, added: &mut u64) {
    if batch.is_empty() {
        return;
    }
    let res = core.db.with(|conn| {
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO items(root_id, rel_path, kind, size, mtime_ms, width, height, taken_at, probe_state)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(root_id, rel_path) DO UPDATE SET
                    kind = excluded.kind,
                    size = excluded.size,
                    mtime_ms = excluded.mtime_ms,
                    width = excluded.width,
                    height = excluded.height,
                    taken_at = COALESCE(excluded.taken_at, items.taken_at),
                    probe_state = CASE WHEN items.size != excluded.size OR items.mtime_ms != excluded.mtime_ms OR items.kind != excluded.kind THEN 0 ELSE items.probe_state END,
                    duration_ms = CASE WHEN items.size != excluded.size OR items.mtime_ms != excluded.mtime_ms THEN NULL ELSE items.duration_ms END,
                    v_codec = CASE WHEN items.size != excluded.size OR items.mtime_ms != excluded.mtime_ms THEN NULL ELSE items.v_codec END,
                    a_codec = CASE WHEN items.size != excluded.size OR items.mtime_ms != excluded.mtime_ms THEN NULL ELSE items.a_codec END",
            )?;
            for row in batch.iter() {
                let initial_state = if row.kind == "image" { 1 } else { 0 };
                stmt.execute(params![
                    root_id,
                    row.rel_path,
                    row.kind,
                    row.size,
                    row.mtime_ms,
                    row.width,
                    row.height,
                    row.taken_at,
                    initial_state
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    });
    if let Err(e) = res {
        tracing::error!("scan flush failed: {e}");
    } else {
        *added += batch.len() as u64;
    }
    batch.clear();
}

pub fn scan_root_blocking(core: &Arc<Core>, root_id: i64) {
    let Some(root) = get_root(core, root_id) else {
        return;
    };
    let scope = root.scope.clone();
    let existing: HashMap<String, (i64, i64)> = core
        .db
        .with(|conn| {
            let mut stmt = conn.prepare("SELECT rel_path, size, mtime_ms FROM items WHERE root_id = ?1")?;
            let rows = stmt.query_map([root_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?;
            let mut map = HashMap::new();
            for row in rows {
                let (rel, size, mtime) = row?;
                map.insert(rel, (size, mtime));
            }
            Ok(map)
        })
        .unwrap_or_default();

    let mut seen: HashSet<String> = HashSet::with_capacity(existing.len());
    let mut batch: Vec<ScanRow> = Vec::new();
    let mut added: u64 = 0;
    let mut last_emit = Instant::now();
    let mut scan_complete = true;

    let walker = WalkDir::new(&root.path)
        .max_depth((root.max_depth.max(1) as usize) + 1)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !should_skip(e));

    for entry in walker {
        let Ok(entry) = entry else {
            scan_complete = false;
            continue;
        };
        if entry.depth() == 0 || !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.starts_with("._")
            || name.eq_ignore_ascii_case("thumbs.db")
            || name.eq_ignore_ascii_case("desktop.ini")
        {
            continue;
        }
        let ext = file_ext_lower(entry.path());
        let kind_ok = if scope == "image" {
            is_image_ext(&ext)
        } else {
            is_video_ext(&ext)
        };
        if !kind_ok {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            scan_complete = false;
            continue;
        };
        let size = meta.len() as i64;
        let mtime = meta.modified().map(system_time_ms).unwrap_or(0);
        let rel = entry
            .path()
            .strip_prefix(&root.path)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .to_string();
        if !seen.insert(rel.clone()) {
            continue;
        }
        if existing.get(&rel) == Some(&(size, mtime)) {
            continue;
        }

        let (mut width, mut height, mut taken_at) = (None, None, None);
        if scope == "image" {
            if let Ok(sz) = imagesize::size(entry.path()) {
                width = Some(sz.width as i64);
                height = Some(sz.height as i64);
            }
            taken_at = read_taken_at(entry.path());
        }

        batch.push(ScanRow {
            rel_path: rel,
            kind: scope.clone(),
            size,
            mtime_ms: mtime,
            width,
            height,
            taken_at,
        });

        if batch.len() >= 400 || last_emit.elapsed() > Duration::from_millis(200) {
            flush_batch(core, root_id, &mut batch, &mut added);
            last_emit = Instant::now();
            core.events.emit(AppEvent::ScanProgress {
                root_id,
                scope: scope.clone(),
                done: seen.len() as u64,
                added,
            });
        }
    }
    flush_batch(core, root_id, &mut batch, &mut added);

    let removed = unseen_rel_paths(&existing, &seen, scan_complete);
    if !scan_complete {
        tracing::warn!(root_id, "scan incomplete, preserving unseen catalog entries");
    }
    if !removed.is_empty() {
        let _ = core.db.with(|conn| {
            let tx = conn.unchecked_transaction()?;
            {
                let mut stmt = tx.prepare("DELETE FROM items WHERE root_id = ?1 AND rel_path = ?2")?;
                for rel in &removed {
                    stmt.execute(params![root_id, rel])?;
                }
            }
            tx.commit()
        });
    }

    if scope == "video" {
        for id in pending_video_ids(core, Some(root_id)) {
            let _ = core.probe_tx.send(id);
        }
    }

    core.events.emit(AppEvent::ScanFinished {
        root_id,
        scope,
        total: seen.len() as u64,
    });
}

#[cfg(test)]
mod tests {
    use super::{
        get_item_from_db, pending_video_ids_in_db, retry_failed_probes_in_db, set_probe_result,
        unseen_rel_paths,
    };
    use crate::db::Db;
    use crate::video::ProbeData;
    use rusqlite::params;
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

    fn temp_db_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lumolink-catalog-{name}-{}.sqlite", uuid::Uuid::new_v4()))
    }

    fn add_video_root(db: &Db) -> i64 {
        db.with(|conn| {
            conn.execute(
                "INSERT INTO roots(scope, path, name, color, max_depth, created_at) VALUES ('video', 'C:/videos', 'videos', '#fff', 5, 1)",
                [],
            )?;
            Ok(conn.last_insert_rowid())
        })
        .unwrap()
    }

    #[test]
    fn incomplete_scan_preserves_all_unseen_items() {
        let existing = HashMap::from([
            ("kept.jpg".to_string(), (10, 1)),
            ("unreadable.jpg".to_string(), (20, 2)),
        ]);
        let seen = HashSet::from(["kept.jpg".to_string()]);

        assert!(unseen_rel_paths(&existing, &seen, false).is_empty());
    }

    #[test]
    fn complete_scan_removes_items_that_are_absent() {
        let existing = HashMap::from([
            ("kept.jpg".to_string(), (10, 1)),
            ("deleted.jpg".to_string(), (20, 2)),
        ]);
        let seen = HashSet::from(["kept.jpg".to_string()]);

        assert_eq!(
            unseen_rel_paths(&existing, &seen, true),
            vec!["deleted.jpg".to_string()]
        );
    }

    #[test]
    fn pending_video_query_returns_more_than_five_thousand_items() {
        let path = temp_db_path("pending");
        let db = Db::open(&path).unwrap();
        let root_id = add_video_root(&db);
        db.with(|conn| {
            let tx = conn.unchecked_transaction()?;
            {
                let mut stmt = tx.prepare(
                    "INSERT INTO items(root_id, rel_path, kind, size, mtime_ms, probe_state) VALUES (?1, ?2, 'video', 1, 1, 0)",
                )?;
                for id in 0..5001 {
                    stmt.execute(params![root_id, format!("{id}.mp4")])?;
                }
            }
            tx.commit()
        })
        .unwrap();

        assert_eq!(pending_video_ids_in_db(&db, Some(root_id)).len(), 5001);
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn manual_probe_retry_resets_only_failed_videos() {
        let path = temp_db_path("retry");
        let db = Db::open(&path).unwrap();
        let root_id = add_video_root(&db);
        db.with(|conn| {
            conn.execute(
                "INSERT INTO items(root_id, rel_path, kind, size, mtime_ms, probe_state) VALUES (?1, 'failed.mp4', 'video', 1, 1, 2), (?1, 'done.mp4', 'video', 1, 1, 1)",
                [root_id],
            )?;
            Ok(())
        })
        .unwrap();

        retry_failed_probes_in_db(&db, root_id).unwrap();
        let states: Vec<i64> = db
            .with(|conn| {
                let mut stmt = conn.prepare("SELECT probe_state FROM items ORDER BY rel_path")?;
                let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?.collect();
                rows
            })
            .unwrap();
        assert_eq!(states, vec![1, 0]);

        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn probe_completion_requires_the_same_pending_file_version() {
        let db = Db::open(PathBuf::from(":memory:").as_path()).unwrap();
        let root_id = add_video_root(&db);
        let id = db.with(|conn| {
            conn.execute("INSERT INTO items(root_id, rel_path, kind, size, mtime_ms) VALUES (?1, 'a.mp4', 'video', 100, 1)", [root_id])?;
            Ok(conn.last_insert_rowid())
        }).unwrap();
        let original = get_item_from_db(&db, id).unwrap().unwrap();
        let probe = ProbeData {
            duration_ms: Some(12_000),
            ..Default::default()
        };

        db.with(|conn| conn.execute("UPDATE items SET size = 200, mtime_ms = 2, probe_state = 0 WHERE id = ?1", [id])).unwrap();
        assert!(!set_probe_result(&db, &original, Some(&probe)).unwrap());
        assert!(!set_probe_result(&db, &original, None).unwrap());
        let replacement = get_item_from_db(&db, id).unwrap().unwrap();
        assert_eq!((replacement.duration_ms, replacement.probe_state), (None, 0));

        let updated_probe = ProbeData {
            duration_ms: Some(23_000),
            ..Default::default()
        };
        assert!(set_probe_result(&db, &replacement, Some(&updated_probe)).unwrap());
        assert!(!set_probe_result(&db, &replacement, Some(&probe)).unwrap());
        let complete = get_item_from_db(&db, id).unwrap().unwrap();
        assert_eq!((complete.duration_ms, complete.probe_state), (Some(23_000), 1));
    }
}
