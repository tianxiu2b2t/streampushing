mod hub;
mod routes;
mod state;
mod worker;

use std::{net::SocketAddr, sync::Arc};

use sp_core::Config;
use sp_media::AudioProfile;
use tower_http::trace::TraceLayer;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

use crate::state::{AppState, StreamDef, StreamHandle};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".to_owned());

    let config = Config::load(&config_path)?;
    init_tracing(&config);
    sp_media::init()?;

    let addr: SocketAddr = config.server.bind.parse()?;

    let mut defs = Vec::new();
    let mut streams = Vec::new();

    for stream in &config.streams {
        let def = StreamDef {
            id: stream.id.clone(),
            name: stream.name.clone(),
            dir: stream.dir.clone(),
            order: stream.order,
        };

        let handle = Arc::new(StreamHandle::new(&def.id, &def.name));
        worker::spawn(
            Arc::clone(&handle),
            def.dir.clone(),
            def.order,
            AudioProfile::default(),
            None,
            false,
        );

        info!(stream = %def.id, dir = %def.dir.display(), "spawning stream");
        streams.push(handle);
        defs.push(def);
    }

    let state = Arc::new(AppState::new(defs, streams));
    let app = routes::router(state).layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(%addr, "server listening on all interfaces");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    info!("server stopped");
    Ok(())
}

fn init_tracing(config: &Config) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(config.log.level.clone()));

    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);

    if config.log.json {
        builder.json().init();
    } else {
        builder.init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!(%err, "failed to listen for ctrl-c");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => error!(%err, "failed to install SIGTERM handler"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
