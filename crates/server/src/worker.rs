use std::{path::PathBuf, sync::Arc, time::Duration};

use sp_core::PlayOrder;
use sp_media::{AudioProfile, Transcoder, scan, shuffle};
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

    let mut tracks = match scan(&dir) {
        Ok(tracks) => tracks,
        Err(err) => {
            error!(stream = %handle.id, dir = %dir.display(), %err, "scan media dir failed");
            return;
        }
    };

    if tracks.is_empty() {
        warn!(stream = %handle.id, dir = %dir.display(), "no media files found");
        return;
    }

    if matches!(order, PlayOrder::Random) {
        shuffle(&mut tracks);
    }

    handle.set_tracks(tracks.iter().map(|track| track.title.clone()).collect());
    info!(stream = %handle.id, tracks = tracks.len(), "stream ready");

    let mut transcoder = match Transcoder::new(profile) {
        Ok(transcoder) => transcoder,
        Err(err) => {
            error!(stream = %handle.id, %err, "failed to init mp3 encoder");
            return;
        }
    };

    let mut index = 0usize;
    let mut pending_offset = start;

    loop {
        if !handle.hub.has_subscribers() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let track = &tracks[index];
        if !loop_one {
            index = (index + 1) % tracks.len();
        }

        handle.hub.set_track(TrackEvent {
            stream: handle.stream.clone(),
            title: track.title.clone(),
            path: track.path.display().to_string(),
            duration_ms: sp_media::duration_ms(&track.path),
        });

        info!(stream = %handle.id, track = %track.title, "playing");

        let offset = pending_offset.take();
        if let Err(err) = transcoder.transcode(track, offset, |bytes| {
            handle.hub.publish(bytes);
            handle.hub.has_subscribers()
        }) {
            warn!(stream = %handle.id, track = %track.title, %err, "playback failed");
        }
    }
}
