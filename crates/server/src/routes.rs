use std::path::PathBuf;
use std::{collections::HashMap, convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        Html, IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::get,
};
use serde_json::{Value, json};
use sp_media::AudioProfile;
use tokio_stream::{
    StreamExt,
    wrappers::{BroadcastStream, ReceiverStream},
};
use tracing::warn;

use crate::{hub::TrackEvent, state::AppState};

const PRESETS: &[(&str, usize)] = &[
    ("low", 96),
    ("balanced", 128),
    ("high", 192),
    ("ultra", 320),
];

struct AudioParams {
    profile: AudioProfile,
    start: Option<f64>,
    loop_one: bool,
    icy: bool,
}

#[derive(serde::Deserialize)]
struct ControlBody {
    action: String,
}

async fn control_stream(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ControlBody>,
) -> Response {
    let Some(handle) = state.stream(&id) else {
        return not_found().await.into_response();
    };

    use std::sync::atomic::Ordering;

    match body.action.as_str() {
        "start" => handle.paused.store(false, Ordering::Relaxed),
        "stop" => handle.paused.store(true, Ordering::Relaxed),
        "next" => {
            if let Some(station) = state.station(&id) {
                station.lock().unwrap().skip();
            }
            handle.skip.store(true, Ordering::Relaxed);
        }
        other => return bad_request(&format!("unknown action '{other}'")),
    }

    Json(json!({ "ok": true })).into_response()
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(player))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/version", get(api_version))
        .route(
            "/api/streams",
            get(list_streams).post(add_stream).delete(remove_stream),
        )
        .route("/api/videos", get(list_videos).post(add_video))
        .route("/api/videos/{id}", axum::routing::delete(remove_video))
        .route("/api/ingests", axum::routing::post(add_ingest))
        .route("/api/status", get(api_status))
        .route("/api/files", get(list_files))
        .route("/api/links", get(list_links).post(upsert_link))
        .route("/api/links/{id}", axum::routing::delete(delete_link))
        .route("/media/{id}/audio", get(audio))
        .route("/media/{id}/events", get(events))
        .route("/media/{id}/video", get(video_entry))
        .route("/media/{id}/video/{*path}", get(video_asset))
        .route("/media/{id}/mixed/{*path}", get(mixed_asset))
        .route("/media/{id}/mixed", get(mixed_entry))
        .route(
            "/api/streams/{id}/control",
            axum::routing::post(control_stream),
        )
        .fallback(not_found)
        .with_state(state.clone())
        .route_layer(axum::middleware::from_fn_with_state(
            state,
            require_write_token,
        ))
}

async fn require_write_token(
    State(state): State<Arc<AppState>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if !state.auth_enabled() || request.method().is_safe() {
        return next.run(request).await;
    }

    let token = state.auth_token();
    let expected = format!("Bearer {token}");

    let header_ok = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| value == expected)
        .unwrap_or(false);

    let query_ok = request
        .uri()
        .query()
        .map(|query| {
            query
                .split('&')
                .any(|pair| pair == format!("token={token}"))
        })
        .unwrap_or(false);

    if header_ok || query_ok {
        next.run(request).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "token required" })),
        )
            .into_response()
    }
}

async fn player() -> Html<&'static str> {
    Html(include_str!("player.html"))
}

async fn healthz() -> &'static str {
    "ok"
}

async fn readyz(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(json!({
        "status": "ready",
        "streams": state.streams.len(),
    }))
}

async fn api_version() -> Json<Value> {
    Json(json!({
        "name": sp_core::APP_NAME,
        "version": sp_core::version(),
    }))
}

async fn list_links(State(state): State<Arc<AppState>>) -> Json<Value> {
    let links = state.store().links().unwrap_or_default();
    Json(json!({ "links": links }))
}

async fn upsert_link(
    State(state): State<Arc<AppState>>,
    Json(link): Json<sp_core::LinkConfig>,
) -> Response {
    if link.id.trim().is_empty() || (link.url.trim().is_empty() && link.script.is_none()) {
        return bad_request("id and (url or script) are required");
    }

    match state.add_link(&link) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_link(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    match state.remove_link(&id) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn add_video(
    State(state): State<Arc<AppState>>,
    Json(config): Json<sp_core::VideoConfig>,
) -> Response {
    match state.add_video(&config) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn add_ingest(
    State(state): State<Arc<AppState>>,
    Json(config): Json<sp_core::IngestConfig>,
) -> Response {
    match state.add_ingest(&config) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn remove_video(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    match state.remove_video(&id) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn list_files(State(state): State<Arc<AppState>>) -> Json<Value> {
    let mut entries = Vec::new();

    for dir in state.stream_dirs() {
        walk(&dir, &mut entries, 0);
    }

    entries.sort_by(|a, b| b.1.cmp(&a.1));
    entries.truncate(500);

    let files: Vec<Value> = entries
        .into_iter()
        .map(|(path, size, modified)| {
            json!({
                "path": path.display().to_string(),
                "name": path.file_name().and_then(|name| name.to_str()).unwrap_or("?"),
                "size": size,
                "modified": modified,
            })
        })
        .collect();

    Json(json!({ "files": files }))
}

fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, u64, u64)>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_dir() {
            walk(&path, out, depth + 1);
        } else {
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs())
                .unwrap_or(0);
            out.push((path, meta.len(), modified));
        }
    }
}

async fn video_entry(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    if state.video(&id).is_some() {
        return axum::response::Redirect::temporary(&format!("/media/{id}/video/index.m3u8"))
            .into_response();
    }
    not_found().await.into_response()
}

async fn api_status(State(state): State<Arc<AppState>>) -> Json<Value> {
    let dir = state.cache_dir().clone();
    let cache_bytes = tokio::task::spawn_blocking(move || crate::cache::usage(&dir))
        .await
        .unwrap_or(0);

    Json(json!({
        "cache_bytes": cache_bytes,
        "streams": state.streams.len(),
        "videos": state.videos().len(),
    }))
}

async fn list_videos(State(state): State<Arc<AppState>>) -> Json<Value> {
    let videos: Vec<Value> = state
        .videos()
        .iter()
        .map(|handle| {
            json!({
                "id": handle.id,
                "name": handle.name,
                "video": format!("/media/{}/video/index.m3u8", handle.id),
                "mixed": format!("/media/{}/video/index.m3u8", handle.id),
                "kind": handle.kind,
            })
        })
        .collect();

    Json(json!({ "videos": videos }))
}

async fn video_asset(
    State(state): State<Arc<AppState>>,
    Path((id, rest)): Path<(String, String)>,
) -> Response {
    let Some(handle) = state.video(&id) else {
        return not_found().await.into_response();
    };

    serve_hls(handle.video_dir(), rest).await
}

async fn mixed_asset(
    State(state): State<Arc<AppState>>,
    Path((id, rest)): Path<(String, String)>,
) -> Response {
    let Some(handle) = state.video(&id) else {
        return not_found().await.into_response();
    };

    serve_hls(handle.video_dir(), rest).await
}

/// 没有视频时 mixed 回落成音频流。
async fn mixed_entry(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    if state.video(&id).is_some() {
        return axum::response::Redirect::temporary(&format!("/media/{id}/video/index.m3u8"))
            .into_response();
    }

    if state.def(&id).is_some() {
        return axum::response::Redirect::temporary(&format!("/media/{id}/audio")).into_response();
    }

    not_found().await.into_response()
}

async fn serve_hls(dir: PathBuf, rest: String) -> Response {
    let candidate = dir.join(rest.trim_start_matches('/'));
    let Ok(path) = candidate.canonicalize() else {
        return not_found().await.into_response();
    };

    if !path.starts_with(&dir) {
        return not_found().await.into_response();
    }

    let Ok(data) = tokio::fs::read(&path).await else {
        return not_found().await.into_response();
    };

    let mime = match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "m3u8" => "application/vnd.apple.mpegurl",
        "ts" => "video/mp2t",
        "m4s" => "video/iso.segment",
        _ => "application/octet-stream",
    };

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

    (headers, data).into_response()
}

async fn add_stream(
    State(state): State<Arc<AppState>>,
    Json(def): Json<crate::state::StreamDef>,
) -> Response {
    match state.add_stream(def) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn remove_stream(
    State(state): State<Arc<AppState>>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let id = body
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    match state.remove_stream(id) {
        Ok(()) => Json(json!({ "ok": true, "applied": true })).into_response(),
        Err(err) => bad_request(&err.to_string()),
    }
}

async fn list_streams(State(state): State<Arc<AppState>>) -> Json<Value> {
    let streams: Vec<Value> = state
        .all_streams()
        .iter()
        .map(|handle| {
            json!({
                "id": handle.id,
                "name": handle.name,
                "tracks": state.titles(&handle.id),
                "current": state
                    .station(&handle.id)
                    .and_then(|station| station.lock().unwrap().progress())
                    .map(|(title, position, duration)| json!({
                        "title": title,
                        "position_ms": (position * 1000.0) as u64,
                        "duration_ms": (duration * 1000.0) as u64,
                    })),
                "listeners": state.listeners(&handle.id),
            })
        })
        .collect();

    Json(json!({ "streams": streams }))
}

fn parse_audio_params(query: &HashMap<String, String>) -> Result<AudioParams, String> {
    let mut bitrate_kbps = 128usize;
    let mut start = None;
    let mut loop_one = false;
    let mut icy = false;

    for (key, value) in query {
        match key.as_str() {
            "q" => {
                let Some((_, kbps)) = PRESETS.iter().find(|(name, _)| *name == value) else {
                    return Err(format!(
                        "unknown preset '{value}', expected low|balanced|high|ultra"
                    ));
                };
                bitrate_kbps = *kbps;
            }
            "abr" => {
                let kbps = value
                    .parse::<usize>()
                    .map_err(|_| "abr must be an integer (kbps)".to_owned())?;
                if !(32..=320).contains(&kbps) {
                    return Err("abr must be within 32..=320".to_owned());
                }
                bitrate_kbps = kbps;
            }
            "t" => {
                let seconds = value
                    .parse::<f64>()
                    .map_err(|_| "t must be a number (seconds)".to_owned())?;
                if !seconds.is_finite() || !(0.0..=86_400.0).contains(&seconds) {
                    return Err("t must be within 0..=86400 seconds".to_owned());
                }
                start = Some(seconds);
            }
            "loop" => {
                loop_one = match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("loop must be 0 or 1".to_owned()),
                };
            }
            "fmt" => {
                if value != "mp3" {
                    return Err("audio endpoint only supports fmt=mp3".to_owned());
                }
            }
            "icy" => {
                icy = match value.as_str() {
                    "0" => false,
                    "1" => true,
                    _ => return Err("icy must be 0 or 1".to_owned()),
                };
            }
            "token" | "_" => {}
            other => return Err(format!("unknown parameter '{other}'")),
        }
    }

    Ok(AudioParams {
        profile: AudioProfile {
            sample_rate: 44_100,
            channels: 2,
            bitrate: bitrate_kbps * 1000,
        },
        start,
        loop_one,
        icy,
    })
}

async fn audio(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(def) = state.def(&id) else {
        return not_found().await.into_response();
    };

    let params = match parse_audio_params(&query) {
        Ok(params) => params,
        Err(err) => return bad_request(&err),
    };

    let profile = params.profile.clone();

    let Some(handle) = state.variant(&def, profile, params.start, params.loop_one) else {
        return too_many_variants();
    };

    let receiver = handle.hub.subscribe_audio();

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/mpeg"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    headers.insert(
        "icy-name",
        HeaderValue::from_str(&handle.name)
            .unwrap_or_else(|_| HeaderValue::from_static("streampushing")),
    );
    headers.insert(
        "icy-br",
        HeaderValue::from_str(&params.profile.bitrate.div_ceil(1000).to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("128")),
    );
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));

    if params.icy {
        headers.insert("icy-metaint", HeaderValue::from_static("8192"));
    }

    let body = if params.icy {
        let bus = state.bus(&id).expect("stream bus must exist");
        Body::from_stream(icy_stream(receiver, bus))
    } else {
        Body::from_stream(ReceiverStream::new(receiver).map(Ok::<_, std::io::Error>))
    };

    (headers, body).into_response()
}

async fn events(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(bus) = state.bus(&id) else {
        return not_found().await.into_response();
    };

    let initial = bus.current().into_iter().map(track_event);
    let live = BroadcastStream::new(bus.subscribe()).filter_map(|item| match item {
        Ok(event) => Some(track_event(event)),
        Err(err) => {
            warn!(%err, "sse receiver lagged");
            None
        }
    });

    let stream = tokio_stream::iter(initial).chain(live);

    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

fn track_event(event: TrackEvent) -> Result<Event, Infallible> {
    Ok(Event::default()
        .event("track")
        .json_data(event)
        .expect("serialize track event"))
}

fn bad_request(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
}

fn too_many_variants() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({ "error": "too many audio variants for this stream (max 4)" })),
    )
        .into_response()
}

async fn not_found() -> (StatusCode, Json<Value>) {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}
const ICY_METAINT: usize = 8192;

/// 在音频字节之间按 icy-metaint 插入 StreamTitle 元数据（BASS/VCMP 用）。
/// 浏览器不解析 ICY，所以只有显式 `?icy=1` 时才启用。
fn icy_stream(
    receiver: tokio::sync::mpsc::Receiver<axum::body::Bytes>,
    bus: Arc<crate::hub::EventBus>,
) -> impl tokio_stream::Stream<Item = Result<axum::body::Bytes, std::io::Error>> {
    async_stream::stream! {
        let mut receiver = receiver;
        let mut since_meta = 0usize;

        while let Some(chunk) = receiver.recv().await {
            let mut data = chunk;

            while !data.is_empty() {
                let take = (ICY_METAINT - since_meta).min(data.len());
                yield Ok(data.slice(..take));
                since_meta += take;
                data = data.slice(take..);

                if since_meta == ICY_METAINT {
                    let title = bus
                        .current()
                        .map(|event| event.title)
                        .unwrap_or_default()
                        .replace("'", " ");

                    let text = format!("StreamTitle='{title}';");
                    let mut meta = text.into_bytes();
                    let blocks = meta.len().div_ceil(16);
                    meta.resize(blocks * 16, 0);

                    let mut block = Vec::with_capacity(1 + meta.len());
                    block.push(blocks as u8);
                    block.extend_from_slice(&meta);

                    yield Ok(axum::body::Bytes::from(block));
                    since_meta = 0;
                }
            }
        }
    }
}
