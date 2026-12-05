# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 风格。

## [0.1.0] - 2026-12-05

### Added

- Cargo workspace 骨架：`crates/core`（配置/模型）与 `crates/server`（axum 入口）。
- 配置加载（`config.toml`）、`/healthz`、`/readyz`、`/api/version`、优雅退出。
- CI：`cargo fmt` / `clippy -D warnings` / `test`。
- 需求基线 `ENTRY.md`、恢复上下文 `AGENT.md`、GPL-3.0 许可证。