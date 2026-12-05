mod cache;
mod hub;
mod link;
mod routes;
mod state;
mod station;
mod store;
mod video;
mod worker;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sp_core::{Config, PlayOrder};
use sp_media::AudioProfile;
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::hub::EventBus;
use crate::state::{AppState, StreamDef, StreamHandle};
use crate::station::Station;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".to_owned());

    let config = Config::load(&config_path)?;
    init_tracing(&config);
    sp_media::init()?;

    let addr: SocketAddr = config.server.bind.parse()?;
    let data_dir = config
        .cache
        .dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let store = Arc::new(store::Store::open(&data_dir.join("streampushing.db"))?);
    store.seed(&config.links)?;
    let links = store.links()?;

    let mut defs = Vec::new();

    for stream in &config.streams {
        defs.push(StreamDef {
            id: stream.id.clone(),
            name: stream.name.clone(),
            dir: stream.dir.clone(),
            order: stream.order,
        });
    }

    for row in &links {
        let link: sp_core::LinkConfig = row.clone().into();
        let dir = data_dir.join("cache").join("links").join(&link.id);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            error!(link = %link.id, %err, "create link cache dir failed");
        }

        link::spawn(
            &link,
            &dir,
            config.proxy.as_deref(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        defs.push(StreamDef {
            id: link.id.clone(),
            name: link.name.clone(),
            dir,
            order: PlayOrder::Seq,
        });
    }

    let mut streams = Vec::new();
    let mut buses: HashMap<String, Arc<EventBus>> = HashMap::new();
    let mut stations: HashMap<String, Arc<Mutex<Station>>> = HashMap::new();

    for def in &defs {
        let bus = Arc::new(EventBus::new());
        buses.insert(def.id.clone(), Arc::clone(&bus));

        let station = Arc::new(Mutex::new(Station::new(def.dir.clone(), def.order)));
        stations.insert(def.id.clone(), Arc::clone(&station));

        let handle = Arc::new(StreamHandle::with_bus(&def.id, &def.name, bus));
        worker::spawn(Arc::clone(&handle), station, AudioProfile::default(), false);

        info!(stream = %def.id, dir = %def.dir.display(), "spawning stream");
        streams.push(handle);
    }

    let mut videos = HashMap::new();
    for video in &config.videos {
        let handle = video::spawn(video, &data_dir);
        info!(video = %handle.id, file = %video.file.display(), "hls stream ready");
        videos.insert(handle.id.clone(), handle);
    }
    for ingest in &config.ingests {
        let handle = video::spawn_ingest(ingest, &data_dir);
        info!(ingest = %handle.id, port = ingest.port, "rtmp ingest ready");
        videos.insert(handle.id.clone(), handle);
    }

    {
        let cache_dir = data_dir.join("cache");
        let limit = config.cache.size_mb * 1024 * 1024;
        tokio::spawn(async move {
            loop {
                let dir = cache_dir.clone();
                let removed = tokio::task::spawn_blocking(move || cache::prune(&dir, limit))
                    .await
                    .unwrap_or(0);
                if removed > 0 {
                    info!(removed, "cache pruned");
                }
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
        });
    }

    let state = Arc::new(AppState::new(
        defs,
        streams,
        buses,
        stations,
        videos,
        data_dir.join("cache"),
        store,
        config.auth.clone(),
    ));
    let app = routes::router(state).layer(TraceLayer::new_for_http());

    let listeners = bind_all(addr).await?;
    let bound: Vec<SocketAddr> = listeners
        .iter()
        .filter_map(|listener| listener.local_addr().ok())
        .collect();

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = shutdown_tx.send(true);
    });

    let mut tasks = Vec::new();
    for listener in listeners {
        let app = app.clone();
        let mut shutdown = shutdown_rx.clone();
        tasks.push(tokio::spawn(async move {
            let result = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    while shutdown.changed().await.is_ok() {
                        if *shutdown.borrow() {
                            break;
                        }
                    }
                })
                .await;

            if let Err(err) = result {
                error!(%err, "server task failed");
            }
        }));
    }

    for addr in &bound {
        info!(%addr, "listening");
    }
    if let Some(ip) = lan_ipv4() {
        info!(url = %format!("http://{ip}:{}/", addr.port()), "open from LAN");
    }

    let mut shutdown = shutdown_rx;
    while shutdown.changed().await.is_ok() {
        if *shutdown.borrow() {
            break;
        }
    }

    for task in tasks {
        let _ = task.await;
    }

    info!("server stopped");
    Ok(())
}

/// 未指定地址时同时监听 IPv4 与 IPv6（v6only），避免 hostname 解析到 IPv6 时连不上。
async fn bind_all(addr: SocketAddr) -> anyhow::Result<Vec<TcpListener>> {
    if !addr.ip().is_unspecified() {
        return Ok(vec![TcpListener::bind(addr).await?]);
    }

    let port = addr.port();
    let mut listeners = Vec::new();

    listeners
        .push(TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)).await?);

    match bind_v6(port) {
        Ok(listener) => listeners.push(listener),
        Err(err) => warn!(%err, port, "ipv6 listener unavailable"),
    }

    Ok(listeners)
}

fn bind_v6(port: u16) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};

    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_only_v6(true)?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port).into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;

    TcpListener::from_std(socket.into())
}

/// 通过路由表探测本机局域网 IPv4（UDP connect 不会真的发包）。
fn lan_ipv4() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;

    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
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
