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

    loop {
        if !handle.hub.has_subscribers() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let track = &tracks[index];
        let duration_ms = sp_media::duration_ms(&track.path);

        handle.hub.set_track(TrackEvent {
            stream: handle.stream.clone(),
            title: track.title.clone(),
            path: track.path.display().to_string(),
            duration_ms,
        });

        info!(stream = %handle.id, track = %track.title, "playing");

        let offset = pending_offset.take();
        let result = transcoder.transcode(track, offset, |bytes| {
            handle.hub.publish(bytes);
            handle.hub.has_subscribers()
        });

        match result {
            Ok(samples) => {
                let played = offset.unwrap_or(0.0) + samples as f64 / f64::from(sample_rate);

                if loop_one {
                    pending_offset = Some(0.0);
                } else if duration_ms == 0 || played + 0.5 >= duration_ms as f64 / 1000.0 {
                    // 正常播完：下一首
                    index = (index + 1) % tracks.len();
                    pending_offset = None;
                } else {
                    // 听众断开导致中途停下：下次从同一位置继续，不跳歌
                    pending_offset = Some(played);
                }
            }
            Err(err) => {
                warn!(stream = %handle.id, track = %track.title, %err, "playback failed");
                index = (index + 1) % tracks.len();
                pending_offset = None;
            }
        }
    }
}
