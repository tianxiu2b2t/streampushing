use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use sp_core::PlayOrder;
use sp_media::AudioProfile;

use crate::{
    hub::{EventBus, Hub},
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
    tracks: Mutex<Vec<String>>,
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
            tracks: Mutex::new(Vec::new()),
        }
    }

    pub fn set_tracks(&self, tracks: Vec<String>) {
        *self.tracks.lock().unwrap() = tracks;
    }

    pub fn track_list(&self) -> Vec<String> {
        self.tracks.lock().unwrap().clone()
    }
}

pub struct AppState {
    pub defs: Vec<StreamDef>,
    pub streams: Vec<Arc<StreamHandle>>,
    base: HashMap<String, Arc<StreamHandle>>,
    buses: HashMap<String, Arc<EventBus>>,
    variants: Mutex<HashMap<String, Arc<StreamHandle>>>,
}

impl AppState {
    pub fn new(
        defs: Vec<StreamDef>,
        streams: Vec<Arc<StreamHandle>>,
        buses: HashMap<String, Arc<EventBus>>,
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
            variants: Mutex::new(HashMap::new()),
        }
    }

    pub fn base(&self, id: &str) -> Option<Arc<StreamHandle>> {
        self.base.get(id).cloned()
    }

    pub fn bus(&self, id: &str) -> Option<Arc<EventBus>> {
        self.buses.get(id).cloned()
    }

    pub fn def(&self, id: &str) -> Option<&StreamDef> {
        self.defs.iter().find(|def| def.id == id)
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
        let handle = Arc::new(StreamHandle::with_variant(
            key.clone(),
            def.id.clone(),
            def.name.clone(),
            bus,
        ));
        worker::spawn(
            Arc::clone(&handle),
            def.dir.clone(),
            def.order,
            profile,
            start,
            loop_one,
        );
        variants.insert(key, handle.clone());
        Some(handle)
    }
}
