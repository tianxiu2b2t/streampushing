use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        Html, IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::get,
};
use serde_json::{Value, json};
use tokio_stream::{
    StreamExt,
    wrappers::{BroadcastStream, ReceiverStream},
};
use tracing::warn;

use crate::{hub::TrackEvent, state::AppState};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(player))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/version", get(api_version))
        .route("/api/streams", get(list_streams))
        .route("/media/{id}/audio", get(audio))
        .route("/media/{id}/events", get(events))
        .fallback(not_found)
        .with_state(state)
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

async fn list_streams(State(state): State<Arc<AppState>>) -> Json<Value> {
    let streams: Vec<Value> = state
        .streams
        .iter()
        .map(|handle| {
            json!({
                "id": handle.id,
                "name": handle.name,
                "tracks": handle.track_list(),
                "current": handle.hub.current(),
            })
        })
        .collect();

    Json(json!({ "streams": streams }))
}

async fn audio(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(handle) = state.stream(&id) else {
        return not_found().await.into_response();
    };

    let receiver = handle.hub.subscribe_audio();
    let stream = ReceiverStream::new(receiver).map(Ok::<_, std::io::Error>);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/mpeg"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    headers.insert(
        "icy-name",
        HeaderValue::from_str(&handle.name)
            .unwrap_or_else(|_| HeaderValue::from_static("streampushing")),
    );
    headers.insert("icy-br", HeaderValue::from_static("128"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));

    (headers, Body::from_stream(stream)).into_response()
}

async fn events(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(handle) = state.stream(&id) else {
        return not_found().await.into_response();
    };

    let initial = handle.hub.current().into_iter().map(track_event);
    let live = BroadcastStream::new(handle.hub.events()).filter_map(|item| match item {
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

async fn not_found() -> (StatusCode, Json<Value>) {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}
