use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use sp_core::VideoConfig;
use tracing::{error, info, warn};

pub struct VideoHandle {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
}

/// 用 ffmpeg 把视频文件循环转成 HLS（2s 分段，保留 6 个分片）。
/// 进程退出后自动重启；文件缺失时等待。
pub fn spawn(config: &VideoConfig, data_dir: &Path) -> Arc<VideoHandle> {
    let dir = data_dir.join("hls").join(&config.id);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        error!(video = %config.id, %err, "create hls dir failed");
    }

    if let Ok(canonical) = dir.canonicalize() {
        return Arc::new(prepare(config, canonical));
    }

    Arc::new(prepare(config, dir))
}

fn prepare(config: &VideoConfig, dir: PathBuf) -> VideoHandle {
    let handle = VideoHandle {
        id: config.id.clone(),
        name: config.name.clone(),
        dir,
    };

    let cfg = config.clone();
    let target = handle.dir.clone();
    let id = handle.id.clone();

    std::thread::Builder::new()
        .name(format!("video-{id}"))
        .spawn(move || {
            loop {
                if !cfg.file.exists() {
                    warn!(video = %id, file = %cfg.file.display(), "video file missing");
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }

                let args = build_args(&cfg, &target, &Input::File);
                info!(video = %id, file = %cfg.file.display(), "starting hls encoder");

                let status = Command::new("ffmpeg")
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();

                match status {
                    Ok(status) => warn!(video = %id, code = status.code(), "hls encoder exited"),
                    Err(err) => error!(video = %id, %err, "failed to spawn ffmpeg"),
                }

                std::thread::sleep(Duration::from_secs(1));
            }
        })
        .expect("failed to spawn video worker");

    handle
}

/// RTMP 接入：ffmpeg 监听 rtmp://0.0.0.0:{port}/live/{key}，OBS 推上来后转 HLS。
pub fn spawn_ingest(config: &sp_core::IngestConfig, data_dir: &Path) -> Arc<VideoHandle> {
    let dir = data_dir.join("hls").join(&config.id);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        error!(ingest = %config.id, %err, "create hls dir failed");
    }

    let dir = dir.canonicalize().unwrap_or(dir);

    let handle = VideoHandle {
        id: config.id.clone(),
        name: config.name.clone(),
        dir: dir.clone(),
    };

    let cfg = config.clone();
    let id = handle.id.clone();
    let target = handle.dir.clone();

    std::thread::Builder::new()
        .name(format!("ingest-{id}"))
        .spawn(move || {
            loop {
                let args = build_ingest_args(&cfg, &target);
                info!(ingest = %id, port = cfg.port, "waiting for rtmp publisher");

                let status = Command::new("ffmpeg")
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();

                match status {
                    Ok(status) => warn!(ingest = %id, code = status.code(), "ingest ended"),
                    Err(err) => error!(ingest = %id, %err, "failed to spawn ffmpeg"),
                }

                std::thread::sleep(Duration::from_secs(1));
            }
        })
        .expect("failed to spawn ingest worker");

    Arc::new(handle)
}

enum Input {
    File,
}

fn build_args(config: &VideoConfig, dir: &Path, input: &Input) -> Vec<String> {
    let mut args = base_args(
        config.width,
        config.height,
        config.fps,
        config.bitrate_kbps,
        &config.preset,
        dir,
    );

    let mut head = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];

    match input {
        Input::File => {
            head.extend([
                "-stream_loop".into(),
                "-1".into(),
                "-re".into(),
                "-i".into(),
                config.file.display().to_string(),
            ]);
        }
    }

    head.extend([
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
    ]);
    head.append(&mut args);
    head
}

fn build_ingest_args(config: &sp_core::IngestConfig, dir: &Path) -> Vec<String> {
    let mut args = base_args(
        config.width,
        config.height,
        config.fps,
        config.bitrate_kbps,
        &config.preset,
        dir,
    );

    let mut head: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-listen".into(),
        "1".into(),
        "-i".into(),
        format!("rtmp://0.0.0.0:{}/live/{}", config.port, config.key),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
    ];

    head.append(&mut args);
    head
}

fn base_args(
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    preset: &str,
    dir: &Path,
) -> Vec<String> {
    let scale = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2",
    );

    let segment = dir.join("seg_%06d.ts");
    let playlist = dir.join("index.m3u8");
    let fps = fps.max(1);
    let bitrate = bitrate_kbps.max(200);
    let maxrate = bitrate * 11 / 10;
    let bufsize = bitrate * 2;
    let gop = fps * 2;

    vec![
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
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        "-ar".into(),
        "44100".into(),
        "-ac".into(),
        "2".into(),
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        "2".into(),
        "-hls_list_size".into(),
        "6".into(),
        "-hls_flags".into(),
        "delete_segments+independent_segments+omit_endlist".into(),
        "-hls_segment_filename".into(),
        segment.display().to_string(),
        playlist.display().to_string(),
    ]
}
