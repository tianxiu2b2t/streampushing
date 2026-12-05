# streampushing

Rust + FFmpeg 的音频 / 视频 / 直播推流服务，内置常驻 Web 面板（无需前端构建）。

- 需求与设计基线：[ENTRY.md](ENTRY.md)
- 实现状态与恢复上下文：[AGENT.md](AGENT.md)
- 变更记录：[CHANGELOG.md](CHANGELOG.md)

## 当前能力（Phase 1）

- 本地目录 → 进程内 libav 解码 → MP3 → HTTP 广播，编码器跨曲目复用
- `/media/{id}/audio`：MP3/ICY 直推（BASS / VCMP / 浏览器通用）
  - BASS/VCMP 显示歌名：`?icy=1`（例：`/media/radio1/audio?icy=1&abr=128`）
  - `?q=low|balanced|high|ultra` 或 `?abr=96..320`：每连接独立音质变体
  - `?t=秒`：文件起始偏移；`?loop=1`：单曲循环
  - 每路最多 4 个变体，超出返回 429；未知/非法参数 400
- `/media/{id}/events`：SSE 推送当前曲目
- `/api/streams`：流、曲目列表与当前曲目
- `/`：常驻面板（流选择 / 音质 / 偏移 / 循环 / 播放控制 / 直链）
- 无听众自动暂停；慢客户端断开而不是丢帧

## 视频 / RTMP（Phase 3）

- 本地视频循环转 HLS：`[[videos]]`
  - 纯视频：`/media/{id}/video/index.m3u8`（无音频）
  - 音视频：`/media/{id}/mixed/index.m3u8`；没有视频源时 `mixed` 回落到音频流
- RTMP 接入：`[[ingests]]`，OBS 推 `rtmp://<host>:1935/live/<key>`，输出同样的 HLS
- 面板底部有 HLS 播放器（hls.js）
- 没有可播内容时音频输出静音，不会让 BASS/VCMP 断流

```toml
[[videos]]
id = "video1"
name = "Video 1"
file = "./media/video1/demo.mp4"
width = 1280
height = 720
fps = 30
bitrate_kbps = 2500
preset = "veryfast"

[[ingests]]
id = "live1"
name = "Live 1"
key = "secret"
port = 1935
```

## 外链音频

```toml
[[links]]
id = "link1"
name = "External"
url = "https://example.com/song.mp3"
proxy = "http://192.168.2.253:7890"   # 可选，缺省用 [proxy] 或环境变量
```

下载落到 `data/cache/links/<id>/`，完成后按普通流播放：`/media/<id>/audio`。

需要解析器（163/bilibili 之类）时：

```toml
[[links]]
id = "music163"
name = "网易云"
url = ""
resolver = "node"
script = "scripts/163.mjs"
args = ["--id", "123456"]
```

脚本可以把媒体写到 `OUTPUT` 指定的路径，也可以直接 print 一个 http(s)/file URL。
缓存总量由 `[cache] size_mb` 控制（默认 2048），超出后按最旧文件淘汰。

## 快速开始

```bash
mkdir -p media/radio1
cp your-music/*.mp3 media/radio1/

export CARGO_HOME=$PWD/.work/cargo-home   # 沙箱内 /root/.cargo 只读时
cargo run -p streampushing -- config.toml
```

打开 <http://localhost:8222/>，服务默认监听 `0.0.0.0:8222` 且同时监听 IPv6，局域网可直接访问。

启动日志会打印实际地址，例如：

```
INFO listening addr=0.0.0.0:8222
INFO listening addr=[::]:8222
INFO open from LAN url=http://192.168.2.9:8222/
```

> 从其他设备访问时用日志里的 `url`；不要用 `0.0.0.0` 当目标地址（那是监听地址，不是可路由地址）。