use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use sp_core::{IngestConfig, VideoConfig};
use tracing::{error, info, warn};

pub struct VideoHandle {
    pub id: String,
    pub name: String,
    /// data/hls/{id}
    pub dir: PathBuf,
}

impl VideoHandle {
    pub fn video_dir(&self) -> PathBuf {
        self.dir.join("video")
    }

    pub fn mixed_dir(&self) -> PathBuf {
        self.dir.join("mixed")
    }
}

/// 同时产出两路 HLS：video（无音频）与 mixed（视频+音频）。
pub fn spawn(config: &VideoConfig, data_dir: &Path) -> Arc<VideoHandle> {
    let dir = data_dir.join("hls").join(&config.id);
    let handle = prepare(&config.id, &config.name, dir);

    let cfg = config.clone();
    let target = handle.dir.clone();
    start_encoder(format!("video-{}", handle.id), move || {
        build_file_args(&cfg, &target, false)
    });

    let cfg = config.clone();
    let target = handle.dir.clone();
    start_encoder(format!("mixed-{}", handle.id), move || {
        build_file_args(&cfg, &target, true)
    });

    Arc::new(handle)
}

pub fn spawn_ingest(config: &IngestConfig, data_dir: &Path) -> Arc<VideoHandle> {
    let dir = data_dir.join("hls").join(&config.id);
    let handle = prepare(&config.id, &config.name, dir);

    let cfg = config.clone();
    let target = handle.dir.clone();
    start_encoder(format!("ingest-video-{}", handle.id), move || {
        build_ingest_args(&cfg, &target, false)
    });

    let cfg = config.clone();
    let target = handle.dir.clone();
    start_encoder(format!("ingest-mixed-{}", handle.id), move || {
        build_ingest_args(&cfg, &target, true)
    });

    Arc::new(handle)
}

fn prepare(id: &str, name: &str, dir: PathBuf) -> VideoHandle {
    for sub in ["video", "mixed"] {
        let target = dir.join(sub);
        if let Err(err) = std::fs::create_dir_all(&target) {
            error!(video = %id, %err, "create hls dir failed");
        }
    }

    let dir = dir.canonicalize().unwrap_or(dir);
    VideoHandle {
        id: id.to_owned(),
        name: name.to_owned(),
        dir,
    }
}

fn start_encoder<F>(name: String, args: F)
where
    F: Fn() -> Vec<String> + Send + 'static,
{
    std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            loop {
                let args = args();
                let status = Command::new("ffmpeg")
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();

                match status {
                    Ok(status) => warn!(code = status.code(), "hls encoder exited"),
                    Err(err) => error!(%err, "failed to spawn ffmpeg"),
                }

                std::thread::sleep(Duration::from_secs(1));
            }
        })
        .expect("failed to spawn video encoder");
}

fn build_file_args(config: &VideoConfig, base: &Path, with_audio: bool) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-stream_loop".into(),
        "-1".into(),
        "-re".into(),
        "-i".into(),
        config.file.display().to_string(),
        "-map".into(),
        "0:v:0".into(),
    ];

    if with_audio {
        args.push("-map".into());
        args.push("0:a:0?".into());
    }

    args.extend(encoder_args(
        config.width,
        config.height,
        config.fps,
        config.bitrate_kbps,
        &config.preset,
        &base.join(if with_audio { "mixed" } else { "video" }),
        with_audio,
    ));

    args
}

fn build_ingest_args(config: &IngestConfig, base: &Path, with_audio: bool) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-listen".into(),
        "1".into(),
        "-i".into(),
        format!("rtmp://0.0.0.0:{}/live/{}", config.port, config.key),
        "-map".into(),
        "0:v:0".into(),
    ];

    if with_audio {
        args.push("-map".into());
        args.push("0:a:0?".into());
    }

    args.extend(encoder_args(
        config.width,
        config.height,
        config.fps,
        config.bitrate_kbps,
        &config.preset,
        &base.join(if with_audio { "mixed" } else { "video" }),
        with_audio,
    ));

    args
}

fn encoder_args(
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    preset: &str,
    dir: &Path,
    with_audio: bool,
) -> Vec<String> {
    let scale = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
    );

    let fps = fps.max(1);
    let bitrate = bitrate_kbps.max(200);
    let maxrate = bitrate * 11 / 10;
    let bufsize = bitrate * 2;
    let gop = fps * 2;

    let mut args: Vec<String> = vec![
        "-vf".into(),
        scale,
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        preset.to_owned(),
        "-profile:v".into(),
        "main".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-b:v".into(),
        format!("{bitrate}k"),
        "-maxrate".into(),
        format!("{maxrate}k"),
        "-bufsize".into(),
        format!("{bufsize}k"),
        "-r".into(),
        fps.to_string(),
        "-g".into(),
        gop.to_string(),
        "-keyint_min".into(),
        gop.to_string(),
        "-sc_threshold".into(),
        "0".into(),
    ];

    if with_audio {
        args.extend([
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "128k".into(),
            "-ar".into(),
            "44100".into(),
            "-ac".into(),
            "2".into(),
        ]);
    } else {
        args.push("-an".into());
    }

    args.extend([
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        "2".into(),
        "-hls_list_size".into(),
        "6".into(),
        "-hls_flags".into(),
        "delete_segments+independent_segments+omit_endlist".into(),
        "-hls_segment_filename".into(),
        dir.join("seg_%06d.ts").display().to_string(),
        dir.join("index.m3u8").display().to_string(),
    ]);

    args
}
