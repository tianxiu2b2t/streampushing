pub mod config;

pub use config::{Config, PlayOrder, StreamConfig};

pub const APP_NAME: &str = "streampushing";

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
