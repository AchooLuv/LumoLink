use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use base64::Engine;
use futures_util::StreamExt;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::server::serve_file;
use crate::Core;
use crate::{accounts, catalog};

/// How long a verified Basic-auth credential stays cached.
const AUTH_TTL: std::time::Duration = std::time::Duration::from_secs(300);

const SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'/')
    .add(b'\\');

#[derive(Default)]
pub struct DavManager {
    lifecycle: tokio::sync::Mutex<()>,
    inner: Mutex<Option<Running>>,
    auth: Mutex<HashMap<String, ((i64, bool), Instant)>>,
}

struct Running {
    port: u16,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl DavManager {
    /// Drop all cached credentials (call after accounts are created/updated/deleted).
    pub fn invalidate_auth(&self) {
        self.auth.lock().unwrap().clear();
    }

    fn cached_auth(&self, key: &str) -> Option<(i64, bool)> {
        let mut cache = self.auth.lock().unwrap();
        match cache.get(key) {
            Some((can_write, at)) if at.elapsed() < AUTH_TTL => Some(*can_write),
            Some(_) => {
                cache.remove(key);
                None
            }
            None => None,
        }
    }

    fn store_auth(&self, key: String, account: (i64, bool)) {
        let mut cache = self.auth.lock().unwrap();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, (account, Instant::now()));
    }

    pub async fn start(&self, core: &Arc<Core>, port: u16) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        if self.port() == Some(port) {
            return Ok(());
        }
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
            .await
            .map_err(|e| format!("无法监听端口 {port}：{e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let app = Router::new()
            .merge(crate::transfer::routes())
            .fallback(any(dav_handler))
            .with_state(core.clone());
        self.stop_running().await;
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });
        *self.inner.lock().unwrap() = Some(Running {
            port,
            shutdown: Some(tx),
            task,
        });
        Ok(())
    }

    pub async fn stop(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_running().await;
    }

    async fn stop_running(&self) {
        let running = self.inner.lock().unwrap().take();
        if let Some(mut running) = running {
            if let Some(tx) = running.shutdown.take() {
                let _ = tx.send(());
            }
            running.task.abort();
            // Wait until the listening socket is released before allowing another start.
            let _ = running.task.await;
        }
    }

    pub fn port(&self) -> Option<u16> {
        self.inner.lock().unwrap().as_ref().map(|r| r.port)
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DavStatus {
    pub running: bool,
    pub port: Option<u16>,
    pub urls: Vec<String>,
}

pub fn status(manager: &DavManager) -> DavStatus {
    let port = manager.port();
    let mut urls = Vec::new();
    if let Some(p) = port {
        if let Ok(ifaces) = if_addrs::get_if_addrs() {
            for iface in ifaces {
                if let if_addrs::IfAddr::V4(v4) = iface.addr {
                    if !v4.ip.is_loopback() && !v4.ip.is_link_local() {
                        urls.push(format!("http://{}:{}", v4.ip, p));
                    }
                }
            }
        }
    }
    DavStatus {
        running: port.is_some(),
        port,
        urls,
    }
}

#[derive(Clone)]
struct Mount {
    vname: String,
    label: String,
    root_id: i64,
    path: PathBuf,
    scope: String,
    max_depth: i64,
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        "Folder".to_string()
    } else {
        trimmed
    }
}

fn mounts(core: &Core) -> Vec<Mount> {
    let roots: Vec<(i64, String, String, String, i64)> = core
        .db
        .with(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, path, scope, max_depth FROM roots ORDER BY CASE scope WHEN 'image' THEN 0 ELSE 1 END, id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
            rows.collect()
        })
        .unwrap_or_default();
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(roots.len());
    for (id, name, path, scope, max_depth) in roots {
        let base = sanitize_name(&name);
        let mut vname = base.clone();
        let mut n = 2;
        while used.contains(&vname.to_lowercase()) {
            vname = format!("{base} ({n})");
            n += 1;
        }
        used.insert(vname.to_lowercase());
        out.push(Mount {
            vname,
            label: name,
            root_id: id,
            path: PathBuf::from(path),
            scope,
            max_depth,
        });
    }
    out
}

enum Target {
    Root,
    Entry {
        mount: Mount,
        rel: String,
        abs: PathBuf,
    },
}

fn resolve(core: &Core, url_path: &str) -> Result<Target, StatusCode> {
    let decoded = percent_decode_str(url_path).decode_utf8_lossy();
    let segs: Vec<&str> = decoded.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return Ok(Target::Root);
    }
    let all = mounts(core);
    let Some(m) = all.iter().find(|m| m.vname.eq_ignore_ascii_case(segs[0])) else {
        return Err(StatusCode::NOT_FOUND);
    };
    let mut rel = PathBuf::new();
    for s in &segs[1..] {
        if *s == "." || *s == ".." || s.contains('\\') || s.contains(':') || s.contains('\0') {
            return Err(StatusCode::FORBIDDEN);
        }
        rel.push(s);
    }
    let abs = m.path.join(&rel);
    let resolved = resolve_confined(&m.path, &abs)?;
    Ok(Target::Entry {
        mount: m.clone(),
        rel: rel.to_string_lossy().to_string(),
        abs: resolved,
    })
}

fn resolve_confined(root: &Path, abs: &Path) -> Result<PathBuf, StatusCode> {
    let root = root.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let resolved = if abs.exists() {
        abs.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?
    } else {
        let parent = abs
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .ok_or(StatusCode::NOT_FOUND)?;
        parent.join(abs.file_name().ok_or(StatusCode::FORBIDDEN)?)
    };
    if !resolved.starts_with(root) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(resolved)
}

fn destination_inside_source(
    src_real: &Path,
    dst_parent_real: &Path,
    dst_name: &std::ffi::OsStr,
) -> bool {
    dst_parent_real.join(dst_name).starts_with(src_real)
}

fn href_for(mount: &Mount, rel: &str, is_dir: bool) -> String {
    let mut s = format!("/{}", utf8_percent_encode(&mount.vname, SEGMENT));
    if !rel.is_empty() {
        for part in rel.split(['\\', '/']).filter(|p| !p.is_empty()) {
            s.push('/');
            s.push_str(&utf8_percent_encode(part, SEGMENT).to_string());
        }
    }
    if is_dir {
        s.push('/');
    }
    s
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn http_date(t: SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Utc> = t.into();
    dt.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

fn is_noise(name: &str) -> bool {
    name.starts_with("._")
        || name.eq_ignore_ascii_case(".DS_Store")
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
        || name.starts_with(".lumolink-put-")
}

fn in_library(
    mount: &Mount,
    path: &Path,
    name: &str,
    md: &std::fs::Metadata,
    depth: usize,
) -> bool {
    if catalog::is_excluded_directory(name, md.is_dir()) || catalog::is_hidden_or_system(md) {
        return false;
    }
    let max_depth = mount.max_depth.clamp(1, 10) as usize;
    if md.is_dir() {
        return depth <= max_depth;
    }
    let ext = catalog::file_ext_lower(path);
    md.is_file()
        && depth <= max_depth + 1
        && match mount.scope.as_str() {
            "image" => catalog::is_image_ext(&ext),
            "video" => catalog::is_video_ext(&ext),
            _ => false,
        }
}

fn collection_xml(
    href: &str,
    display: &str,
    mtime: Option<SystemTime>,
    library: Option<(&str, i64)>,
) -> String {
    let mut s = format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop><D:displayname>{}</D:displayname><D:resourcetype><D:collection/></D:resourcetype>",
        xml_escape(href),
        xml_escape(display)
    );
    if let Some((scope, max_depth)) = library {
        s.push_str(&format!(
            r#"<L:library xmlns:L="urn:lumolink" scope="{}" max-depth="{}"/>"#,
            xml_escape(scope),
            max_depth
        ));
    }
    if let Some(t) = mtime {
        s.push_str(&format!(
            "<D:getlastmodified>{}</D:getlastmodified>",
            http_date(t)
        ));
    }
    s.push_str("</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>\n");
    s
}

fn file_xml(href: &str, display: &str, path: &Path, md: &std::fs::Metadata) -> String {
    let mtime = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let secs = mtime
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ctype = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();
    let etag = format!("\"{:x}-{:x}\"", md.len(), secs);
    format!(
        "<D:response><D:href>{}</D:href><D:propstat><D:prop><D:displayname>{}</D:displayname><D:resourcetype/><D:getcontentlength>{}</D:getcontentlength><D:getlastmodified>{}</D:getlastmodified><D:getcontenttype>{}</D:getcontenttype><D:getetag>{}</D:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>\n",
        xml_escape(href),
        xml_escape(display),
        md.len(),
        http_date(mtime),
        xml_escape(&ctype),
        xml_escape(&etag)
    )
}

fn xml_response(status: StatusCode, xml: String) -> Response {
    let mut res = (
        status,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn unauthorized() -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(
            header::WWW_AUTHENTICATE,
            "Basic realm=\"LumoLink\", charset=\"UTF-8\"",
        )
        .body(Body::from("Unauthorized"))
        .unwrap()
}

fn parse_basic_auth(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let encoded = value
        .strip_prefix("Basic ")
        .or_else(|| value.strip_prefix("basic "))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (user, pass) = text.split_once(':')?;
    Some((user.to_string(), pass.to_string()))
}

fn options_response(can_write: bool) -> Response {
    let allow = if can_write {
        "OPTIONS, GET, HEAD, PROPFIND, PUT, DELETE, MKCOL, MOVE, COPY, LOCK, UNLOCK"
    } else {
        "OPTIONS, GET, HEAD, PROPFIND, LOCK, UNLOCK"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header("DAV", "1, 2")
        .header("MS-Author-Via", "DAV")
        .header(header::ALLOW, allow)
        .body(Body::empty())
        .unwrap()
}

async fn verify_cached(core: &Arc<Core>, user: &str, pass: &str) -> Option<(i64, bool)> {
    let mut hasher = Sha256::new();
    hasher.update(user.as_bytes());
    hasher.update(b"\0");
    hasher.update(pass.as_bytes());
    let key = hex::encode(hasher.finalize());
    if let Some(can_write) = core.dav.cached_auth(&key) {
        return Some(can_write);
    }
    let db_core = core.clone();
    let u = user.to_string();
    let p = pass.to_string();
    let result = tokio::task::spawn_blocking(move || accounts::verify_account(&db_core.db, &u, &p))
        .await
        .ok()
        .flatten();
    if let Some(can_write) = result {
        core.dav.store_auth(key, can_write);
    }
    result
}

async fn dav_handler(State(core): State<Arc<Core>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let method = parts.method.clone();
    let headers = parts.headers.clone();
    let path = parts.uri.path().to_string();

    let Some((_, can_write)) = authenticated_account(&core, &headers).await else {
        return unauthorized();
    };

    let is_write = matches!(
        method.as_str(),
        "PUT" | "DELETE" | "MKCOL" | "MOVE" | "COPY"
    );
    if is_write && !can_write {
        return (StatusCode::FORBIDDEN, "read-only account").into_response();
    }

    match method.as_str() {
        "OPTIONS" => options_response(can_write),
        "PROPFIND" => handle_propfind(&core, &path, &headers),
        "GET" | "HEAD" => handle_get(&core, &path, &headers, method == Method::HEAD).await,
        "PUT" => handle_put(&core, &path, body).await,
        "DELETE" => handle_delete(&core, &path),
        "MKCOL" => handle_mkcol(&core, &path),
        "MOVE" | "COPY" => handle_move_copy(&core, &path, &headers, method.as_str() == "MOVE"),
        "LOCK" => handle_lock(),
        "UNLOCK" => StatusCode::NO_CONTENT.into_response(),
        _ => (StatusCode::METHOD_NOT_ALLOWED, "method not allowed").into_response(),
    }
}

pub(crate) async fn authenticated_account(
    core: &Arc<Core>,
    headers: &HeaderMap,
) -> Option<(i64, bool)> {
    let (user, pass) = parse_basic_auth(headers)?;
    verify_cached(core, &user, &pass).await
}

fn handle_propfind(core: &Core, url_path: &str, headers: &HeaderMap) -> Response {
    let library_header = headers.get("x-lumolink-library");
    let include_library = library_header.is_some_and(|v| v == "1");
    let filtered = include_library
        && headers
            .get("x-lumolink-library-view")
            .is_some_and(|v| v == "1");
    let depth = headers
        .get("depth")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("1")
        .trim()
        .to_lowercase();
    if depth == "infinity" {
        return (StatusCode::FORBIDDEN, "Depth: infinity is not supported").into_response();
    }
    let target = match resolve(core, url_path) {
        Ok(t) => t,
        Err(s) => return s.into_response(),
    };

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">\n",
    );
    match target {
        Target::Root => {
            xml.push_str(&collection_xml("/", "LumoLink", None, None));
            if depth != "0" {
                // Only companion clients need catalog settings. Keep standard DAV listings unchanged.
                for m in mounts(core) {
                    let href = href_for(&m, "", true);
                    let mtime = std::fs::metadata(&m.path)
                        .ok()
                        .and_then(|md| md.modified().ok());
                    let label = if filtered { &m.label } else { &m.vname };
                    xml.push_str(&collection_xml(
                        &href,
                        label,
                        mtime,
                        include_library.then_some((&m.scope, m.max_depth)),
                    ));
                }
            }
        }
        Target::Entry { mount, rel, abs } => {
            let Ok(meta) = std::fs::metadata(&abs) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let is_dir = meta.is_dir();
            let entry_depth = Path::new(&rel).components().count();
            let href = href_for(&mount, &rel, is_dir);
            let display = if rel.is_empty() {
                if filtered {
                    mount.label.clone()
                } else {
                    mount.vname.clone()
                }
            } else {
                Path::new(&rel)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            };
            if filtered
                && entry_depth > 0
                && !in_library(&mount, &abs, &display, &meta, entry_depth)
            {
                return StatusCode::NOT_FOUND.into_response();
            }
            if is_dir {
                xml.push_str(&collection_xml(
                    &href,
                    &display,
                    meta.modified().ok(),
                    filtered.then_some((
                        &mount.scope,
                        mount.max_depth.clamp(1, 10) - entry_depth as i64,
                    )),
                ));
                if depth != "0" {
                    if let Ok(rd) = std::fs::read_dir(&abs) {
                        let mut entries: Vec<_> = rd
                            .flatten()
                            .filter_map(|e| {
                                let name = e.file_name().to_string_lossy().to_string();
                                if is_noise(&name) {
                                    return None;
                                }
                                let md = e.metadata().ok()?;
                                if filtered
                                    && (is_directory_link(&md)
                                        || !in_library(
                                            &mount,
                                            &e.path(),
                                            &name,
                                            &md,
                                            entry_depth + 1,
                                        ))
                                {
                                    return None;
                                }
                                let is_dir = md.is_dir();
                                Some((!is_dir, name.to_lowercase(), name, e.path(), md))
                            })
                            .collect();
                        entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
                        for (_, _, name, child_path, md) in entries {
                            let child_rel = if rel.is_empty() {
                                name.clone()
                            } else {
                                format!("{rel}/{name}")
                            };
                            let child_href = href_for(&mount, &child_rel, md.is_dir());
                            if md.is_dir() {
                                xml.push_str(&collection_xml(
                                    &child_href,
                                    &name,
                                    md.modified().ok(),
                                    None,
                                ));
                            } else {
                                xml.push_str(&file_xml(&child_href, &name, &child_path, &md));
                            }
                        }
                    }
                }
            } else {
                xml.push_str(&file_xml(&href, &display, &abs, &meta));
            }
        }
    }
    xml.push_str("</D:multistatus>");
    let mut response = xml_response(StatusCode::MULTI_STATUS, xml);
    if filtered {
        response
            .headers_mut()
            .insert("x-lumolink-library-view", HeaderValue::from_static("1"));
        response.headers_mut().insert(
            "x-lumolink-transfer-registration",
            HeaderValue::from_static("1"),
        );
    }
    response
}

fn is_directory_link(md: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_type().is_symlink() || (md.is_dir() && md.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        md.file_type().is_symlink()
    }
}

async fn handle_get(core: &Core, url_path: &str, headers: &HeaderMap, is_head: bool) -> Response {
    match resolve(core, url_path) {
        Ok(Target::Entry { abs, .. }) => {
            if abs.is_dir() {
                return (StatusCode::METHOD_NOT_ALLOWED, "is a collection").into_response();
            }
            let ctype = mime_guess::from_path(&abs)
                .first_or_octet_stream()
                .to_string();
            serve_file(&abs, headers, &ctype, is_head).await
        }
        Ok(Target::Root) => (StatusCode::METHOD_NOT_ALLOWED, "is a collection").into_response(),
        Err(s) => s.into_response(),
    }
}

async fn handle_put(core: &Arc<Core>, url_path: &str, body: Body) -> Response {
    let Ok(Target::Entry { mount, rel, abs }) = resolve(core, url_path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if rel.is_empty() || abs.is_dir() {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(parent) = abs.parent() else {
        return StatusCode::CONFLICT.into_response();
    };
    if !parent.is_dir() {
        return (StatusCode::CONFLICT, "parent collection missing").into_response();
    }
    let existed = abs.exists();
    let tmp = parent.join(format!(
        ".lumolink-put-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let mut file = match tokio::fs::File::create(&tmp).await {
        Ok(f) => f,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(bytes) => {
                if let Err(e) = file.write_all(&bytes).await {
                    let _ = tokio::fs::remove_file(&tmp).await;
                    return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
                }
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return (StatusCode::BAD_REQUEST, e.to_string()).into_response();
            }
        }
    }
    if let Err(e) = file.flush().await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    drop(file);
    if let Err(e) = tokio::fs::rename(&tmp, &abs).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    core.trigger_scan(mount.root_id);
    (if existed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    })
    .into_response()
}

fn handle_delete(core: &Arc<Core>, url_path: &str) -> Response {
    let Ok(Target::Entry { mount, rel, abs }) = resolve(core, url_path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if rel.is_empty() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(meta) = std::fs::metadata(&abs) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let res = if meta.is_dir() {
        std::fs::remove_dir_all(&abs)
    } else {
        std::fs::remove_file(&abs)
    };
    match res {
        Ok(()) => {
            core.trigger_scan(mount.root_id);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn handle_mkcol(core: &Arc<Core>, url_path: &str) -> Response {
    let Ok(Target::Entry { mount, rel, abs }) = resolve(core, url_path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if rel.is_empty() {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if abs.exists() {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if !abs.parent().is_some_and(|p| p.is_dir()) {
        return StatusCode::CONFLICT.into_response();
    }
    match std::fs::create_dir(&abs) {
        Ok(()) => {
            core.trigger_scan(mount.root_id);
            StatusCode::CREATED.into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn destination_path(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("destination")?.to_str().ok()?.trim();
    let path_part = if let Some(idx) = raw.find("://") {
        let rest = &raw[idx + 3..];
        match rest.find('/') {
            Some(i) => &rest[i..],
            None => "/",
        }
    } else {
        raw
    };
    let path_part = path_part.split(['?', '#']).next().unwrap_or("/");
    Some(path_part.to_string())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn handle_move_copy(
    core: &Arc<Core>,
    url_path: &str,
    headers: &HeaderMap,
    is_move: bool,
) -> Response {
    let Ok(Target::Entry {
        mount: src_mount,
        rel: src_rel,
        abs: src_abs,
    }) = resolve(core, url_path)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if src_rel.is_empty() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(src_meta) = std::fs::metadata(&src_abs) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(dest_path) = destination_path(headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(Target::Entry {
        mount: dst_mount,
        rel: dst_rel,
        abs: dst_abs,
    }) = resolve(core, &dest_path)
    else {
        return (StatusCode::BAD_GATEWAY, "invalid destination").into_response();
    };
    if dst_rel.is_empty() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if src_abs == dst_abs {
        return StatusCode::FORBIDDEN.into_response();
    }
    if src_meta.is_dir() {
        let Ok(src_real) = src_abs.canonicalize() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        let Some(dst_name) = dst_abs.file_name() else {
            return StatusCode::CONFLICT.into_response();
        };
        let Some(dst_parent) = dst_abs.parent().and_then(|p| p.canonicalize().ok()) else {
            return StatusCode::CONFLICT.into_response();
        };
        if destination_inside_source(&src_real, &dst_parent, dst_name) {
            return (
                StatusCode::CONFLICT,
                "destination is inside source collection",
            )
                .into_response();
        }
    }
    if !dst_abs.parent().is_some_and(|p| p.is_dir()) {
        return StatusCode::CONFLICT.into_response();
    }
    let overwrite = headers
        .get("overwrite")
        .and_then(|v| v.to_str().ok())
        .map(|v| !v.trim().eq_ignore_ascii_case("F"))
        .unwrap_or(true);
    let existed = dst_abs.exists();
    if existed {
        if !overwrite {
            return StatusCode::PRECONDITION_FAILED.into_response();
        }
        let rm = if dst_abs.is_dir() {
            std::fs::remove_dir_all(&dst_abs)
        } else {
            std::fs::remove_file(&dst_abs)
        };
        if let Err(e) = rm {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    }

    let result = if is_move {
        match std::fs::rename(&src_abs, &dst_abs) {
            Ok(()) => Ok(()),
            Err(_) => {
                let copy_res = if src_meta.is_dir() {
                    copy_dir_recursive(&src_abs, &dst_abs)
                } else {
                    std::fs::copy(&src_abs, &dst_abs).map(|_| ())
                };
                if copy_res.is_ok() {
                    if src_meta.is_dir() {
                        let _ = std::fs::remove_dir_all(&src_abs);
                    } else {
                        let _ = std::fs::remove_file(&src_abs);
                    }
                }
                copy_res
            }
        }
    } else if src_meta.is_dir() {
        copy_dir_recursive(&src_abs, &dst_abs)
    } else {
        std::fs::copy(&src_abs, &dst_abs).map(|_| ())
    };

    match result {
        Ok(()) => {
            core.trigger_scan(src_mount.root_id);
            if dst_mount.root_id != src_mount.root_id {
                core.trigger_scan(dst_mount.root_id);
            }
            (if existed {
                StatusCode::NO_CONTENT
            } else {
                StatusCode::CREATED
            })
            .into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn handle_lock() -> Response {
    let token = format!("opaquelocktoken:{}", uuid::Uuid::new_v4());
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:prop xmlns:D=\"DAV:\"><D:lockdiscovery><D:activelock><D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope><D:depth>infinity</D:depth><D:owner/><D:timeout>Second-3600</D:timeout><D:locktoken><D:href>{token}</D:href></D:locktoken></D:activelock></D:lockdiscovery></D:prop>"
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .header("Lock-Token", format!("<{token}>"))
        .body(Body::from(xml))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::{destination_inside_source, resolve_confined};
    use axum::http::StatusCode;
    use std::path::PathBuf;

    fn test_dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("lumolink-dav-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn confined_resolution_accepts_inside_and_rejects_outside_paths() {
        let base = test_dir("confine");
        let root = base.join("share");
        let outside = base.join("outside.txt");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(&outside, b"outside").unwrap();
        let inside = root.join("inside.txt");
        std::fs::write(&inside, b"inside").unwrap();

        assert!(resolve_confined(&root, &inside).is_ok());
        assert_eq!(
            resolve_confined(&root, &outside),
            Err(StatusCode::FORBIDDEN)
        );

        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn directory_destination_inside_source_is_rejected() {
        let source = PathBuf::from("C:/share/source");
        let child_parent = source.join("nested");
        assert!(destination_inside_source(
            &source,
            &child_parent,
            std::ffi::OsStr::new("copy")
        ));
        assert!(!destination_inside_source(
            &source,
            PathBuf::from("C:/share").as_path(),
            std::ffi::OsStr::new("sibling")
        ));
    }
}
