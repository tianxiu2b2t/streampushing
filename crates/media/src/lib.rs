pub mod playlist;
pub mod transcode;

pub use playlist::{Track, scan, shuffle};
pub use transcode::{AudioProfile, Transcoder};

/// 读取媒体时长（毫秒），失败返回 0。
pub fn duration_ms(path: &std::path::Path) -> u64 {
    let Ok(input) = ffmpeg_next::format::input(path) else {
        return 0;
    };
    let duration = input.duration();
    if duration <= 0 {
        return 0;
    }
    (duration as u64) * 1000 / ffmpeg_next::ffi::AV_TIME_BASE as u64
}

/// 初始化 libav（进程内只调用一次）。
pub fn init() -> anyhow::Result<()> {
    ffmpeg_next::init()?;
    Ok(())
}
