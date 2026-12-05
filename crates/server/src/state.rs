use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use sp_core::PlayOrder;
use sp_media::AudioProfile;

use crate::{hub::Hub, worker};

/// 配置文件里的流定义。
#[derive(Clone, Debug)]
pub struct StreamDef {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub order: PlayOrder,
}

pub struct StreamHandle {
    /// 基础流是配置里的 id，质量变体是内部 key。
    pub id: String,
    pub name: String,
    pub hub: Arc<Hub>,
    tracks: Mutex<Vec<String>>,
}

impl StreamHandle {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            hub: Arc::new(Hub::new()),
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
    variants: Mutex<HashMap<String, Arc<StreamHandle>>>,
}

impl AppState {
    pub fn new(defs: Vec<StreamDef>, streams: Vec<Arc<StreamHandle>>) -> Self {
        let base = streams
            .iter()
            .map(|handle| (handle.id.clone(), handle.clone()))
            .collect();

        Self {
            defs,
            streams,
            base,
            variants: Mutex::new(HashMap::new()),
        }
    }

    pub fn base(&self, id: &str) -> Option<Arc<StreamHandle>> {
        self.base.get(id).cloned()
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

        let handle = Arc::new(StreamHandle::new(key.clone(), def.name.clone()));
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
