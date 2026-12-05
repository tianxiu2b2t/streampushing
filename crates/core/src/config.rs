use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub server: ServerConfig,
    pub log: LogConfig,
    pub auth: AuthConfig,
    pub cache: CacheConfig,
    pub streams: Vec<StreamConfig>,
    pub videos: Vec<VideoConfig>,
    pub ingests: Vec<IngestConfig>,
    pub links: Vec<LinkConfig>,
    pub proxy: Option<String>,
}

impl Config {
    /// 缺失配置文件时返回默认配置；格式错误直接报错。
    pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn default_stream(&self) -> Option<&StreamConfig> {
        self.streams.first()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub bind: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:8222".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LogConfig {
    pub level: String,
    pub json: bool,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: "info".to_owned(),
            json: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct AuthConfig {
    pub enabled: bool,
    pub token: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CacheConfig {
    pub dir: PathBuf,
    pub size_mb: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from("./data/cache"),
            size_mb: 2048,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct StreamConfig {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub order: PlayOrder,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            id: "default".to_owned(),
            name: "Default".to_owned(),
            dir: PathBuf::from("./media"),
            order: PlayOrder::Seq,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    pub id: String,
    pub name: String,
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub preset: String,
}

impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            id: "video1".to_owned(),
            name: "Video 1".to_owned(),
            file: PathBuf::from("./media/video1/demo.mp4"),
            width: 1280,
            height: 720,
            fps: 30,
            bitrate_kbps: 2500,
            preset: "veryfast".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct IngestConfig {
    pub id: String,
    pub name: String,
    pub key: String,
    pub port: u16,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub preset: String,
}

impl Default for IngestConfig {
    fn default() -> Self {
        Self {
            id: "live1".to_owned(),
            name: "Live 1".to_owned(),
            key: "secret".to_owned(),
            port: 1935,
            width: 1280,
            height: 720,
            fps: 30,
            bitrate_kbps: 2500,
            preset: "veryfast".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LinkConfig {
    pub id: String,
    pub name: String,
    pub url: String,
    pub proxy: Option<String>,
    /// "direct"（默认，直接下载 url）或 "node"（先跑脚本拿 URL/文件）。
    pub resolver: String,
    pub script: Option<String>,
    pub args: Vec<String>,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            id: "link1".to_owned(),
            name: "Link 1".to_owned(),
            url: String::new(),
            proxy: None,
            resolver: "direct".to_owned(),
            script: None,
            args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PlayOrder {
    #[default]
    Seq,
    Random,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let c = Config::default();
        assert_eq!(c.server.bind, "0.0.0.0:8222");
        assert_eq!(c.cache.size_mb, 2048);
        assert!(!c.auth.enabled);
        assert!(c.streams.is_empty());
    }

    #[test]
    fn parses_streams() {
        let c: Config = toml::from_str(
            r#"
            [[streams]]
            id = "radio1"
            name = "Radio 1"
            dir = "./media/radio1"
            order = "random"
            "#,
        )
        .unwrap();
        assert_eq!(c.streams.len(), 1);
        assert_eq!(c.streams[0].id, "radio1");
        assert_eq!(c.streams[0].order, PlayOrder::Random);
    }

    #[test]
    fn missing_file_falls_back_to_defaults() {
        let c = Config::load("/nonexistent/streampushing.toml").unwrap();
        assert_eq!(c.streams.len(), 0);
    }
}
