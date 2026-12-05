use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use sp_core::PlayOrder;
use sp_media::AudioProfile;

use crate::{
    hub::{EventBus, Hub},
    station::Station,
    video::VideoHandle,
    worker,
};

/// 配置文件里的流定义。
#[derive(Clone, Debug)]
pub struct StreamDef {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub order: PlayOrder,
}

pub struct StreamHandle {
    /// 内部 key：基础流是配置 id，质量变体是 `id|bitrate|start|loop`。
    pub id: String,
    /// 对外展示的流 id（变体也指向基础流）。
    pub stream: String,
    pub name: String,
    pub hub: Arc<Hub>,
    pub paused: std::sync::atomic::AtomicBool,
    pub skip: std::sync::atomic::AtomicBool,
    pub shutdown: std::sync::atomic::AtomicBool,
}

impl StreamHandle {
    pub fn with_bus(id: impl Into<String>, name: impl Into<String>, bus: Arc<EventBus>) -> Self {
        let id = id.into();
        Self::with_variant(id.clone(), id, name.into(), bus)
    }

    pub fn with_variant(
        id: impl Into<String>,
        stream: impl Into<String>,
        name: impl Into<String>,
        bus: Arc<EventBus>,
    ) -> Self {
        Self {
            id: id.into(),
            stream: stream.into(),
            name: name.into(),
            hub: Arc::new(Hub::new(bus)),
            paused: std::sync::atomic::AtomicBool::new(false),
            skip: std::sync::atomic::AtomicBool::new(false),
            shutdown: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

pub struct AppState {
    pub defs: Vec<StreamDef>,
    pub streams: Vec<Arc<StreamHandle>>,
    base: HashMap<String, Arc<StreamHandle>>,
    buses: HashMap<String, Arc<EventBus>>,
    stations: HashMap<String, Arc<Mutex<Station>>>,
    videos: HashMap<String, Arc<VideoHandle>>,
    cache_dir: PathBuf,
    store: Arc<crate::store::Store>,
    auth_enabled: bool,
    auth_token: String,
    variants: Mutex<HashMap<String, Arc<StreamHandle>>>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        defs: Vec<StreamDef>,
        streams: Vec<Arc<StreamHandle>>,
        buses: HashMap<String, Arc<EventBus>>,
        stations: HashMap<String, Arc<Mutex<Station>>>,
        videos: HashMap<String, Arc<VideoHandle>>,
        cache_dir: PathBuf,
        store: Arc<crate::store::Store>,
        auth: sp_core::AuthConfig,
    ) -> Self {
        let base = streams
            .iter()
            .map(|handle| (handle.id.clone(), handle.clone()))
            .collect();

        Self {
            defs,
            streams,
            base,
            buses,
            stations,
            videos,
            cache_dir,
            store,
            auth_enabled: auth.enabled,
            auth_token: auth.token,
            variants: Mutex::new(HashMap::new()),
        }
    }

    pub fn bus(&self, id: &str) -> Option<Arc<EventBus>> {
        self.buses.get(id).cloned()
    }

    pub fn def(&self, id: &str) -> Option<&StreamDef> {
        self.defs.iter().find(|def| def.id == id)
    }

    pub fn auth_enabled(&self) -> bool {
        self.auth_enabled
    }

    pub fn auth_token(&self) -> &str {
        &self.auth_token
    }

    pub fn stream(&self, id: &str) -> Option<Arc<StreamHandle>> {
        self.streams.iter().find(|handle| handle.id == id).cloned()
    }

    pub fn station(&self, id: &str) -> Option<Arc<Mutex<Station>>> {
        self.stations.get(id).cloned()
    }

    pub fn store(&self) -> &crate::store::Store {
        &self.store
    }

    pub fn cache_dir(&self) -> &PathBuf {
        &self.cache_dir
    }

    pub fn video(&self, id: &str) -> Option<Arc<VideoHandle>> {
        self.videos.get(id).cloned()
    }

    pub fn videos(&self) -> Vec<Arc<VideoHandle>> {
        self.videos.values().cloned().collect()
    }

    pub fn titles(&self, id: &str) -> Vec<String> {
        self.stations
            .get(id)
            .map(|station| station.lock().unwrap().titles())
            .unwrap_or_default()
    }

    pub fn listeners(&self, id: &str) -> usize {
        let mut total = self
            .base
            .get(id)
            .map(|handle| handle.hub.listeners())
            .unwrap_or(0);

        let prefix = format!("{id}|");
        let variants = self.variants.lock().unwrap();
        for (key, handle) in variants.iter() {
            if key.starts_with(&prefix) {
                total += handle.hub.listeners();
            }
        }

        total
    }

    /// 按参数取（或创建）一个音频变体。
    pub fn variant(
        &self,
        def: &StreamDef,
        profile: AudioProfile,
        start: Option<f64>,
        loop_one: bool,
    ) -> Option<Arc<StreamHandle>> {
        let key = format!(
            "{}|{}|{}|{}",
            def.id,
            profile.bitrate,
            start.unwrap_or(0.0),
            u8::from(loop_one)
        );

        let mut variants = self.variants.lock().unwrap();
        if let Some(handle) = variants.get(&key) {
            return Some(handle.clone());
        }

        let per_stream = variants
            .keys()
            .filter(|key| key.starts_with(&format!("{}|", def.id)))
            .count();
        if per_stream >= 4 {
            return None;
        }

        let bus = self
            .bus(&def.id)
            .unwrap_or_else(|| Arc::new(EventBus::new()));
        let station = self
            .stations
            .get(&def.id)
            .cloned()
            .unwrap_or_else(|| Arc::new(Mutex::new(Station::new(def.dir.clone(), def.order))));

        let handle = Arc::new(StreamHandle::with_variant(
            key.clone(),
            def.id.clone(),
            def.name.clone(),
            bus,
        ));
        worker::spawn(Arc::clone(&handle), station, profile, loop_one);
        variants.insert(key, handle.clone());
        Some(handle)
    }
}
