# AGENT.md — 实现上下文（恢复工作用）

> 更新时间：2026-12-05 17:49 UTC · 阶段：Phase 0（骨架）

## 1. 项目是什么

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，Vue 3 面板控制。需求基线见 [ENTRY.md](ENTRY.md)；本文只记录**实现状态、目录、坑、下一步**。

## 2. 目录结构

```
.
├── Cargo.toml            # workspace
├── rust-toolchain.toml   # stable 1.100
├── config.toml           # 运行配置（提交）
├── crates/
│   ├── core/             # 配置与领域模型（后续放管线）
│   └── server/           # axum 二进制入口
├── .github/workflows/ci.yml
└── .agents/              # 每轮总结
```

## 3. 当前状态

- [x] git 仓库、workspace、CI、配置加载、`/healthz` `/readyz` `/api/version`
- [ ] Phase 1：本地音频 → MP3/ICY、面板、SSE
- [ ] Phase 2：外链 + 缓存 + 代理 + 解析器
- [ ] Phase 3：视频/混流 + HLS + RTMP 接收
- [ ] Phase 4：自有节点 RTMP、BASS/VCMP 实测、发布

## 4. 关键决策（详见 ENTRY）

- 路由 `/media/{id}/{kind}`，kind = audio | video | mixed；质量参数走 query
- 音频始终 MP3/ICY 直推；视频/混流直播走 HLS，文件走 progressive
- 进程内 libav 为主、CLI 兜底；FFmpeg 8.0.x
- 缓存全局 2 GiB LRU；SQLite 默认；鉴权可开关；单二进制 + 内嵌前端
- 许可 GPL-3.0-or-later

## 5. 环境事实（重要）

- 本机**没有 ffmpeg / libav dev / clang**，`ffmpeg-next` 暂时无法编译；Phase 1 前需安装 `ffmpeg` + `libav*-dev` + `clang/libclang-dev`。
- 默认 toolchain 是 nightly 1.101，stable 1.100 也在；项目用 `rust-toolchain.toml` 钉 stable。
- 23 核 / 可用内存约 3.8 GiB / 磁盘约 15 GiB：编译并行度别开满。
- crates.io 下载可用（API 需带 UA）；github 可访问。
- **沙箱内 `/root/.cargo` 只读**：直接 `cargo build` 会因写缓存失败报 `Read-only file system`。
  解决：把 registry 复制到仓库内并使用本地 `CARGO_HOME`：
  `cp -a /root/.cargo/registry .work/cargo-home/ && export CARGO_HOME=$PWD/.work/cargo-home`（`.work/` 已 gitignore）。
- 旧项目：`.work/repos/streamradio/streamradio`；VCMP：`.work/vcmp/04rel004`（均在 gitignore 内）。

## 6. 坑（来自旧项目）

- `broadcast` 丢包 → 慢客户端爆音；新实现用每客户端有界队列，跟不上就断开。
- 顺序播放的 index 未 clamp → 播放列表变短会 panic。
- `Content-Type: audio/mp3` 是错的，应为 `audio/mpeg`。
- 子进程 stderr 丢给 null，问题无法诊断。
- 流中途插入 ID3v2 会破坏 BASS 解析。

## 7. 下一步

1. 安装 FFmpeg 8 dev + clang（需一次批准）。
2. Phase 1 竖切：本地库扫描 → 解码/编码线程 → MP3 广播 → 帧对齐起播 → 面板 + SSE。
3. 生成 `docs/demo/` 爆音对比样例（整帧丢 / 任意字节丢）。

## 8. 常用命令

```bash
cargo run -p streampushing -- config.toml
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
