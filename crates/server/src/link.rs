use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sp_core::LinkConfig;
use tracing::{error, info, warn};

/// 外链下载：curl 拉到 cache/links/{id}/ 下，下载完成后原子改名。
/// 媒体目录热更新会在 2 秒内发现新文件并开始播放。
pub fn spawn(link: &LinkConfig, dir: &Path, global_proxy: Option<&str>) {
    let link = link.clone();
    let dir = dir.to_path_buf();
    let proxy = link
        .proxy
        .clone()
        .or_else(|| global_proxy.map(str::to_owned));

    std::thread::Builder::new()
        .name(format!("link-{}", link.id))
        .spawn(move || download(link, dir, proxy))
        .expect("failed to spawn link downloader");
}

fn download(link: LinkConfig, dir: PathBuf, proxy: Option<String>) {
    let extension = extension_of(&link.url);
    let target = dir.join(format!("source.{extension}"));
    let part = dir.join(format!("source.{extension}.part"));

    loop {
        if target.exists() {
            info!(link = %link.id, file = %target.display(), "link media cached");
            return;
        }

        if let Some(proxy) = &proxy {
            info!(link = %link.id, proxy = %proxy, "downloading link via proxy");
        } else {
            info!(link = %link.id, "downloading link");
        }

        let mut command = Command::new("curl");
        command
            .args(["-fsSL", "--retry", "2", "--max-time", "900", "-o"])
            .arg(&part)
            .arg(&link.url);

        if let Some(proxy) = &proxy {
            command.arg("--proxy").arg(proxy);
        }

        match command.status() {
            Ok(status) if status.success() => {
                if let Err(err) = std::fs::rename(&part, &target) {
                    error!(link = %link.id, %err, "rename downloaded file failed");
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                }

                info!(link = %link.id, file = %target.display(), "link download finished");
                return;
            }
            Ok(status) => warn!(link = %link.id, code = status.code(), "curl failed"),
            Err(err) => error!(link = %link.id, %err, "failed to run curl"),
        }

        std::thread::sleep(Duration::from_secs(30));
    }
}

fn extension_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let ext = path
        .rsplit('.')
        .next()
        .filter(|ext| ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("mp3");

    ext.to_ascii_lowercase()
}
