pub mod config;

pub use config::{
    AuthConfig, Config, IngestConfig, LinkConfig, PlayOrder, StreamConfig, VideoConfig,
};

pub const APP_NAME: &str = "streampushing";

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
