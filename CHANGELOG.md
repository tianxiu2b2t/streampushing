# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 风格。

## [0.2.0] - 2026-12-05

### Added

- 进程内 libav 音频管线：任意格式 → `aresample`/`aformat` → libmp3lame 128kbps/44.1kHz/立体声。
- `/media/{id}/audio`：chunked MP3 直推，带 `icy-name`/`icy-br`/`x-accel-buffering: no` 头，兼容 BASS/VCMP。
- `/media/{id}/events`：SSE 推送当前曲目，新听众先收到快照。
- 每听众独立有界队列：慢客户端直接断开，绝不丢中间字节造成爆音。
- 无听众时自动暂停播放，不空转 CPU；断线后从下一首歌继续。
- `/api/streams` 返回流列表、曲目列表与当前曲目。
- 内置简易播放页 `/`；CI 增加 FFmpeg 开发库安装。

### Changed

- workspace 新增 `crates/media`（解码/重采样/编码/播放列表）。

## [0.1.0] - 2026-12-05

### Added

- Cargo workspace 骨架：`crates/core`（配置/模型）与 `crates/server`（axum 入口）。
- 配置加载（`config.toml`）、`/healthz`、`/readyz`、`/api/version`、优雅退出。
- CI：`cargo fmt` / `clippy -D warnings` / `test`。
- 需求基线 `ENTRY.md`、恢复上下文 `AGENT.md`、GPL-3.0 许可证。
