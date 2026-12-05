# streampushing

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，Vue 3 面板控制。

- 需求与设计基线：[ENTRY.md](ENTRY.md)
- 实现状态与恢复上下文：[AGENT.md](AGENT.md)
- 变更记录：[CHANGELOG.md](CHANGELOG.md)

## 快速开始

```bash
cargo run -p streampushing
curl -s localhost:8222/healthz
```

> 当前为 Phase 0：仅有骨架与配置加载，推流能力在 Phase 1 接入。