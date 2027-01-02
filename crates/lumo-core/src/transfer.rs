use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path as RoutePath, Query, State};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::response::Response;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;
use uuid::Uuid;

use crate::{accounts, events::AppEvent, server::serve_file, Core};

const BASE: &str = "/.lumolink-transfer/v1";
const MAX_TEXT: u64 = 1024 * 1024;
const MAX_BATCH: u64 = 1000;
const FIELDS: &str = "id,device,batch,direction,kind,name,size,state,path,batch_count,created";

#[derive(Default)]
pub struct TransferState {
    pairing: Mutex<Option<(String, std::time::Instant)>>,
    presence: Mutex<std::collections::HashMap<String, std::time::Instant>>,
    uploads: Mutex<HashSet<(String, String)>>,
    changes: watch::Sender<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub online: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: String,
    pub device: String,
    pub batch: String,
    pub direction: String,
    pub kind: String,
    pub name: String,
    pub size: u64,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub batch_count: u64,
    pub created: i64,
}

impl Transfer {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            device: r.get(1)?,
            batch: r.get(2)?,
            direction: r.get(3)?,
            kind: r.get(4)?,
            name: r.get(5)?,
            size: r.get(6)?,
            state: r.get(7)?,
            path: r.get(8)?,
            batch_count: r.get(9)?,
            created: r.get(10)?,
        })
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn hash(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}
fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id)
}

pub fn pair_code(core: &Core) -> Result<String, String> {
    if core.dav.port().is_none() {
        return Err("请先在「共享」页开启 WebDAV".into());
    }
    let code = secret();
    *core.transfer.pairing.lock().unwrap() = Some((hash(&code), std::time::Instant::now()));
    Ok(code)
}

pub fn devices(core: &Core) -> Result<Vec<Device>, String> {
    let mut presence = core.transfer.presence.lock().unwrap();
    presence.retain(|_, time| time.elapsed() < Duration::from_secs(33));
    core.db
        .with(|db| {
            let mut stmt = db.prepare("SELECT id,name FROM transfer_devices ORDER BY rowid")?;
            let rows = stmt.query_map([], |r| {
                let id: String = r.get(0)?;
                Ok(Device {
                    online: presence.contains_key(&id) && core.dav.port().is_some(),
                    id,
                    name: r.get(1)?,
                })
            })?;
            rows.collect()
        })
        .map_err(err)
}

pub fn records(core: &Core) -> Result<Vec<Transfer>, String> {
    core.db
        .with(|db| {
            let mut stmt = db.prepare(&format!(
                "SELECT {FIELDS} FROM transfers WHERE state='waiting' OR id IN
                 (SELECT id FROM transfers WHERE state!='waiting' AND history_hidden=0 ORDER BY created DESC,rowid DESC LIMIT 250)
                 ORDER BY state!='waiting',created DESC,rowid DESC"
            ))?;
            let rows = stmt.query_map([], Transfer::read)?;
            rows.collect()
        })
        .map_err(err)
}

pub fn clear_history(core: &Core) -> Result<(), String> {
    // Keep delivery receipts and batch membership for retries and completion notifications.
    let count = core.db.with(|db| db.execute(
        "UPDATE transfers SET history_hidden=1 WHERE history_hidden=0 AND state IN ('done','cancelled')",
        [],
    )).map_err(err)?;
    if count > 0 {
        core.events.emit(AppEvent::TransferChanged);
    }
    Ok(())
}

pub fn receive_dir(core: &Core) -> PathBuf {
    accounts::get_setting(&core.db, "transferReceiveDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::download_dir()
                .unwrap_or_else(|| core.paths.data_dir.clone())
                .join("LumoLink")
        })
}

pub fn set_receive_dir(core: &Core, path: &str) -> Result<(), String> {
    if !Path::new(path).is_absolute() || !Path::new(path).is_dir() {
        return Err("请选择一个已存在的文件夹".into());
    }
    accounts::set_setting(&core.db, "transferReceiveDir", path).map_err(err)
}

fn storage(core: &Core, name: &str) -> PathBuf {
    core.paths.data_dir.join("transfers").join(name)
}

fn changed(core: &Core) {
    core.transfer
        .changes
        .send_modify(|n| *n = n.wrapping_add(1));
    core.events.emit(AppEvent::TransferChanged);
}

pub fn revoke(core: &Core, device: &str) -> Result<(), String> {
    let paths = core
        .db
        .with(|db| {
            let mut stmt = db.prepare(
                "SELECT id FROM transfers WHERE device=?1 AND direction='out' AND state='waiting'",
            )?;
            let paths = stmt
                .query_map([device], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            db.unchecked_transaction().and_then(|tx| {
                tx.execute(
                    "INSERT OR IGNORE INTO transfer_revoked_registrations (token_hash)
                     SELECT d.token_hash FROM transfer_devices d JOIN transfer_device_accounts a ON a.device=d.id WHERE d.id=?1",
                    [device],
                )?;
                tx.execute("DELETE FROM transfer_devices WHERE id=?1", [device])?;
                tx.execute(
                    "UPDATE transfers SET state='cancelled' WHERE device=?1 AND state='waiting'",
                    [device],
                )?;
                tx.commit()
            })?;
            Ok(paths)
        })
        .map_err(err)?;
    core.transfer.presence.lock().unwrap().remove(device);
    for id in paths {
        let _ = std::fs::remove_file(storage(core, &id));
    }
    changed(core);
    Ok(())
}

pub fn cancel(core: &Core, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("无效的任务".into());
    }
    let count = core.db.with(|db| db.execute(
        "UPDATE transfers SET state='cancelled' WHERE id=?1 AND direction='out' AND state='waiting'", [id]
    )).map_err(err)?;
    if count != 0 {
        let _ = std::fs::remove_file(storage(core, id));
        changed(core);
    }
    Ok(())
}

pub fn queue(
    core: &Core,
    device: &str,
    paths: Vec<PathBuf>,
    text: Option<String>,
) -> Result<usize, String> {
    if paths.len() as u64 > MAX_BATCH || (paths.is_empty() == text.is_none()) {
        return Err("请选择 1 至 1000 个文件，或发送一段文字".into());
    }
    if let Some(t) = &text {
        if t.is_empty() || t.len() as u64 > MAX_TEXT {
            return Err("文本需为 1 字节至 1 MiB".into());
        }
    }
    let device_exists = |conn: &rusqlite::Connection| {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM transfer_devices WHERE id=?1)",
            [device],
            |r| r.get::<_, bool>(0),
        )
    };
    if !core.db.with(device_exists).map_err(err)? {
        return Err("设备尚未配对或已移除".into());
    }
    let count = paths.len().max(1);
    let batch = Uuid::new_v4().to_string();
    let time = now();
    std::fs::create_dir_all(storage(core, "")).map_err(err)?;
    let mut staged = Vec::new();
    let result = (|| -> Result<(), String> {
        if let Some(text) = text {
            let id = Uuid::new_v4().to_string();
            let len = text.len();
            let path = storage(core, &id);
            staged.push((id, "剪贴板文本".to_owned(), "text", len as u64, path));
            std::fs::write(&staged[0].4, text).map_err(err)?;
        }
        for file in paths {
            let name = file
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("文件名无效")?
                .to_owned();
            if !file.is_file() {
                return Err(format!("「{name}」不是文件。文件夹可先压缩后发送。"));
            }
            let id = Uuid::new_v4().to_string();
            let path = storage(core, &id);
            staged.push((id, name, "file", 0, path));
            let entry = staged.last_mut().unwrap();
            entry.3 = std::fs::copy(&file, &entry.4)
                .map_err(|e| format!("无法排队「{}」：{e}", entry.1))?;
        }
        core.db.with(|db| {
            let tx = db.unchecked_transaction()?;
            if !device_exists(&tx)? { return Err(rusqlite::Error::QueryReturnedNoRows); }
            for (id, name, kind, size, _) in &staged {
                tx.execute("INSERT INTO transfers (id,device,batch,direction,kind,name,size,state,batch_count,created) VALUES (?1,?2,?3,'out',?4,?5,?6,'waiting',?7,?8)",
                    params![id, device, batch, kind, name, size, count, time])?;
            }
            tx.commit()
        }).map_err(err)
    })();
    if let Err(e) = result {
        for (_, _, _, _, path) in staged {
            let _ = std::fs::remove_file(path);
        }
        return Err(e);
    }
    changed(core);
    Ok(count)
}

pub fn text(core: &Core, id: &str) -> Result<String, String> {
    let path: String = core.db.with(|db| db.query_row(
        "SELECT path FROM transfers WHERE id=?1 AND direction='in' AND kind='text' AND state='done'",
        [id], |r| r.get(0))).map_err(err)?;
    std::fs::read_to_string(path).map_err(err)
}

pub fn routes() -> Router<Arc<Core>> {
    Router::new().nest(
        BASE,
        Router::new()
            .route("/pair", post(pair))
            .route("/register", post(register))
            .route("/device", delete(unpair))
            .route("/pending", get(pending))
            .route("/files/{id}", get(download).put(upload))
            .route("/files/{id}/ack", put(ack)),
    )
}

type HttpError = (StatusCode, &'static str);
const INTERNAL: HttpError = (StatusCode::INTERNAL_SERVER_ERROR, "Unable to save transfer");
const UNAUTHORIZED: HttpError = (StatusCode::UNAUTHORIZED, "Pair this device first");
const NOT_FOUND: HttpError = (StatusCode::NOT_FOUND, "Transfer not found");
const BAD: HttpError = (StatusCode::BAD_REQUEST, "Invalid transfer");
const CONFLICT: HttpError = (StatusCode::CONFLICT, "Conflicting transfer");

#[derive(Deserialize)]
struct PairRequest {
    code: String,
    name: String,
}
#[derive(Serialize)]
struct PairResult {
    token: String,
}

#[derive(Deserialize)]
struct Registration {
    name: String,
    token: String,
}

fn device_name(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect()
}

async fn register(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
    Json(body): Json<Registration>,
) -> Result<StatusCode, HttpError> {
    let name = device_name(&body.name);
    if name.is_empty()
        || body.token.len() != 64
        || !body
            .token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(BAD);
    }
    let Some((account, _)) = crate::dav::authenticated_account(&core, &headers).await else {
        return Err((StatusCode::UNAUTHORIZED, "Invalid WebDAV credentials"));
    };
    let fingerprint = hash(&body.token);
    let id = Uuid::new_v4().to_string();
    let created = core.db.with(|db| {
        let tx = db.unchecked_transaction()?;
        let allowed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?1 AND enabled=1)
               AND NOT EXISTS(SELECT 1 FROM transfer_revoked_registrations WHERE token_hash=?2)",
            params![account, fingerprint], |row| row.get(0))?;
        if !allowed {
            return Ok(None);
        }
        let existing = tx.query_row(
            "SELECT a.account FROM transfer_devices d LEFT JOIN transfer_device_accounts a ON a.device=d.id WHERE d.token_hash=?1",
            [&fingerprint], |row| row.get::<_, Option<i64>>(0)).optional()?;
        if let Some(owner) = existing {
            return Ok((owner == Some(account)).then_some(false));
        }
        tx.execute("INSERT INTO transfer_devices (id,name,token_hash) VALUES (?1,?2,?3)", params![id, name, fingerprint])?;
        tx.execute("INSERT INTO transfer_device_accounts (device,account) VALUES (?1,?2)", params![id, account])?;
        tx.commit()?;
        Ok(Some(true))
    }).map_err(|_| INTERNAL)?;
    match created {
        Some(true) => {
            core.events
                .emit(AppEvent::TransferDevicePaired { id, name });
            changed(&core);
        }
        Some(false) => (),
        None => {
            return Err((
                StatusCode::FORBIDDEN,
                "Device registration revoked or unavailable",
            ))
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn pair(
    State(core): State<Arc<Core>>,
    Json(body): Json<PairRequest>,
) -> Result<Json<PairResult>, HttpError> {
    let name = device_name(&body.name);
    if name.is_empty() || body.code.len() != 64 {
        return Err(BAD);
    }
    let mut pairing = core.transfer.pairing.lock().unwrap();
    if !pairing.as_ref().is_some_and(|(value, time)| {
        time.elapsed() < Duration::from_secs(300) && *value == hash(&body.code)
    }) {
        return Err(UNAUTHORIZED);
    }
    let token = secret();
    let id = Uuid::new_v4().to_string();
    core.db
        .with(|db| {
            db.execute(
                "INSERT INTO transfer_devices (id,name,token_hash) VALUES (?1,?2,?3)",
                params![id, name, hash(&token)],
            )
        })
        .map_err(|_| INTERNAL)?;
    *pairing = None;
    core.events
        .emit(AppEvent::TransferDevicePaired { id, name });
    changed(&core);
    Ok(Json(PairResult { token }))
}

async fn unpair(
    State(core): State<Arc<Core>>,
    headers: HeaderMap,
) -> Result<StatusCode, HttpError> {
    let device = auth(&core, &headers)?;
    revoke(&core, &device).map_err(|_| INTERNAL)?;
    core.events
        .emit(AppEvent::TransferDeviceUnpaired { id: device });
    Ok(StatusCode::NO_CONTENT)
}

fn auth(core: &Core, headers: &HeaderMap) -> Result<String, HttpError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|t| t.len() == 64)
        .ok_or(UNAUTHORIZED)?;
    let id: String = core
        .db
        .with(|db| {
            db.query_row(
                "SELECT d.id FROM transfer_devices d LEFT JOIN transfer_device_accounts a ON a.device=d.id
                 WHERE d.token_hash=?1 AND (a.device IS NULL OR EXISTS(SELECT 1 FROM accounts WHERE id=a.account AND enabled=1))",
                [hash(token)],
                |r| r.get(0),
            )
        })
        .map_err(|_| UNAUTHORIZED)?;
    core.transfer
        .presence
        .lock()
        .unwrap()
        .insert(id.clone(), std::time::Instant::now());
    Ok(id)
}

fn pending_items(core: &Core, device: &str) -> Result<Vec<Transfer>, HttpError> {
    core.db.with(|db| {
        let mut stmt = db.prepare(&format!("SELECT {FIELDS} FROM transfers WHERE device=?1 AND direction='out' AND state='waiting' ORDER BY created,rowid LIMIT 24"))?;
        let rows = stmt.query_map([device], Transfer::read)?;
        rows.collect()
    }).map_err(|_| INTERNAL)
}

#[derive(Deserialize)]
struct PendingQuery {
    #[serde(default)]
    immediate: bool,
}

async fn pending(
    State(core): State<Arc<Core>>,
    Query(query): Query<PendingQuery>,
    headers: HeaderMap,
) -> Result<Json<Vec<Transfer>>, HttpError> {
    let device = auth(&core, &headers)?;
    let mut changes = core.transfer.changes.subscribe();
    let start = tokio::time::Instant::now();
    loop {
        let items = pending_items(&core, &device)?;
        if query.immediate || !items.is_empty() {
            return Ok(Json(items));
        }
        if tokio::time::timeout_at(start + Duration::from_secs(20), changes.changed())
            .await
            .is_err()
        {
            return Ok(Json(items));
        }
        auth(&core, &headers)?;
    }
}

async fn download(
    State(core): State<Arc<Core>>,
    RoutePath(id): RoutePath<String>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let device = auth(&core, &headers)?;
    if !valid_id(&id) {
        return Err(NOT_FOUND);
    }
    let kind: String = core.db.with(|db| db.query_row(
        "SELECT kind FROM transfers WHERE id=?1 AND device=?2 AND direction='out' AND state='waiting'",
        params![id, device], |r| r.get(0))).map_err(|_| NOT_FOUND)?;
    let mime = if kind == "text" {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    Ok(serve_file(&storage(&core, &id), &headers, mime, false).await)
}

fn batch_complete(db: &rusqlite::Connection, item: &Transfer) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT count(*), sum(state='done') FROM transfers WHERE batch=?1 AND device=?2 AND direction=?3",
        params![item.batch, item.device, item.direction], |r| {
            let total: u64 = r.get(0)?;
            let done: u64 = r.get(1)?;
            Ok(total == done && done == item.batch_count)
        })
}

fn notify_batch(core: &Core, item: &Transfer) {
    core.events.emit(AppEvent::TransferCompleted {
        name: item.name.clone(),
        count: item.batch_count,
        incoming: item.direction == "in",
    });
}

async fn ack(
    State(core): State<Arc<Core>>,
    RoutePath(id): RoutePath<String>,
    headers: HeaderMap,
) -> Result<StatusCode, HttpError> {
    let device = auth(&core, &headers)?;
    if !valid_id(&id) {
        return Err(NOT_FOUND);
    }
    let item = core.db.with(|db| {
        let item = db.query_row(&format!("SELECT {FIELDS} FROM transfers WHERE id=?1 AND device=?2 AND direction='out'"),
            params![id, device], Transfer::read).optional()?;
        match item {
            Some(i) if i.state == "waiting" => {
                db.execute("UPDATE transfers SET state='done' WHERE id=?1", [&id])?;
                let complete = batch_complete(db, &i)?;
                Ok(Some(Some((i, complete))))
            }
            Some(i) if i.state == "done" => Ok(Some(None)),
            _ => Ok(None),
        }
    }).map_err(|_| INTERNAL)?.ok_or(NOT_FOUND)?;
    if let Some((item, complete)) = item {
        let _ = tokio::fs::remove_file(storage(&core, &id)).await;
        changed(&core);
        if complete {
            notify_batch(&core, &item);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

struct UploadGuard {
    core: Arc<Core>,
    key: (String, String),
    temp: PathBuf,
}
impl Drop for UploadGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
        self.core.transfer.uploads.lock().unwrap().remove(&self.key);
    }
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || [60, 62, 58, 34, 47, 92, 124, 63, 42].contains(&(c as u32)) {
                char::from(95)
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let trimmed = cleaned.trim_matches([' ', '.']);
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if trimmed.is_empty() {
        "文件".into()
    } else if reserved {
        format!("_{trimmed}")
    } else {
        trimmed.into()
    }
}

fn publish(temp: &Path, destination: &Path, name: &str) -> io::Result<PathBuf> {
    let name = safe_name(name);
    let path = Path::new(&name);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for i in 0..10000 {
        let target = destination.join(if i == 0 {
            name.clone()
        } else {
            format!("{stem} ({i}){extension}")
        });
        match std::fs::hard_link(temp, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
            {
                Ok(mut output) => {
                    let result = std::fs::File::open(temp)
                        .and_then(|mut input| io::copy(&mut input, &mut output))
                        .and_then(|_| output.sync_all());
                    if let Err(e) = result {
                        drop(output);
                        let _ = std::fs::remove_file(&target);
                        return Err(e);
                    }
                    return Ok(target);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            },
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "too many files with this name",
    ))
}

async fn upload(
    State(core): State<Arc<Core>>,
    RoutePath(id): RoutePath<String>,
    request: Request<Body>,
) -> Result<StatusCode, HttpError> {
    let (parts, body) = request.into_parts();
    let device = auth(&core, &parts.headers)?;
    if !valid_id(&id) {
        return Err(BAD);
    }
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|h| h.to_str().ok())
            .ok_or(BAD)
    };
    let batch = header("x-transfer-batch")?;
    let kind = header("x-transfer-kind")?;
    let size: u64 = header("content-length")?.parse().map_err(|_| BAD)?;
    let batch_count: u64 = header("x-transfer-count")?.parse().map_err(|_| BAD)?;
    let name = percent_encoding::percent_decode_str(header("x-transfer-name")?)
        .decode_utf8()
        .map_err(|_| BAD)?;
    if !valid_id(batch)
        || !matches!(kind, "text" | "file")
        || size > i64::MAX as u64
        || !(1..=MAX_BATCH).contains(&batch_count)
        || (kind == "text" && (size == 0 || size > MAX_TEXT))
        || name.len() > 1024
    {
        return Err(BAD);
    }
    let key = (device.clone(), id.clone());
    if !core.transfer.uploads.lock().unwrap().insert(key.clone()) {
        return Err(CONFLICT);
    }
    let destination = if kind == "text" {
        storage(&core, "text")
    } else {
        receive_dir(&core)
    };
    let guard = UploadGuard {
        core: core.clone(),
        key,
        temp: destination.join(format!(".lumolink-{}.part", Uuid::new_v4())),
    };
    let existing = core
        .db
        .with(|db| {
            db.query_row(
                &format!("SELECT {FIELDS} FROM transfers WHERE id=?1"),
                [&id],
                Transfer::read,
            )
            .optional()
        })
        .map_err(|_| INTERNAL)?;
    if let Some(existing) = existing {
        return if existing.device == device
            && existing.batch == batch
            && existing.direction == "in"
            && existing.kind == kind
            && existing.size == size
            && existing.state == "done"
        {
            Ok(StatusCode::NO_CONTENT)
        } else {
            Err(CONFLICT)
        };
    }
    tokio::fs::create_dir_all(&destination)
        .await
        .map_err(|_| INTERNAL)?;
    let mut output = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&guard.temp)
        .await
        .map_err(|_| INTERNAL)?;
    let mut stream = body.into_data_stream();
    let mut written = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| BAD)?;
        written += chunk.len() as u64;
        if written > size {
            return Err(BAD);
        }
        output.write_all(&chunk).await.map_err(|_| INTERNAL)?;
    }
    if written != size {
        return Err(BAD);
    }
    output.sync_all().await.map_err(|_| INTERNAL)?;
    drop(output);
    if kind == "text" && tokio::fs::read_to_string(&guard.temp).await.is_err() {
        return Err(BAD);
    }
    let mut item = Transfer {
        id,
        device,
        batch: batch.into(),
        direction: "in".into(),
        kind: kind.into(),
        name: if kind == "text" {
            "剪贴板文本".into()
        } else {
            safe_name(&name)
        },
        size,
        state: "done".into(),
        path: None,
        batch_count,
        created: now(),
    };
    let name = if kind == "text" {
        item.id.clone()
    } else {
        item.name.clone()
    };
    // Publish only after the complete request has been saved. Keep the device check and insert serialized.
    let result = tokio::task::spawn_blocking(move || {
        let core = &guard.core;
        core.db.with(|db| {
            let tx = db.unchecked_transaction()?;
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM transfer_devices WHERE id=?1)", [&item.device], |r| r.get(0))?;
            let (count, matching): (u64, u64) = tx.query_row(
                "SELECT count(*), coalesce(sum(batch_count=?3),0) FROM transfers WHERE batch=?1 AND device=?2 AND direction='in'",
                params![item.batch, item.device, item.batch_count], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if !exists || count != matching || count >= item.batch_count { return Ok(None); }
            let path = publish(&guard.temp, &destination, &name).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            item.path = Some(path.to_string_lossy().into_owned());
            let saved = tx.execute("INSERT INTO transfers (id,device,batch,direction,kind,name,size,state,path,batch_count,created) VALUES (?1,?2,?3,'in',?4,?5,?6,'done',?7,?8,?9)",
                params![item.id, item.device, item.batch, item.kind, item.name, item.size, item.path, item.batch_count, item.created]).and_then(|_| tx.commit());
            if let Err(e) = saved { let _ = std::fs::remove_file(path); return Err(e); }
            Ok(Some(count + 1 == item.batch_count))
        }).map(|saved| {
            if let Some(complete) = saved {
                changed(core);
                if complete { notify_batch(core, &item); }
            }
            saved.is_some()
        })
    }).await.map_err(|_| INTERNAL)?.map_err(|e| { tracing::warn!("transfer save failed: {e}"); INTERNAL })?;
    if result {
        Ok(StatusCode::CREATED)
    } else {
        Err(CONFLICT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_filenames_are_local_and_safe() {
        assert_eq!(safe_name("../x:bad.txt"), "_x_bad.txt");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("LPT².exe"), "_LPT².exe");
        assert_eq!(safe_name("流光.WEBP"), "流光.WEBP");
        assert_eq!(safe_name("..."), "文件");
    }

    #[test]
    fn publication_keeps_existing_files() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let temp = dir.join("partial");
        std::fs::write(&temp, b"new").unwrap();
        std::fs::write(dir.join("image.png"), b"old").unwrap();
        assert_eq!(
            publish(&temp, &dir, "image.png").unwrap(),
            dir.join("image (1).png")
        );
        assert_eq!(std::fs::read(dir.join("image.png")).unwrap(), b"old");
        assert_eq!(std::fs::read(dir.join("image (1).png")).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    async fn start_test_server() -> (PathBuf, Arc<Core>, String, reqwest::Client) {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let core = Arc::new(Core {
            paths: crate::paths::AppPaths {
                data_dir: dir.clone(),
                cache_dir: dir.join("cache"),
                thumbs_dir: dir.join("thumbs"),
                video_thumbs_dir: dir.join("video-thumbs"),
                video_previews_dir: dir.join("video-previews"),
                recipe_dir: dir.join("recipes"),
                recipe_covers_dir: dir.join("recipe-covers"),
            },
            db: crate::db::Db::open(&dir.join("test.db")).unwrap(),
            events: crate::events::EventBus::new(),
            mpv: crate::mpv::Mpv::discover(&dir),
            thumbs: crate::media::ThumbService::new(),
            http: Default::default(),
            probe_tx: tokio::sync::mpsc::unbounded_channel().0,
            dav: Default::default(),
            transfer: Default::default(),
            scans: Default::default(),
        });
        core.dav.start(&core, 0).await.unwrap();
        let endpoint = format!("http://127.0.0.1:{}", core.dav.port().unwrap());
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        (dir, core, endpoint, client)
    }

    async fn stop_test_server(dir: PathBuf, core: Arc<Core>, client: reqwest::Client) {
        core.dav.stop().await;
        drop(core);
        drop(client);
        for _ in 0..20 {
            if std::fs::remove_dir_all(&dir).is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn webdav_can_restart_immediately_and_preserves_service_on_port_conflict() {
        let (dir, core, origin, client) = start_test_server().await;
        let port = core.dav.port().unwrap();
        for _ in 0..20 {
            core.dav.start(&core, port).await.unwrap();
            core.dav.stop().await;
            core.dav.start(&core, port).await.unwrap();
            assert_eq!(
                client.get(&origin).send().await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        let occupied = tokio::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, 0))
            .await
            .unwrap();
        assert!(core
            .dav
            .start(&core, occupied.local_addr().unwrap().port())
            .await
            .is_err());
        assert_eq!(core.dav.port(), Some(port));
        assert_eq!(
            client.get(&origin).send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        // Changing to an available port stops the old listener before returning.
        core.dav.start(&core, 0).await.unwrap();
        assert_ne!(core.dav.port(), Some(port));
        let released = tokio::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, port))
            .await
            .unwrap();
        drop(released);
        core.dav.stop().await;
        let (first, second) =
            tokio::join!(core.dav.start(&core, port), core.dav.start(&core, port));
        first.unwrap();
        second.unwrap();
        stop_test_server(dir, core, client).await;
    }

    #[tokio::test]
    async fn library_view_filters_mixed_mounts_without_changing_standard_webdav() {
        let (dir, core, origin, client) = start_test_server().await;
        accounts::save_account(&core.db, None, "qa", Some("test-password"), false, true).unwrap();
        let mixed = dir.join("mixed");
        std::fs::create_dir_all(mixed.join("nested/deeper")).unwrap();
        for name in [
            "photo.jpg",
            "clip.mp4",
            "notes.txt",
            "nested/inside.jpg",
            "nested/deeper/outside.jpg",
        ] {
            std::fs::write(mixed.join(name), name).unwrap();
        }
        let mount = |scope: &str| {
            core.db.with(|conn| conn.execute(
            "INSERT INTO roots(scope,path,name,color,max_depth,created_at) VALUES (?1,?2,'A','#000000',1,0)",
            params![scope, mixed.to_str().unwrap()])).unwrap()
        };
        let list = |path: &str, library: bool| {
            let request = client
                .request(
                    reqwest::Method::from_bytes(b"PROPFIND").unwrap(),
                    format!("{origin}{path}"),
                )
                .basic_auth("qa", Some("test-password"))
                .header("Depth", "1");
            if library {
                request
                    .header("X-LumoLink-Library", "1")
                    .header("X-LumoLink-Library-View", "1")
            } else {
                request
            }
        };
        mount("image");
        let root = list("/", true).send().await.unwrap();
        assert_eq!(root.status(), StatusCode::MULTI_STATUS);
        assert_eq!(root.headers()["x-lumolink-transfer-registration"], "1");
        let xml = root.text().await.unwrap();
        assert_eq!(xml.matches(r#"scope="image""#).count(), 1);
        assert!(!xml.contains(r#"scope="video""#));
        let pictures = list("/A/", true)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(pictures.contains(r#"scope="image""#));
        assert_eq!(pictures.matches("<D:href>/A/photo.jpg</D:href>").count(), 1);
        assert!(!pictures.contains("clip.mp4"));
        assert!(!pictures.contains("notes.txt"));
        let nested = list("/A/nested/", true)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(nested.contains("inside.jpg"));
        assert!(!nested.contains("deeper"));
        assert_eq!(
            list("/A/nested/deeper/", true)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );

        mount("video");
        let both = list("/", true).send().await.unwrap().text().await.unwrap();
        assert_eq!(both.matches("<D:displayname>A</D:displayname>").count(), 2);
        assert_eq!(both.matches(r#"scope="video""#).count(), 1);
        let movies = list("/A%20(2)/", true)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(
            movies.matches("<D:href>/A%20(2)/clip.mp4</D:href>").count(),
            1
        );
        assert!(!movies.contains("photo.jpg"));
        let standard = list("/A/", false).send().await.unwrap();
        assert!(!standard
            .headers()
            .contains_key("x-lumolink-transfer-registration"));
        let xml = standard.text().await.unwrap();
        assert!(xml.contains("photo.jpg") && xml.contains("clip.mp4") && xml.contains("notes.txt"));
        assert!(!xml.contains("urn:lumolink"));
        stop_test_server(dir, core, client).await;
    }

    #[tokio::test]
    async fn webdav_registration_is_idempotent_and_bound_to_the_account() {
        let (dir, core, origin, client) = start_test_server().await;
        for name in ["qa", "other"] {
            accounts::save_account(&core.db, None, name, Some("test-password"), false, true)
                .unwrap();
        }
        let endpoint = format!("{origin}{BASE}");
        let token = secret();
        let register = |name: &str, password: &str| {
            client
                .post(format!("{endpoint}/register"))
                .basic_auth(name, Some(password))
                .json(&serde_json::json!({"name":"Phone","token":token}))
        };
        let pending = || {
            client
                .get(format!("{endpoint}/pending?immediate=true"))
                .bearer_auth(&token)
        };
        assert_eq!(
            register("qa", "bad").send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert!(devices(&core).unwrap().is_empty());
        for _ in 0..2 {
            assert_eq!(
                register("qa", "test-password")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
        }
        let devices = devices(&core).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(
            register("other", "test-password")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(pending().send().await.unwrap().status(), StatusCode::OK);
        let account = accounts::list_accounts(&core.db)
            .unwrap()
            .into_iter()
            .find(|a| a.username == "qa")
            .unwrap();
        accounts::save_account(&core.db, Some(account.id), "qa", None, false, false).unwrap();
        core.dav.invalidate_auth();
        assert_eq!(
            pending().send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            register("qa", "test-password")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        accounts::save_account(&core.db, Some(account.id), "qa", None, false, true).unwrap();
        assert_eq!(pending().send().await.unwrap().status(), StatusCode::OK);
        revoke(&core, &devices[0].id).unwrap();
        assert_eq!(
            register("qa", "test-password")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            pending().send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert!(super::devices(&core).unwrap().is_empty());
        stop_test_server(dir, core, client).await;
    }

    #[tokio::test]
    async fn paired_devices_transfer_and_acknowledge_over_webdav_port() {
        let (dir, core, origin, client) = start_test_server().await;
        let endpoint = format!("{origin}{BASE}");
        let pair_request = |code: &str, name: &str| {
            client
                .post(format!("{endpoint}/pair"))
                .json(&serde_json::json!({"code":code,"name":name}))
        };
        let code = pair_code(&core).unwrap();
        let pair = pair_request(&code, "Phone").send().await.unwrap();
        assert_eq!(pair.status(), StatusCode::OK);
        let token = pair.json::<serde_json::Value>().await.unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            pair_request(&code, "Other").send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let other = pair_request(&pair_code(&core).unwrap(), "Other")
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let phone = devices(&core)
            .unwrap()
            .into_iter()
            .find(|d| d.name == "Phone")
            .unwrap();
        assert!(!phone.online);
        let file = dir.join("payload.bin");
        std::fs::write(&file, [0, 255, 17]).unwrap();
        queue(&core, &phone.id, vec![file.clone(), file], None).unwrap();
        let pending_url = format!("{endpoint}/pending?immediate=true");
        assert_eq!(
            client
                .get(&pending_url)
                .bearer_auth(&other)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            "[]"
        );
        let pending = client
            .get(&pending_url)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json::<Vec<serde_json::Value>>()
            .await
            .unwrap();
        assert_eq!(pending.len(), 2);
        let urls: Vec<_> = pending
            .iter()
            .map(|i| format!("{endpoint}/files/{}", i["id"].as_str().unwrap()))
            .collect();
        assert_eq!(
            client
                .get(&urls[0])
                .bearer_auth(&other)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            &client
                .get(&urls[0])
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap()[..],
            &[0, 255, 17]
        );
        let mut events = core.events.subscribe();
        let confirm = |url: &str| client.put(format!("{url}/ack")).bearer_auth(&token);
        assert_eq!(
            confirm(&urls[0]).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        clear_history(&core).unwrap();
        let visible = records(&core).unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].state, "waiting");
        assert!(urls[1].ends_with(&visible[0].id));
        assert_eq!(
            confirm(&urls[0]).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            confirm(&urls[1]).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            confirm(&urls[1]).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let mut completed = 0;
        while let Ok(event) = events.try_recv() {
            if let AppEvent::TransferCompleted {
                count: 2,
                incoming: false,
                ..
            } = event
            {
                completed += 1;
            }
        }
        assert_eq!(completed, 1);

        let destination = dir.join("received");
        std::fs::create_dir(&destination).unwrap();
        set_receive_dir(&core, destination.to_str().unwrap()).unwrap();
        std::fs::write(destination.join("payload.bin"), b"existing").unwrap();
        let upload_url = format!("{endpoint}/files/{}", Uuid::new_v4());
        let batch = Uuid::new_v4().to_string();
        let upload_request = |token: &str| {
            client
                .put(&upload_url)
                .bearer_auth(token)
                .header("X-Transfer-Kind", "file")
                .header("X-Transfer-Name", "payload.bin")
                .header("X-Transfer-Batch", &batch)
                .header("X-Transfer-Count", "1")
                .body(vec![7, 0, 255])
        };
        assert_eq!(
            upload_request(&token).send().await.unwrap().status(),
            StatusCode::CREATED
        );
        assert_eq!(
            upload_request(&token).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            upload_request(&other).send().await.unwrap().status(),
            StatusCode::CONFLICT
        );
        assert_eq!(
            std::fs::read(destination.join("payload.bin")).unwrap(),
            b"existing"
        );
        assert_eq!(
            std::fs::read(destination.join("payload (1).bin")).unwrap(),
            [7, 0, 255]
        );
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 2);
        clear_history(&core).unwrap();
        assert!(records(&core).unwrap().is_empty());
        assert_eq!(
            upload_request(&token).send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 2);

        queue(&core, &phone.id, vec![], Some("Queued".into())).unwrap();
        assert_eq!(
            client
                .delete(format!("{endpoint}/device"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            client
                .get(&pending_url)
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert!(records(&core)
            .unwrap()
            .into_iter()
            .any(|i| i.device == phone.id && i.state == "cancelled"));
        clear_history(&core).unwrap();
        assert!(records(&core).unwrap().is_empty());
        assert_eq!(
            std::fs::read(destination.join("payload (1).bin")).unwrap(),
            [7, 0, 255]
        );
        let reopened = crate::db::Db::open(&dir.join("test.db")).unwrap();
        assert_eq!(
            reopened
                .with(|db| db.query_row(
                    "SELECT count(*) FROM transfers WHERE history_hidden=0",
                    [],
                    |r| r.get::<_, usize>(0)
                ))
                .unwrap(),
            0
        );
        drop(reopened);
        stop_test_server(dir, core, client).await;
    }
}
