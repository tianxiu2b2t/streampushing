use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use serde::Serialize;
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

/// 每听众缓冲约 100 秒（128kbps 下约 417 字节/包），能扛住标签页后台/短时卡顿。
const AUDIO_QUEUE: usize = 4096;

#[derive(Clone, Debug, Serialize)]
pub struct TrackEvent {
    pub stream: String,
    pub title: String,
    pub path: String,
    pub duration_ms: u64,
}

/// 一路流共享的曲目事件总线：所有质量变体都往这里发，SSE 只订阅一份。
pub struct EventBus {
    events: broadcast::Sender<TrackEvent>,
    current: Mutex<Option<TrackEvent>>,
}

impl EventBus {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            events,
            current: Mutex::new(None),
        }
    }

    pub fn set(&self, event: TrackEvent) {
        *self.current.lock().unwrap() = Some(event.clone());
        let _ = self.events.send(event);
    }

    pub fn current(&self) -> Option<TrackEvent> {
        self.current.lock().unwrap().clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TrackEvent> {
        self.events.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Hub {
    subscribers: Mutex<Vec<mpsc::Sender<Bytes>>>,
    bus: Arc<EventBus>,
}

impl Hub {
    pub fn new(bus: Arc<EventBus>) -> Self {
        Self {
            subscribers: Mutex::new(Vec::new()),
            bus,
        }
    }

    /// 新听众会从下一个完整 MP3 包开始接收。
    pub fn subscribe_audio(&self) -> mpsc::Receiver<Bytes> {
        let (sender, receiver) = mpsc::channel(AUDIO_QUEUE);
        self.subscribers.lock().unwrap().push(sender);
        receiver
    }

    /// 慢客户端直接剔除，绝不丢中间字节造成爆音。
    pub fn publish(&self, data: &[u8]) {
        let packet = Bytes::copy_from_slice(data);
        let mut dropped = 0usize;

        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|sender| match sender.try_send(packet.clone()) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                dropped += 1;
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        });

        if dropped > 0 {
            warn!(dropped, "dropped slow listeners");
        }
    }

    pub fn listeners(&self) -> usize {
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|sender| !sender.is_closed());
        subscribers.len()
    }

    pub fn has_subscribers(&self) -> bool {
        let mut subscribers = self.subscribers.lock().unwrap();
        subscribers.retain(|sender| !sender.is_closed());
        !subscribers.is_empty()
    }

    pub fn set_track(&self, event: TrackEvent) {
        self.bus.set(event);
    }
}
