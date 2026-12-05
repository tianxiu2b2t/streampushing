use std::sync::Mutex;

use axum::body::Bytes;
use serde::Serialize;
use tokio::sync::{broadcast, mpsc};

#[derive(Clone, Debug, Serialize)]
pub struct TrackEvent {
    pub stream: String,
    pub title: String,
    pub path: String,
    pub duration_ms: u64,
}

pub struct Hub {
    subscribers: Mutex<Vec<mpsc::Sender<Bytes>>>,
    events: broadcast::Sender<TrackEvent>,
    current: Mutex<Option<TrackEvent>>,
}

impl Hub {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            subscribers: Mutex::new(Vec::new()),
            events,
            current: Mutex::new(None),
        }
    }

    /// 新听众会从下一个完整 MP3 包开始接收。
    pub fn subscribe_audio(&self) -> mpsc::Receiver<Bytes> {
        let (sender, receiver) = mpsc::channel(256);
        self.subscribers.lock().unwrap().push(sender);
        receiver
    }

    /// 慢客户端直接剔除，绝不丢中间字节造成爆音。
    pub fn publish(&self, data: &[u8]) {
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|sender| sender.try_send(Bytes::copy_from_slice(data)).is_ok());
    }

    pub fn has_subscribers(&self) -> bool {
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|sender| !sender.is_closed());
        !subscribers.is_empty()
    }

    pub fn set_track(&self, event: TrackEvent) {
        *self.current.lock().unwrap() = Some(event.clone());
        let _ = self.events.send(event);
    }

    pub fn current(&self) -> Option<TrackEvent> {
        self.current.lock().unwrap().clone()
    }

    pub fn events(&self) -> broadcast::Receiver<TrackEvent> {
        self.events.subscribe()
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}
