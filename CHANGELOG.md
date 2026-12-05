# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 风格。

## [0.11.0] - 2026-12-05

### Changed

- 合并 video/mixed：只编码一路，/media/{id}/video 即视频+音频；/media/{id}/mixed 作为兼容别名重定向到 video。
- 去掉纯视频那一路，1080p 编码压力减半；没有视频时 mixed 仍回落音频。

## [0.10.0] - 2026-12-05

### Changed

- 视频输出拆成两路 HLS：/media/{id}/video 纯视频（-an），/media/{id}/mixed 视频+音频。
- /media/{id}/mixed 在没有视频源时 302 到 /media/{id}/audio，实现「mixed 优先视频(含音频)，否则音频」。
- 面板默认播放 mixed 列表。

## [0.9.0] - 2026-12-05

### Added

- 缓存 LRU：data/cache 超过 cache.size_mb 时按最旧 mtime 淘汰，60 秒巡检一次；
  最近 10 分钟写过的文件跳过，外链被淘汰后自动重新下载。
- Node 解析器：[[links]] resolver = "node" + script，脚本可用 OUTPUT 环境变量写文件，
  或直接输出 http(s)/file URL；宿主再决定下载还是直接用。
- /api/status 返回缓存字节数、流数量、视频数量；面板顶部显示缓存占用。

## [0.8.0] - 2026-12-05

### Added

- 外链音频：[[links]] 配置 url/proxy，curl 下载到 data/cache/links/<id>/，
  下载完成后作为普通音频流播放（/media/<id>/audio），支持全局代理与按链接代理。

## [0.7.1] - 2026-12-05

### Changed

- 视频源切换到本地 duvet-live.mp4（源 1080p60 HEVC → 输出 1080p30 H.264 6Mbps，2s 分段）。

## [0.7.0] - 2026-12-05

### Added

- 视频 HLS：[[videos]] 配置本地视频，ffmpeg 循环编码为 2s 分段 HLS，
  地址 /media/{id}/video/index.m3u8，分片同路径；面板内置 hls.js 播放器。
- RTMP 接入：[[ingests]] 配置端口/推流 key，OBS 推 rtmp://host:1935/live/<key>
 后自动转成同样的 HLS。
- 空流保活：没有可播内容时输出静音 MP3，BASS/VCMP 不会因长时间无数据断开。
- /api/videos 返回视频与 RTMP 流的播放列表地址。

## [0.6.0] - 2026-12-05

### Added

- 可选 ICY 元数据：?icy=1 时按 icy-metaint: 8192 插入 StreamTitle，BASS/VCMP 可显示歌名。
- 浏览器不解析 ICY，所以默认关闭，面板/普通播放器不受影响。

## [0.5.0] - 2026-12-05

### Changed

- 每路流引入共享 `Station` 电台时钟：所有音质变体（96/128/192/320）按同一时间轴播放，不再各自从 demo-1 开头。
- 重连/新听众加入当前直播位置（不再从上次暂停点续播），保证多设备同步。
- 目录热更新时保持“当前曲目 + 进度”连续，新歌排到当前曲目之后。

## [0.4.0] - 2026-12-05

### Added

- 媒体目录热更新（旧 streamradio 的 check_files_and_reload 对齐）：播放中每 2 秒扫描，增删文件无需重启。
- 面板「同步到直播」按钮：丢弃本地缓冲、重连直播头，与最新打开的设备对齐；并显示当前缓冲秒数。

### Fixed

- `?_=` 缓存破坏参数不再被当成非法参数拒绝。

## [0.3.3] - 2026-12-05

### Fixed

- 听众全部断开时不再跳到下一首：从原位置继续（暂停/继续式），避免“重新开始”。
- 每听众队列 256 → 4096 包（128k 下约 100 秒），标签页后台/短时卡顿不再直接把连接掐掉。
- 丢弃慢客户端时打日志（`dropped slow listeners`）。

### Added

- `/api/streams` 增加 `listeners` 字段。

## [0.3.2] - 2026-12-05

### Fixed

- 曲目事件改为每路流共享的 `EventBus`：任意质量变体在播，SSE 都能收到 track 事件。
- 事件里的 `stream` 字段改为对外流 id（不再是内部的 `id|bitrate|start|loop` key）。

## [0.3.1] - 2026-12-05

### Fixed

- 同时监听 IPv4 `0.0.0.0` 与 IPv6 `[::]`：hostname 解析到 IPv6 时也能访问。
- 启动日志打印局域网访问地址（`open from LAN url=...`）。
- 流目录不存在时自动创建，不再只报 `scan media dir failed`。

## [0.3.0] - 2026-12-05

### Added

- 每连接音频参数：`q`（low/balanced/high/ultra）、`abr`（32–320）、`t`（起始秒）、`loop`（单曲循环）、`fmt`（仅 mp3）。
- 质量变体按参数复用，每路流最多 4 个，超出 429；非法参数 400。
- 常驻面板升级：流选择、音质档位、起始偏移、循环、播放/停止、当前曲目（SSE）、直链复制。
- `t` 超过文件长度时安全结束，不再触发编码器短帧错误。

### Changed

- 服务端默认监听 `0.0.0.0:8222`，日志明示 all interfaces。
- 面板确定为内置单页常驻（不引入 Vue 构建）。

## [0.2.0] - 2026-12-05

### Added

- 进程内 libav 音频管线：任意格式 → `aresample`/`aformat` → libmp3lame 128kbps/44.1kHz/立体声。
- `/media/{id}/audio`：chunked MP3 直推，带 `icy-name`/`icy-br`/`x-accel-buffering: no` 头，兼容 BASS/VCMP。
- `/media/{id}/events`：SSE 推送当前曲目，新听众先收到快照。
- 每听众独立有界队列：慢客户端直接断开，绝不丢中间字节造成爆音。
- 无听众时自动暂停播放，不空转 CPU；断线后从下一首歌继续。
- `/api/streams` 返回流列表、曲目列表与当前曲目。
- 内置播放页 `/`；CI 增加 FFmpeg 开发库安装。

### Changed

- workspace 新增 `crates/media`（解码/重采样/编码/播放列表）。

## [0.1.0] - 2026-12-05

### Added

- Cargo workspace 骨架：`crates/core`（配置/模型）与 `crates/server`（axum 入口）。
- 配置加载（`config.toml`）、`/healthz`、`/readyz`、`/api/version`、优雅退出。
- CI：`cargo fmt` / `clippy -D warnings` / `test`。
- 需求基线 `ENTRY.md`、恢复上下文 `AGENT.md`、GPL-3.0 许可证。