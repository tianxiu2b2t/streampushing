# 文档

- 需求与设计基线：[../ENTRY.md](../ENTRY.md)
- 实现状态 / 恢复上下文：[../AGENT.md](../AGENT.md)
- 变更记录：[../CHANGELOG.md](../CHANGELOG.md)

## 爆音对比样例

`.work/demo/`（gitignored，含版权音频片段，不外发）：

| 文件 | 说明 |
|---|---|
| `01_original.mp3` | 原始 15s 片段 |
| `02_broken_bytes.mp3` | 在帧中间丢掉 1200 字节（模拟 broadcast lag 丢任意字节） |
| `02_heard_bytes.mp3` | 上述损坏流被解码后的实际听感 |
| `03_broken_frames.mp3` | 丢掉 40 个完整帧（约 1.04s） |
| `03_heard_frames.mp3` | 整帧丢失后的实际听感（空洞/卡顿） |

生成方式：用 ffmpeg 转 128k CBR 后按 MP3 帧结构解析，丢弃指定区间，再用 ffmpeg 解码还原听感。
