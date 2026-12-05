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
#[derive(Clone, Debug, serde::Deserialize)]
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

#[derive(Default)]
struct Dynamic {
    defs: HashMap<String, StreamDef>,
    buses: HashMap<String, Arc<EventBus>>,
    stations: HashMap<String, Arc<Mutex<Station>>>,
    streams: HashMap<String, Arc<StreamHandle>>,
    stops: HashMap<String, Arc<std::sync::atomic::AtomicBool>>,
}

pub struct AppState {
    pub defs: Vec<StreamDef>,
    pub streams: Vec<Arc<StreamHandle>>,
    buses: HashMap<String, Arc<EventBus>>,
    stations: HashMap<String, Arc<Mutex<Station>>>,
    videos: Mutex<HashMap<String, Arc<VideoHandle>>>,
    cache_dir: PathBuf,
    store: Arc<crate::store::Store>,
    auth_enabled: bool,
    auth_token: String,
    variants: Mutex<HashMap<String, Arc<StreamHandle>>>,
    dynamic: Mutex<Dynamic>,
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
        Self {
            defs,
            streams,
            buses,
            stations,
            videos: Mutex::new(videos),
            cache_dir,
            store,
            auth_enabled: auth.enabled,
            auth_token: auth.token,
            variants: Mutex::new(HashMap::new()),
            dynamic: Mutex::new(Dynamic::default()),
        }
    }

    pub fn bus(&self, id: &str) -> Option<Arc<EventBus>> {
        if let Some(bus) = self.dynamic.lock().unwrap().buses.get(id) {
            return Some(bus.clone());
        }
        self.buses.get(id).cloned()
    }

    pub fn def(&self, id: &str) -> Option<StreamDef> {
        if let Some(def) = self.dynamic.lock().unwrap().defs.get(id) {
            return Some(def.clone());
        }
        self.defs.iter().find(|def| def.id == id).cloned()
    }

    pub fn all_streams(&self) -> Vec<Arc<StreamHandle>> {
        let mut streams = self.streams.clone();
        streams.extend(self.dynamic.lock().unwrap().streams.values().cloned());
        streams
    }

    pub fn auth_enabled(&self) -> bool {
        self.auth_enabled
    }

    pub fn auth_token(&self) -> &str {
        &self.auth_token
    }

    pub fn stream(&self, id: &str) -> Option<Arc<StreamHandle>> {
        if let Some(handle) = self.dynamic.lock().unwrap().streams.get(id) {
            return Some(handle.clone());
        }
        self.streams.iter().find(|handle| handle.id == id).cloned()
    }

    pub fn station(&self, id: &str) -> Option<Arc<Mutex<Station>>> {
        if let Some(station) = self.dynamic.lock().unwrap().stations.get(id) {
            return Some(station.clone());
        }
        self.stations.get(id).cloned()
    }

    pub fn store(&self) -> &crate::store::Store {
        &self.store
    }

    pub fn cache_dir(&self) -> &PathBuf {
        &self.cache_dir
    }

    pub fn video(&self, id: &str) -> Option<Arc<VideoHandle>> {
        self.videos.lock().unwrap().get(id).cloned()
    }

    pub fn stream_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.defs.iter().map(|def| def.dir.clone()).collect();
        {
            let dynamic = self.dynamic.lock().unwrap();
            dirs.extend(dynamic.defs.values().map(|def| def.dir.clone()));
        }
        dirs.push(self.cache_dir.join("links"));
        dirs
    }

    pub fn videos(&self) -> Vec<Arc<VideoHandle>> {
        self.videos.lock().unwrap().values().cloned().collect()
    }

    pub fn add_video(&self, config: &sp_core::VideoConfig) -> anyhow::Result<()> {
        let data_dir = self
            .cache_dir
            .parent()
            .map(|path| path.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let handle = crate::video::spawn(config, &data_dir);
        self.videos
            .lock()
            .unwrap()
            .insert(handle.id.clone(), handle);
        Ok(())
    }

    pub fn add_ingest(&self, config: &sp_core::IngestConfig) -> anyhow::Result<()> {
        let data_dir = self
            .cache_dir
            .parent()
            .map(|path| path.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let handle = crate::video::spawn_ingest(config, &data_dir);
        self.videos
            .lock()
            .unwrap()
            .insert(handle.id.clone(), handle);
        Ok(())
    }

    pub fn remove_video(&self, id: &str) -> anyhow::Result<()> {
        let handle = self.videos.lock().unwrap().remove(id);
        let Some(handle) = handle else {
            anyhow::bail!("video '{id}' not found");
        };
        handle.stop();
        Ok(())
    }

    pub fn titles(&self, id: &str) -> Vec<String> {
        self.station(id)
            .map(|station| station.lock().unwrap().titles())
            .unwrap_or_default()
    }

    pub fn listeners(&self, id: &str) -> usize {
        let mut total = self
            .stream(id)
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
            .station(&def.id)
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
impl AppState {
    pub fn add_stream(&self, def: StreamDef) -> anyhow::Result<()> {
        if self.def(&def.id).is_some() {
            anyhow::bail!("stream '{}' already exists", def.id);
        }
        if !def.dir.exists() {
            anyhow::bail!("directory '{}' does not exist", def.dir.display());
        }

        let bus = Arc::new(EventBus::new());
        let station = Arc::new(Mutex::new(Station::new(def.dir.clone(), def.order)));
        let handle = Arc::new(StreamHandle::with_bus(&def.id, &def.name, bus.clone()));
        worker::spawn(
            Arc::clone(&handle),
            Arc::clone(&station),
            AudioProfile::default(),
            false,
        );

        let mut dynamic = self.dynamic.lock().unwrap();
        dynamic.buses.insert(def.id.clone(), bus);
        dynamic.stations.insert(def.id.clone(), station);
        dynamic.streams.insert(def.id.clone(), handle);
        dynamic.defs.insert(def.id.clone(), def);
        Ok(())
    }

    pub fn remove_stream(&self, id: &str) -> anyhow::Result<()> {
        let mut dynamic = self.dynamic.lock().unwrap();
        let handle = dynamic.streams.remove(id);
        dynamic.defs.remove(id);
        dynamic.buses.remove(id);
        dynamic.stations.remove(id);
        let Some(handle) = handle else {
            anyhow::bail!("stream '{id}' is configured in config.toml");
        };
        handle
            .shutdown
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// 运行期新增外链：写入数据库并立即起流。
    pub fn add_link(&self, link: &sp_core::LinkConfig) -> anyhow::Result<()> {
        let dir = self.cache_dir.join("links").join(&link.id);
        std::fs::create_dir_all(&dir)?;

        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        crate::link::spawn(link, &dir, link.proxy.as_deref(), Arc::clone(&stop));

        let def = StreamDef {
            id: link.id.clone(),
            name: link.name.clone(),
            dir,
            order: PlayOrder::Seq,
        };

        let bus = Arc::new(EventBus::new());
        let station = Arc::new(Mutex::new(Station::new(def.dir.clone(), def.order)));
        let handle = Arc::new(StreamHandle::with_bus(&def.id, &def.name, bus.clone()));
        worker::spawn(
            Arc::clone(&handle),
            Arc::clone(&station),
            AudioProfile::default(),
            false,
        );

        {
            let mut dynamic = self.dynamic.lock().unwrap();
            dynamic.defs.insert(def.id.clone(), def);
            dynamic.buses.insert(link.id.clone(), bus);
            dynamic.stations.insert(link.id.clone(), station);
            dynamic.streams.insert(link.id.clone(), handle);
            dynamic.stops.insert(link.id.clone(), stop);
        }

        self.store.upsert_link(link)?;
        Ok(())
    }

    /// 运行期删除外链：停 worker、停下载、删数据库记录。
    pub fn remove_link(&self, id: &str) -> anyhow::Result<()> {
        let (handle, stop) = {
            let mut dynamic = self.dynamic.lock().unwrap();
            let stop = dynamic.stops.remove(id);
            let handle = dynamic.streams.remove(id);
            dynamic.defs.remove(id);
            dynamic.buses.remove(id);
            dynamic.stations.remove(id);
            (handle, stop)
        };

        let Some(handle) = handle else {
            anyhow::bail!("stream '{id}' is configured in config.toml, remove it there");
        };

        handle
            .shutdown
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(stop) = stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }

        self.store.delete_link(id)?;
        Ok(())
    }
}
