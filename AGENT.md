# AGENT.md — 实现上下文（恢复工作用）

> 更新时间：2026-12-05 18:15 UTC · 阶段：Phase 1（音频竖切已完成，面板未开始）

## 1. 项目是什么

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，Vue 3 面板控制。需求基线见 [ENTRY.md](ENTRY.md)；本文只记录**实现状态、目录、坑、下一步**。

## 2. 目录结构

```
.
├── Cargo.toml            # workspace
├── rust-toolchain.toml   # stable 1.100
├── config.toml           # 运行配置（提交）
├── crates/
│   ├── core/             # 配置与领域模型
│   ├── media/            # libav 解码/重采样/MP3 编码、播放列表
│   └── server/           # axum：路由、Hub、worker、内置播放页
├── docs/                 # 文档与演示说明
├── .github/workflows/ci.yml
└── .agents/              # 每轮总结
```

## 3. 当前状态

- [x] Phase 1 音频竖切：目录扫描 → libav 解码 → `aresample/aformat` → libmp3lame → 广播
- [x] `/media/{id}/audio`、`/media/{id}/events`、`/api/streams`、内置播放页 `/`
- [x] 无听众暂停；慢客户端断开；切歌复用编码器
- [ ] Phase 1 剩余：Vue 3 面板、质量 query 参数、ID3/ICY 曲目元数据、SQLite
- [ ] Phase 2：外链 + 缓存 + 代理 + 解析器（Rust，Node 回退）
- [ ] Phase 3：视频/混流 + HLS + RTMP 接收
- [ ] Phase 4：自有节点 RTMP、BASS/VCMP 实测、发布

## 4. 关键决策（详见 ENTRY）

- 路由 `/media/{id}/{kind}`，kind = audio | video | mixed；质量参数走 query
- 音频始终 MP3/ICY 直推；视频/混流直播走 HLS，文件走 progressive
- 进程内 libav 为主、CLI 兜底；FFmpeg 8.0.x
- 缓存全局 2 GiB LRU；SQLite 默认；鉴权可开关；单二进制 + 内嵌前端
- 许可 GPL-3.0-or-later

## 5. 环境事实（重要）

- FFmpeg 8.0.1 + libav 62 + clang 21 已装好，`ffmpeg-next` 9.1 可编译。
- **沙箱内 `/root/.cargo` 只读**：直接 `cargo build` 会报 `Read-only file system`。
  解决：`export CARGO_HOME=$PWD/.work/cargo-home`（registry 已复制，`.work/` 被 gitignore）。
- 默认 toolchain 是 nightly 1.101，stable 1.100 也在；项目用 `rust-toolchain.toml` 钉 stable。
- 23 核 / 可用内存约 3.8 GiB / 磁盘约 15 GiB：编译并行度别开满。
- 旧项目：`.work/repos/streamradio/streamradio`；VCMP：`.work/vcmp/04rel004`；爆音样例：`.work/demo`。

## 6. 坑（来自旧项目与本轮）

- `broadcast` 丢包 → 慢客户端爆音；新实现每听众独立有界 mpsc，满了直接断开。
- 顺序播放 index 未 clamp → 列表变短会 panic。
- `Content-Type: audio/mp3` 错误，应为 `audio/mpeg`。
- 子进程 stderr 丢 null，无法诊断。
- 流中途插入 ID3v2 会破坏 BASS。
- **滤镜 sink 的 `set_sample_format/set_sample_rate` 在 FFmpeg 8 上无效**（对象已初始化，会打印 option 警告），改用 `aresample=... ,aformat=...` 强制格式。
- libmp3lame 只支持平面格式（`s16p` 等），必须从 `Codec::audio().formats()` 取，不能硬编码 `S16`（packed）。

## 7. 下一步

1. Vue 3 面板（Vite + TS，风格对齐 webgateway）替换内置播放页。
2. query 参数：`q/abr/t/loop/fmt` 与每流变体复用。
3. ID3v2/ICY 元数据（曲目名）。
4. SQLite 持久化（流、曲目、历史）。
5. BASS/VCMP 30 分钟实测。

## 8. 常用命令

```bash
export CARGO_HOME=$PWD/.work/cargo-home
cargo run -p streampushing -- config.toml
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
curl -N localhost:8222/media/radio1/audio -o /tmp/out.mp3
```
