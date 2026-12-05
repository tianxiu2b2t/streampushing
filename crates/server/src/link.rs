use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use sp_core::LinkConfig;
use tracing::{error, info, warn};

/// 外链下载：先跑可选解析器拿到 URL/文件，再 curl 到 cache/links/{id}/。
/// 文件被缓存淘汰后会重新下载。
pub fn spawn(
    link: &LinkConfig,
    dir: &Path,
    global_proxy: Option<&str>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    let link = link.clone();
    let dir = dir.to_path_buf();
    let proxy = link
        .proxy
        .clone()
        .or_else(|| global_proxy.map(str::to_owned));

    std::thread::Builder::new()
        .name(format!("link-{}", link.id))
        .spawn(move || watch(link, dir, proxy, stop))
        .expect("failed to spawn link downloader");
}

fn watch(
    link: LinkConfig,
    dir: PathBuf,
    proxy: Option<String>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    let extension = extension_of(&link.url);
    let target = dir.join(format!("source.{extension}"));
    let part = dir.join(format!("source.{extension}.part"));

    loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }

        if target.exists() {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        }

        if let Err(err) = fetch(&link, &target, &part, proxy.as_deref()) {
            error!(link = %link.id, %err, "link fetch failed");
        }

        std::thread::sleep(Duration::from_secs(30));
    }
}

fn fetch(link: &LinkConfig, target: &Path, part: &Path, proxy: Option<&str>) -> anyhow::Result<()> {
    let mut url = link.url.clone();

    if link.resolver == "node" {
        if let Some(resolved) = resolve_node(link, part)? {
            url = resolved;
        } else if part.exists() {
            std::fs::rename(part, target)?;
            info!(link = %link.id, file = %target.display(), "resolver wrote media");
            return Ok(());
        }
    }

    if url.is_empty() {
        anyhow::bail!("empty url and no resolver output");
    }

    info!(link = %link.id, url = %url, "downloading link");
    let mut command = Command::new("curl");
    command
        .args(["-fsSL", "--retry", "2", "--max-time", "900", "-o"])
        .arg(part)
        .arg(&url);

    if let Some(proxy) = proxy {
        command.arg("--proxy").arg(proxy);
    }

    let status = command.status()?;
    if !status.success() {
        anyhow::bail!("curl exited with {:?}", status.code());
    }

    std::fs::rename(part, target)?;
    info!(link = %link.id, file = %target.display(), "link download finished");
    Ok(())
}

fn resolve_node(link: &LinkConfig, output: &Path) -> anyhow::Result<Option<String>> {
    let Some(script) = &link.script else {
        anyhow::bail!("resolver = node requires script");
    };

    let result = Command::new("node")
        .arg(script)
        .args(&link.args)
        .env("OUTPUT", output)
        .output()?;

    if !result.status.success() {
        anyhow::bail!(
            "node resolver failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }

    let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    if stdout.starts_with("http://")
        || stdout.starts_with("https://")
        || stdout.starts_with("file://")
    {
        Ok(Some(stdout))
    } else if output.exists() {
        Ok(None)
    } else {
        warn!(link = %link.id, stdout = %stdout, "resolver returned neither url nor file");
        Ok(None)
    }
}

fn extension_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let candidate = path.rsplit('.').next().unwrap_or("mp3");

    if !candidate.is_empty()
        && candidate.len() <= 5
        && candidate.chars().all(|c| c.is_ascii_alphanumeric())
    {
        candidate.to_ascii_lowercase()
    } else {
        "mp3".to_owned()
    }
}
