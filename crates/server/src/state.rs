use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::hub::Hub;

pub struct StreamHandle {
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
    pub streams: Vec<Arc<StreamHandle>>,
    pub by_id: HashMap<String, Arc<StreamHandle>>,
}

impl AppState {
    pub fn new(streams: Vec<Arc<StreamHandle>>) -> Self {
        let by_id = streams
            .iter()
            .map(|handle| (handle.id.clone(), handle.clone()))
            .collect();

        Self { streams, by_id }
    }

    pub fn stream(&self, id: &str) -> Option<Arc<StreamHandle>> {
        self.by_id.get(id).cloned()
    }
}
