use std::path::PathBuf;
use std::time::{Duration, Instant};

use sp_core::PlayOrder;
use sp_media::{Track, duration_ms, scan, shuffle};

/// 一路流的“电台时钟”：所有音质变体都按它计算当前曲目和播放位置，
/// 因此 128k 面板和 320k 直链听到的是同一段。
pub struct Station {
    dir: PathBuf,
    order: PlayOrder,
    playlist: Vec<(Track, u64)>,
    epoch: Instant,
}

impl Station {
    pub fn new(dir: PathBuf, order: PlayOrder) -> Self {
        let mut playlist: Vec<(Track, u64)> = scan(&dir)
            .unwrap_or_default()
            .into_iter()
            .map(|track| {
                let duration = duration_ms(&track.path);
                (track, duration)
            })
            .collect();

        if matches!(order, PlayOrder::Random) {
            shuffle(&mut playlist);
        }

        Self {
            dir,
            order,
            playlist,
            epoch: Instant::now(),
        }
    }

    /// 目录变更时重建播放列表，并保持“当前曲目 + 当前进度”连续。
    pub fn refresh(&mut self) {
        let Ok(fresh) = scan(&self.dir) else {
            return;
        };

        let same = self.playlist.len() == fresh.len()
            && self
                .playlist
                .iter()
                .zip(fresh.iter())
                .all(|(entry, track)| entry.0.path == track.path);

        if same {
            return;
        }

        let now = Instant::now();
        let current = self.current();

        let mut playlist: Vec<(Track, u64)> = Vec::new();

        if let Some((track, offset)) = current {
            let duration = duration_ms(&track.path);
            playlist.push((track.clone(), duration));

            let mut others: Vec<(Track, u64)> = fresh
                .into_iter()
                .filter(|item| item.path != track.path)
                .map(|item| {
                    let duration = duration_ms(&item.path);
                    (item, duration)
                })
                .collect();

            if matches!(self.order, PlayOrder::Random) {
                shuffle(&mut others);
            }

            playlist.extend(others);

            // 让新时间轴从“当前曲目的 offset 秒”继续。
            self.epoch = now
                .checked_sub(Duration::from_secs_f64(offset))
                .unwrap_or(now);
        } else {
            playlist = fresh
                .into_iter()
                .map(|item| {
                    let duration = duration_ms(&item.path);
                    (item, duration)
                })
                .collect();

            if matches!(self.order, PlayOrder::Random) {
                shuffle(&mut playlist);
            }

            self.epoch = now;
        }

        self.playlist = playlist;
    }

    /// 跳到下一首（从 0 开始），所有变体共享。
    pub fn skip(&mut self) {
        if self.playlist.len() < 2 {
            return;
        }

        let Some((track, _)) = self.current() else {
            return;
        };

        if let Some(position) = self
            .playlist
            .iter()
            .position(|(item, _)| item.path == track.path)
        {
            let next = (position + 1) % self.playlist.len();
            self.playlist.rotate_left(next);
            self.epoch = Instant::now();
        }
    }

    /// 当前曲目 + 已播秒数 + 曲目总秒数。
    pub fn progress(&self) -> Option<(String, f64, f64)> {
        let (track, offset) = self.current()?;
        let duration = self
            .playlist
            .iter()
            .find(|(item, _)| item.path == track.path)
            .map(|(_, duration)| *duration as f64 / 1000.0)
            .unwrap_or(0.0);
        Some((track.title, offset, duration))
    }

    pub fn titles(&self) -> Vec<String> {
        self.playlist
            .iter()
            .map(|(track, _)| track.title.clone())
            .collect()
    }

    /// 当前曲目与曲内位置（秒）。时间轴按总时长循环。
    pub fn current(&self) -> Option<(Track, f64)> {
        let total: u64 = self.playlist.iter().map(|(_, duration)| *duration).sum();
        if total == 0 {
            return None;
        }

        let elapsed = (self.epoch.elapsed().as_millis() as u64) % total;
        let mut acc = 0u64;

        for (track, duration) in &self.playlist {
            if *duration == 0 {
                continue;
            }

            if elapsed < acc + *duration {
                return Some((track.clone(), (elapsed - acc) as f64 / 1000.0));
            }

            acc += *duration;
        }

        None
    }
}
