use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sp_media::{AudioProfile, Track, Transcoder};
use tracing::{error, info, warn};

use crate::{hub::TrackEvent, state::StreamHandle, station::Station};

pub fn spawn(
    handle: Arc<StreamHandle>,
    station: Arc<Mutex<Station>>,
    profile: AudioProfile,
    loop_one: bool,
) {
    let name = format!("stream-{}", handle.id);
    std::thread::Builder::new()
        .name(name)
        .spawn(move || run(handle, station, profile, loop_one))
        .expect("failed to spawn stream worker");
}

fn run(
    handle: Arc<StreamHandle>,
    station: Arc<Mutex<Station>>,
    profile: AudioProfile,
    loop_one: bool,
) {
    let mut transcoder = match Transcoder::new(profile) {
        Ok(transcoder) => transcoder,
        Err(err) => {
            error!(stream = %handle.id, %err, "failed to init mp3 encoder");
            return;
        }
    };

    let mut last_refresh = Instant::now();
    let mut looped_track: Option<Track> = None;

    loop {
        if handle.shutdown.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }

        if last_refresh.elapsed() >= Duration::from_secs(2) {
            station.lock().unwrap().refresh();
            last_refresh = Instant::now();
        }

        if handle.paused.load(std::sync::atomic::Ordering::Relaxed) {
            if handle.hub.has_subscribers() {
                let _ = transcoder.silence(0.5, |bytes| handle.hub.publish(bytes));
            }
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        if !handle.hub.has_subscribers() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let selected = if loop_one {
            looped_track.clone().map(|track| (track, 0.0))
        } else {
            station.lock().unwrap().current()
        };

        let Some((track, offset)) = selected else {
            if handle.hub.has_subscribers() {
                let _ = transcoder.silence(0.5, |bytes| handle.hub.publish(bytes));
            }
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };

        looped_track = Some(track.clone());

        handle.hub.set_track(TrackEvent {
            stream: handle.stream.clone(),
            title: track.title.clone(),
            path: track.path.display().to_string(),
            duration_ms: sp_media::duration_ms(&track.path),
        });

        info!(stream = %handle.id, track = %track.title, offset, "playing");

        let result = transcoder.transcode(&track, Some(offset), |bytes| {
            handle.hub.publish(bytes);
            !handle
                .skip
                .swap(false, std::sync::atomic::Ordering::Relaxed)
                && handle.hub.has_subscribers()
        });

        if let Err(err) = result {
            warn!(stream = %handle.id, track = %track.title, %err, "playback failed");
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}
