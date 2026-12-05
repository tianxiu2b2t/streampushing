# RECOVER-WORKSPACE — 恢复上下文

> 更新时间：2026-12-05 · 阶段：Phase 3 完成 + 管理面板 + 外链/缓存/数据库

## 1. 项目与环境

- 路径：`/develop/rust/streampushing`（git，origin = github.com/tianxiu2b2t/streampushing，分支 main）
- 技术栈：Rust 2024 + axum 0.8 + tokio + ffmpeg-next 9.1（FFmpeg 8.0.1 / libav 62）+ rusqlite。
- 系统依赖：ffmpeg、libav*-dev、clang/libclang 已安装（oma/apt）。
- **沙箱内 `/root/.cargo` 只读**，编译必须：
  ```bash
  export CARGO_HOME=$PWD/.work/cargo-home
  cargo build --workspace
  ```
- 运行：`./target/debug/streampushing config.toml`（当前由 DSH 后台任务常驻）。
- 面板：http://192.168.2.9:8222/ ；API 同端口；RTMP 1935。

## 2. 目录结构

```
crates/core     配置模型（Config/Stream/Video/Ingest/Link/Auth）
crates/media    libav 解码、aresample/aformat、libmp3lame、播放列表、Station 时钟
crates/server   axum 路由、Hub、worker、Station、video(HLS)、link(外链)、store(SQLite)、cache(LRU)、面板
data/           streampushing.db、cache/links、hls/{id}/video
media/          本地媒体（gitignored）
.work/          旧项目、VCMP、演示音频、cargo-home（gitignored）
```

## 3. 已实现功能

### 音频
- 目录扫描 → libav 解码 → 44.1k/stereo/s16p → libmp3lame → 广播；编码器跨曲目复用。
- `/media/{id}/audio`：MP3/ICY，`icy-name/icy-br`；`?icy=1` 插 StreamTitle；`?q/abr/t/loop/fmt`（t 在 Station 时钟下已不生效）。
- 每听众独立有界 mpsc（4096 包≈100s），慢客户端断开并打日志；无听众暂停；暂停/继续/切歌。
- **Station 时钟**：每路流一条时间轴，所有码率变体共享；切歌/重连保持同步。
- SSE `/media/{id}/events`；`/api/streams` 含当前曲目/进度/听众。

### 视频 / 直播
- `[[videos]]` 本地文件循环 → ffmpeg HLS（1080p30 6Mbps，2s 分段，6 片窗口），输出含音频（单路编码）。
- `/media/{id}/video/index.m3u8`；`/media/{id}/video` 302 到 index.m3u8；`/media/{id}/mixed` 兼容别名（无视频回落音频）。
- `[[ingests]]` RTMP：ffmpeg `-listen 1` → 同一 HLS；OBS 推 `rtmp://host:1935/live/<key>`。
- VideoHandle 带 stop 标志，删除时 kill ffmpeg 子进程。

### 外链 / 缓存
- `[[links]]`：curl 下载到 `data/cache/links/{id}/source.*`，完成后当普通流播放；支持 proxy。
- resolver=node：脚本可用 `OUTPUT` 写文件或 stdout 输出 URL。
- 2G LRU：每 60s 扫描 `data/cache`，按 mtime 淘汰，最近 10 分钟保护；外链被删后自动重下。
- SQLite `data/streampushing.db`：links 表，首次启动从 config 播种。

### 面板（单页，include_str! 内嵌）
- 五个页签：数据总览（纯统计）/ 音频推流（卡片+进度+听众+外链）/ 视频推流（文件）/ 直播（RTMP 多路）/ 文件管理（大小/路径/时间）。
- 操作：播放、暂停、继续、切歌、删除、添加流（目录或 URL）、添加视频、添加直播、删除外链。
- 写操作 Token：`[auth] enabled/token`，Bearer 或 ?token=；前端 localStorage。
- 10 秒自动刷新。

## 4. 主要 API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | /api/status | 缓存字节、流数、视频数 |
| GET | /api/streams | 流列表 + 当前曲目/进度/听众 |
| POST/DELETE | /api/streams | 运行期增删音频流（目录） |
| POST | /api/streams/{id}/control | start/stop/next |
| GET/POST/DELETE | /api/links | 外链 CRUD（运行期生效） |
| GET/POST | /api/videos | 视频列表/添加 |
| DELETE | /api/videos/{id} | 停止并删除视频/直播 |
| POST | /api/ingests | 添加 RTMP 接入 |
| GET | /api/files | 媒体/缓存文件列表 |
| GET | /api/videos | 含 kind=file/rtmp |
| GET | /media/{id}/audio, /video/{*path}, /mixed, /events | 媒体端点 |

## 5. 已知坑

- FFmpeg 8 上滤镜 sink 初始化后设 sample_fmts/sample_rates 无效 → 用 `aresample=...,aformat=...`。
- libmp3lame 只支持平面格式（s16p），从 `Codec::audio().formats()` 取。
- libmp3lame 固定帧长，尾部不足一帧必须丢；seek 越界要提前返回。
- ffmpeg 多输出时必须 `-map` 重复写，缺一个会把参数当输出文件。
- 停编码必须 kill 子进程（`try_wait` + `kill`），否则 ffmpeg 继续跑。
- 直播切源 = 删除旧 VideoHandle 再添加；HLS 目录会重建。
- 运行期加的音频流/视频**未落库**，重启回 `config.toml`；只有 links 在 SQLite。
- 面板文件管理暂用大小/时间，未算实时码率。

## 6. 最近提交

- `ed69b87` 五页签面板 + 进度/直播/文件管理
- `b1ad60a` 运行期增删音频流
- `6376066` 视频换源表单
- `bf38b88` 视频 stop/kill + 管理表格
- `9aaebce` 外链运行期热应用
- `5216de1` SQLite links + 面板

## 7. 下一步

1. streams/videos 落库（启动读库，重启保留运行期配置）。
2. 面板每流缓存统计、文件管理加码率（ffprobe 或 size/duration）。
3. 直播切流体验（一键切换多路、预览缩略图）。
4. 鉴权开启后的完整回归 + HTTPS/反代（webgateway）。
5. Phase 4：自有节点 RTMP 转发、VCMP 长测。

## 8. 常用命令

```bash
export CARGO_HOME=$PWD/.work/cargo-home
cargo run -p streampushing -- config.toml
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
ffprobe -v error -show_entries stream=codec_name,width,height -of default=nw=1 data/hls/video1/video/seg_000000.ts
curl -s localhost:8222/api/status
```
