use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use axum::body::Body;
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;

use crate::catalog;
use crate::{media, recipe, video, Core, HttpInfo};

pub async fn start_local(core: Arc<Core>) -> anyhow::Result<HttpInfo> {
    let token = uuid::Uuid::new_v4().simple().to_string();
    let app = Router::new()
        .route("/m/{token}/thumb/{id}", get(h_thumb))
        .route("/m/{token}/proxy/{id}", get(h_proxy))
        .route("/m/{token}/render/{id}", get(h_render))
        .route("/m/{token}/media/{id}", get(h_media).head(h_media))
        .route("/m/{token}/stream/{id}", get(h_stream))
        .route("/m/{token}/preview/{id}", get(h_preview))
        .route("/m/{token}/recipe-cover/{id}", get(h_recipe_cover))
        .route("/m/{token}/subtitle/{id}", get(h_subtitle))
        .layer(middleware::from_fn(add_cors))
        .with_state(core);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!("local media server stopped: {e}");
        }
    });
    Ok(HttpInfo {
        port,
        token: token.clone(),
        base: format!("http://127.0.0.1:{port}/m/{token}"),
    })
}

async fn add_cors(req: Request<Body>, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .body(Body::empty())
            .unwrap();
    }
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("*"));
    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, HEAD, OPTIONS"));
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Content-Length, Content-Range, Accept-Ranges"),
    );
    res
}

fn check(core: &Core, token: &str) -> Result<(), Response> {
    let ok = core.http.get().map(|h| h.token == token).unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err((StatusCode::NOT_FOUND, "not found").into_response())
    }
}

fn jpeg_response(bytes: Vec<u8>, immutable: bool) -> Response {
    let mut res = ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response();
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if immutable {
            "public, max-age=31536000, immutable"
        } else {
            "no-store"
        }),
    );
    res
}

async fn h_thumb(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let size = q.get("s").and_then(|s| s.parse::<u32>().ok()).unwrap_or(480);
    match media::thumb_bytes(&core, id, size).await {
        Ok(bytes) => jpeg_response(bytes, true),
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

async fn h_proxy(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let size = q.get("s").and_then(|s| s.parse::<u32>().ok()).unwrap_or(2560);
    match media::proxy_bytes(&core, id, size).await {
        Ok(bytes) => jpeg_response(bytes, true),
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

async fn h_render(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let Some(recipe_id) = q.get("recipe").filter(|r| !r.is_empty()) else {
        return (StatusCode::BAD_REQUEST, "missing recipe").into_response();
    };
    let strength = q.get("strength").and_then(|s| s.parse::<f32>().ok()).unwrap_or(100.0);
    let size = q.get("s").and_then(|s| s.parse::<u32>().ok()).unwrap_or(1600);
    match recipe::render_bytes(&core, id, recipe_id, strength, size).await {
        Ok(bytes) => jpeg_response(bytes, false),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn h_recipe_cover(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, String)>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    match recipe::recipe_cover(&core, &id).await {
        Ok(bytes) => {
            let mut res = ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response();
            res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
            res
        }
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

async fn h_media(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let Some(item) = catalog::get_item(&core, id) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let ctype = mime_guess::from_path(&item.path).first_or_octet_stream().to_string();
    serve_file(Path::new(&item.path), &headers, &ctype, method == Method::HEAD).await
}

async fn h_stream(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let Some(item) = catalog::get_item(&core, id) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let t = q.get("t").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    match video::stream_response(&core, &item, t) {
        Ok(res) => res,
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn h_preview(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let Some(item) = catalog::get_item(&core, id) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    match video::preview_bytes(&core, &item).await {
        Ok(bytes) => {
            let mut res = ([(header::CONTENT_TYPE, "video/mp4")], bytes).into_response();
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            );
            res
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn h_subtitle(
    State(core): State<Arc<Core>>,
    AxPath((token, id)): AxPath<(String, i64)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = check(&core, &token) {
        return r;
    }
    let Some(item) = catalog::get_item(&core, id) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let Some(key) = q.get("key") else {
        return (StatusCode::BAD_REQUEST, "missing key").into_response();
    };
    match video::subtitle_vtt(&core, &item, key).await {
        Ok(vtt) => {
            let mut res = ([(header::CONTENT_TYPE, "text/vtt; charset=utf-8")], vtt).into_response();
            res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            res
        }
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

fn parse_range(value: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = value.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    if a.is_empty() {
        let suffix: u64 = b.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        Some((len.saturating_sub(suffix), len - 1))
    } else {
        let start: u64 = a.trim().parse().ok()?;
        if start >= len {
            return None;
        }
        let end = if b.trim().is_empty() {
            len - 1
        } else {
            b.trim().parse::<u64>().ok()?.min(len - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

pub async fn serve_file(path: &Path, headers: &HeaderMap, content_type: &str, is_head: bool) -> Response {
    let Ok(meta) = tokio::fs::metadata(path).await else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    if !meta.is_file() {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let etag = format!("\"{:x}-{:x}\"", len, mtime);

    let range_header = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let range = range_header.and_then(|h| parse_range(h, len));
    if range_header.is_some() && range.is_none() {
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(Body::empty())
            .unwrap();
    }

    let (start, end, status) = match range {
        Some((s, e)) => (s, e, StatusCode::PARTIAL_CONTENT),
        None => (0, len.saturating_sub(1), StatusCode::OK),
    };
    let content_len = if len == 0 { 0 } else { end - start + 1 };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string())
        .header(header::ETAG, etag)
        .header(header::CACHE_CONTROL, "no-cache");
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
    }

    let body = if is_head || len == 0 {
        Body::empty()
    } else {
        match tokio::fs::File::open(path).await {
            Ok(mut file) => {
                if file.seek(SeekFrom::Start(start)).await.is_err() {
                    return (StatusCode::INTERNAL_SERVER_ERROR, "io error").into_response();
                }
                let limited = file.take(content_len);
                Body::from_stream(ReaderStream::new(limited))
            }
            Err(_) => return (StatusCode::NOT_FOUND, "not found").into_response(),
        }
    };
    builder
        .body(body)
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "response error").into_response())
}
