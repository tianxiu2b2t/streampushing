use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tracing::{info, warn};

pub fn usage(dir: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => total += usage(&path),
            Ok(_) => total += entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            Err(_) => {}
        }
    }

    total
}

/// 按最旧访问时间淘汰，直到总大小回到上限以内。
/// 最近 10 分钟写过的文件跳过，避免删正在下载/播放的东西。
pub fn prune(dir: &Path, limit_bytes: u64) -> u64 {
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    collect(dir, &mut files);

    let mut total: u64 = files.iter().map(|(_, size, _)| *size).sum();
    if total <= limit_bytes {
        return 0;
    }

    files.sort_by_key(|(_, _, time)| *time);
    let now = SystemTime::now();
    let mut removed = 0u64;

    for (path, size, modified) in files {
        if total <= limit_bytes {
            break;
        }

        if now.duration_since(modified).unwrap_or(Duration::ZERO) < Duration::from_secs(600) {
            continue;
        }

        match std::fs::remove_file(&path) {
            Ok(()) => {
                total -= size;
                removed += size;
                info!(file = %path.display(), size, "cache evicted");
            }
            Err(err) => warn!(file = %path.display(), %err, "cache eviction failed"),
        }
    }

    removed
}

fn collect(dir: &Path, out: &mut Vec<(PathBuf, u64, SystemTime)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };

        if meta.is_dir() {
            collect(&path, out);
        } else {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((path, meta.len(), modified));
        }
    }
}
