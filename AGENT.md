# AGENT.md — 实现上下文（恢复工作用）

> 更新时间：2026-12-05 18:22 UTC · 阶段：Phase 1 完成（音频竖切 + 常驻面板 + 质量参数）

## 1. 项目是什么

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，内置常驻 Web 面板。需求基线见 [ENTRY.md](ENTRY.md)；本文只记录**实现状态、目录、坑、下一步**。

## 2. 目录结构

```
.
├── Cargo.toml            # workspace
├── rust-toolchain.toml   # stable 1.100
├── config.toml           # 运行配置（提交，默认 0.0.0.0:8222）
├── crates/
│   ├── core/             # 配置与领域模型
│   ├── media/            # libav 解码/重采样/MP3 编码、播放列表、seek
│   └── server/           # axum：路由、Hub、worker、变体、常驻面板
├── docs/                 # 文档与演示说明
├── .github/workflows/ci.yml
└── .agents/              # 每轮总结
```

## 3. 当前状态

- [x] 目录扫描 → libav 解码 → `aresample/aformat` → libmp3lame → 广播
- [x] `/media/{id}/audio`：`q/abr/t/loop/fmt` 每连接变体（最多 4 个，超出 429；非法 400）
- [x] `/media/{id}/events`（每路流共享 EventBus，跨质量变体）、`/api/streams`、常驻面板 `/`
- [x] 无听众暂停并**从原位置续播**（不跳歌）；每听众 ~100s 缓冲；慢客户端断开并打日志；seek 越界安全结束
- [x] 共享 `Station` 时钟：所有音质变体同一曲目/进度；重连加入直播头
- [x] 媒体目录热更新（2s 扫描，保持当前进度）；面板「同步到直播」+ 缓冲显示
- [x] 默认监听 `0.0.0.0:8222`
- [x] 可选 ICY 元数据（`?icy=1`，StreamTitle；浏览器默认不开）
- [ ] SQLite 持久化（流、曲目、历史）
- [ ] BASS/VCMP 30 分钟实测
- [x] Phase 2 直接外链：curl 下载 → data/cache/links/<id> → 当普通流播放；全局/单链代理
- [x] Phase 2 缓存 LRU（2G，60s 巡检，10 分钟保护期，淘汰后自动重下）
- [x] Phase 2 Node 解析器（OUTPUT 写文件或输出 URL）
- [ ] 163/bilibili 具体适配脚本、外链直播转发
- [x] Phase 3 视频 HLS（[[videos]]，ffmpeg sidecar，2s 分段）
- [x] Phase 3 RTMP 接入（[[ingests]]，ffmpeg -listen 1 → HLS）
- [x] video（纯视频，-an）与 mixed（视频+音频）双路 HLS；mixed 无视频时回落音频
- [ ] 视频每连接参数、低延迟 HLS
- [ ] Phase 4：自有节点 RTMP、发布

## 4. 关键决策（详见 ENTRY）

- 路由 `/media/{id}/{kind}`，kind = audio | video | mixed；质量参数走 query
- 音频始终 MP3/ICY 直推；视频/混流直播走 HLS，文件走 progressive
- 面板是内置单页常驻（零构建），Vue 3 仅在确有复杂交互时再引入
- 进程内 libav 为主、CLI 兜底；FFmpeg 8.0.x
- 缓存全局 2 GiB LRU；SQLite 默认；鉴权可开关；单二进制
- 许可 GPL-3.0-or-later

## 5. 环境事实（重要）

- FFmpeg 8.0.1 + libav 62 + clang 21 已装好，`ffmpeg-next` 9.1 可编译。
- **沙箱内 `/root/.cargo` 只读**：`export CARGO_HOME=$PWD/.work/cargo-home`（已复制 registry，`.work/` 被 gitignore）。
- 项目用 `rust-toolchain.toml` 钉 stable 1.100。
- 23 核 / 可用内存约 3.8 GiB / 磁盘约 15 GiB：编译并行度别开满。
- 旧项目：`.work/repos/streamradio/streamradio`；VCMP：`.work/vcmp/04rel004`；爆音样例：`.work/demo`。

## 6. 坑（来自旧项目与本轮）

- `broadcast` 丢包 → 慢客户端爆音；新实现每听众独立有界 mpsc，满了直接断开。
- `Content-Type: audio/mp3` 错误，应为 `audio/mpeg`。
- 流中途插入 ID3v2 会破坏 BASS。
- **FFmpeg 8 上滤镜初始化后设置 `sample_fmts/sample_rates` 无效**，改用 `aresample=...,aformat=...`。
- libmp3lame 只支持平面格式（`s16p`），需从 `Codec::audio().formats()` 取。
- libmp3lame 固定帧长：尾部不足一帧必须丢弃，否则报 "frame_size not respected"。
- seek 超过文件长度时没有任何采样，必须提前返回，否则滤镜 flush 出短帧。

## 7. 下一步

1. ID3v2/ICY 元数据（曲目名），验证 BASS 显示。
2. SQLite：流、曲目、播放历史。
3. BASS/VCMP 30 分钟连续播放实测。
4. Phase 2 外链/缓存/代理。

## 8. 常用命令

```bash
export CARGO_HOME=$PWD/.work/cargo-home
cargo run -p streampushing -- config.toml
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
curl -N 'localhost:8222/media/radio1/audio?abr=192' -o /tmp/out.mp3
```