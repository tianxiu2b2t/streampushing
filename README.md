# streampushing

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，Vue 3 面板控制（Phase 1 进行中）。

- 需求与设计基线：[ENTRY.md](ENTRY.md)
- 实现状态与恢复上下文：[AGENT.md](AGENT.md)
- 变更记录：[CHANGELOG.md](CHANGELOG.md)

## 当前能力

- 本地目录 → 进程内 libav 解码 → MP3 128kbps/44.1kHz/立体声 → HTTP 广播
- `/media/{id}/audio`：MP3/ICY 直推（BASS / VCMP / 浏览器通用）
- `/media/{id}/events`：SSE 推送当前曲目
- `/api/streams`：流与曲目状态
- `/`：内置播放页（Vue 面板完成后替换）
- 无听众自动暂停；慢客户端断开而不是丢帧

## 快速开始

```bash
mkdir -p media/radio1
cp your-music/*.mp3 media/radio1/

export CARGO_HOME=$PWD/.work/cargo-home   # 沙箱内 /root/.cargo 只读时
cargo run -p streampushing -- config.toml
```

打开 <http://localhost:8222/>，或用播放器直接访问：

```bash
curl -N http://localhost:8222/media/radio1/audio -o radio.mp3
```

> 目录路径在 `config.toml` 的 `[[streams]]` 里配置；当前只支持默认音频档（128k/44.1k/立体声）。
