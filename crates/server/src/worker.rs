use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sp_core::PlayOrder;
use sp_media::{AudioProfile, Track, Transcoder, scan, shuffle};
use tracing::{error, info, warn};

use crate::{hub::TrackEvent, state::StreamHandle};

pub fn spawn(
    handle: Arc<StreamHandle>,
    dir: PathBuf,
    order: PlayOrder,
    profile: AudioProfile,
    start: Option<f64>,
    loop_one: bool,
) {
    let name = format!("stream-{}", handle.id);
    std::thread::Builder::new()
        .name(name)
        .spawn(move || run(handle, dir, order, profile, start, loop_one))
        .expect("failed to spawn stream worker");
}

/// 目录热更新：与旧 streamradio 的 check_files_and_reload 对齐，
/// 新增/删除文件后无需重启（播放中每 2 秒检查一次）。
fn refresh_library(library: &Mutex<Vec<Track>>, handle: &StreamHandle, dir: &Path) {
    let Ok(fresh) = scan(dir) else {
        return;
    };

    let changed = {
        let current = library.lock().unwrap();
        current.len() != fresh.len()
            || current
                .iter()
                .zip(fresh.iter())
                .any(|(old, new)| old.path != new.path)
    };

    if !changed {
        return;
    }

    let titles = fresh.iter().map(|track| track.title.clone()).collect();
    *library.lock().unwrap() = fresh;
    handle.set_tracks(titles);
    info!(stream = %handle.id, dir = %dir.display(), "media library updated");
}

fn run(
    handle: Arc<StreamHandle>,
    dir: PathBuf,
    order: PlayOrder,
    profile: AudioProfile,
    start: Option<f64>,
    loop_one: bool,
) {
    if let Err(err) = std::fs::create_dir_all(&dir) {
        error!(stream = %handle.id, dir = %dir.display(), %err, "create media dir failed");
    }

    let mut initial = match scan(&dir) {
        Ok(tracks) => tracks,
        Err(err) => {
            error!(stream = %handle.id, dir = %dir.display(), %err, "scan media dir failed");
            Vec::new()
        }
    };

    if matches!(order, PlayOrder::Random) {
        shuffle(&mut initial);
    }

    handle.set_tracks(initial.iter().map(|track| track.title.clone()).collect());
    info!(stream = %handle.id, tracks = initial.len(), "stream ready");

    let library = Arc::new(Mutex::new(initial));
    let sample_rate = profile.sample_rate;

    let mut transcoder = match Transcoder::new(profile) {
        Ok(transcoder) => transcoder,
        Err(err) => {
            error!(stream = %handle.id, %err, "failed to init mp3 encoder");
            return;
        }
    };

    let mut index = 0usize;
    let mut pending_offset = start;
    let mut last_scan = Instant::now();

    loop {
        if last_scan.elapsed() >= Duration::from_secs(2) {
            refresh_library(&library, &handle, &dir);
            last_scan = Instant::now();
        }

        if !handle.hub.has_subscribers() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let tracks = library.lock().unwrap().clone();
        if tracks.is_empty() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if index >= tracks.len() {
            index = 0;
        }

        let track = tracks[index].clone();
        let duration_ms = sp_media::duration_ms(&track.path);

        handle.hub.set_track(TrackEvent {
            stream: handle.stream.clone(),
            title: track.title.clone(),
            path: track.path.display().to_string(),
            duration_ms,
        });

        info!(stream = %handle.id, track = %track.title, "playing");

        let offset = pending_offset.take();
        let library_for_scan = Arc::clone(&library);
        let handle_for_scan = Arc::clone(&handle);
        let dir_for_scan = dir.clone();
        let mut scan_clock = Instant::now();

        let result = transcoder.transcode(&track, offset, |bytes| {
            handle.hub.publish(bytes);

            if scan_clock.elapsed() >= Duration::from_secs(2) {
                scan_clock = Instant::now();
                refresh_library(&library_for_scan, &handle_for_scan, &dir_for_scan);
            }

            handle.hub.has_subscribers()
        });

        let tracks = library.lock().unwrap().clone();
        let position = tracks.iter().position(|item| item.path == track.path);

        match result {
            Ok(samples) => {
                let played = offset.unwrap_or(0.0) + samples as f64 / f64::from(sample_rate);

                if loop_one {
                    pending_offset = Some(0.0);
                } else if duration_ms == 0 || played + 0.5 >= duration_ms as f64 / 1000.0 {
                    index = position.map_or(0, |item| (item + 1) % tracks.len());
                    pending_offset = None;
                } else {
                    pending_offset = Some(played);
                    if let Some(item) = position {
                        index = item;
                    }
                }
            }
            Err(err) => {
                warn!(stream = %handle.id, track = %track.title, %err, "playback failed");
                index = position.map_or(0, |item| (item + 1) % tracks.len());
                pending_offset = None;
            }
        }
    }
}
