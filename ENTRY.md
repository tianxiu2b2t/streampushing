# streampushing 项目说明（需求与设计基线）

> 状态：v0.2 · 本文档是需求与实现的**唯一基线**；实现进度与恢复上下文记在 `AGENT.md`。
> 标 ❓ 的是仍需一句话确认的点；其余均为已确认决策。

## 0. 已确认决策（速览）

| # | 事项 | 决策 |
|---|---|---|
| 1 | 输出路由 | `/media/{id}/{kind}`，kind ∈ {audio, video, mixed}；质量/行为参数走 query string |
| 2 | 延迟 | 文件推流首播 ≤ 2s；直播 2–6s（能低则低） |
| 3 | 输入 | 本地文件 / 外链（可缓存）/ 本机同时充当 RTMP 接收端 |
| 4 | FFmpeg | 以进程内 libav 绑定为主，CLI 兜底；发行版优先静态链接 |
| 5 | 缓存 | 全局 2 GiB，LRU，只缓存外链与预转码产物 |
| 6 | 外链解析 | Rust 内置优先；失败回退 Node sidecar（可返回 URL 或 bytes）；代理按源/脚本单独配置 |
| 7 | 数据库 | 默认 SQLite（单用户、单文件部署）；多用户/统计时切 PostgreSQL |
| 8 | 鉴权 | 可开关，默认开启轻量 Token；RTMP 使用 stream key |
| 9 | 并发 | 默认 8 路输出 / 每路 64 听众，配置可调 |
| 10 | 部署 | 单二进制 + 内嵌前端，经 webgateway 反代 |
| 11 | CI / 许可 | GitHub Actions 产出单文件 release；GPL-3.0-or-later（因链接 GPL FFmpeg/x264），分发随附源码 |
| 12 | BASS/VCMP | 已核对 `04rel004`（32 位）；输出 CBR MP3 128k/44.1k 立体声 + ICY 头 |
| 13 | RTMP 方向 | 只作为接收端（OBS 推入）；不做第三方平台转发，需要时仅推自有节点 |

## 1. 项目目标

1. 音频推流、视频推流、直播推流，统一由 Rust 后端控制。
2. Rust + FFmpeg（优先进程内 libav）控制媒体速度与质量，替代旧方案的 subprocess + 本地文件拼接。
3. 前端使用**内置单页面板**（随二进制发布、常驻 `/`）控制后端；需要复杂交互时再引入 Vue 3。
4. 支持三类输入：本地文件、外部链接（可缓存）、外部 RTMP 推入。
5. 音质/画质参数可在运行时调整并持久化。

## 2. 技术栈与部署形态

- **后端**：Rust 2024、axum 0.8、tokio、tracing、`ffmpeg-next` 9.x（FFmpeg 8.0.x）、SQLite（sqlx）默认 / PostgreSQL 可选。
- **前端**：内置单页（`crates/server/src/player.html`，`include_str!` 内嵌）——零构建、常驻、随二进制分发；Vue 3 + Vite 作为后续可选项（届时用 `rust-embed` 打包）。
- **单文件部署**：一个可执行文件 + 一个 `config.toml` + 数据目录（缓存 / SQLite / 日志）。systemd 或 Docker 均可；由 webgateway 反代对外。
- **平台**：Linux x86_64 优先（生产目标）；开发机同为 Linux。BASS/VCMP 客户端是 Windows 32 位，只影响「流格式验证」，不影响服务端平台。
- **构建前置**：FFmpeg 8 头文件 + `clang/libclang`（bindgen 需要），或启用 `--features static-ffmpeg` 由源码编译（本机已有 nasm/gcc）。Phase 1 前需要一次系统依赖安装批准。

### 2.1 为什么「内嵌」以及边界

- 采用进程内 libav 的真实收益：无缝切歌、动态改参数、混流、精确 seek、避免每条流反复 spawn。
- 不追求「把 FFmpeg 塞进进程」的教条：保留 `MediaBackend` trait 的 CLI 实现，用于罕见格式与崩溃隔离（坏输入不会带崩主进程）。
- 进程内编码必须跑在**独立 OS 线程**（libav 调用阻塞），绝不能占用 tokio worker。
- 版本锁定：固定 FFmpeg 8.0.x 与 `ffmpeg-next` 主版本；升级需专门验证。

## 3. 输入源

### 3.1 本地文件库
- 目录扫描 + 热更新（新增/删除/改名），格式白名单，元数据（标题/时长/封面可选）。
- 播放列表：顺序 / 随机（一轮内不重复）/ 单曲循环；切歌无缝（解码连续，不重建编码器）。
- 允许通过面板选择文件；禁止路径穿越，只允许配置目录内。

### 3.2 外部链接
- 直接 HTTP(S) 链接；支持 Range 续传、超时、重试、大小上限。
- 代理按「源 / 脚本」粒度可选配置，优先级：源级 > 全局 > 环境变量；也可以显式 `none` 直连。
- 解析器优先级：Rust 内置适配器 → Node sidecar（返回最终 URL 或直接返回 bytes）。
- Node 解析器是否走代理由**脚本自己决定**，宿主只透传配置：

```toml
[[sources]]
id = "music163"
resolver = "node"              # rust | node
script = "scripts/163.mjs"
proxy = "http://host:7890"     # 可选：具体 URL | "env" | "none"（缺省跟随全局）
args = ["--quality", "best"]
```

- Rust 内置适配器与直接下载同理，`proxy` 缺省跟随全局；脚本可通过 `--proxy` 参数拿到最终值。
- 下载完成落缓存，播放读缓存；直播类外链（HLS/流）不缓存、直接转发。
- 遵守目标站点条款，见第 12 节。

### 3.3 RTMP 接收（服务端当推流服务器）
- 监听 `1935`（可配），app 固定 `live`，推流地址 `rtmp://host:1935/live/{stream_key}`。
- stream key 校验，断流后自动清理会话；支持 OBS 常见编码（H.264 + AAC）。
- 后续可选 SRT / WHIP。

### 3.4 RTMP 输出（仅自有节点，可选）
- 本期不做 bilibili / YouTube 等第三方平台转发；如确有需要，只推送到自有节点（自建 RTMP 或本服务）。
- 目标 URL/key 加密存储，断线重连、码率上限、失败告警；默认关闭。

## 4. 输出与路由

| 端点 | 内容 | 协议 / 延迟 | 主要消费者 |
|---|---|---|---|
| `/media/{id}/audio` | MP3 CBR（默认 128k/44.1k/立体声） | `audio/mpeg` chunked + ICY，首播 ≤2s，稳态 ~0.5s | BASS/VCMP、网页 |
| `/media/{id}/video` | 视频：直播走 HLS，文件走 progressive MP4 | HLS 2–6s；文件 ≤2s | 浏览器 |
| `/media/{id}/mixed` | 音视频混合，规格同上 | 同上 | 浏览器 |
| `/media/{id}/events` | SSE：当前曲目、歌词、状态 | 即时 | 前端 |
| `/api/*` | 控制面 REST | — | 面板 |

- **音频端点永远是可直接播放的流**，不做 HLS，保证 BASS 兼容与最低延迟。
- VCMP/BASS 直接使用 `http://host/media/{id}/audio?token=...`（BASS 不方便带 Header，令牌走 query）。
- **视频/混流**：直播用 HLS（2s 分段，后续可上 LL-HLS）；文件播放用 progressive MP4（faststart），避免分段延迟。
- 反代友好：`X-Accel-Buffering: no`、`Cache-Control: no-cache`、无 `Content-Length`、立即 flush；HLS 分片可加短缓存。
- 多听众：一路编码、多路分发；每听众独立有界队列，**慢客户端断开而不是丢字节**；音频从帧边界起播并先发 ID3 头。

### 4.1 查询参数（质量 / 行为）

| 参数 | 含义 | 示例 |
|---|---|---|
| `q` | 预设档：`low` / `balanced` / `high` | `?q=high` |
| `abr` | 音频码率（kbps） | `?abr=192` |
| `vbr` / `w` / `h` / `fps` | 视频码率 / 宽 / 高 / 帧率 | `?vbr=4000&w=1920&h=1080&fps=60` |
| `preset` | 编码预设（x264 preset） | `?preset=veryfast` |
| `t` | 文件起始偏移（秒） | `?t=30` |
| `loop` | 文件循环（0/1） | `?loop=1` |
| `fmt` | 显式容器：`mp3` / `mp4` / `hls` | `?fmt=mp4` |
| `token` | 访问令牌（BASS/VCMP 无法带 Header 时用） | `?token=...` |

- 参数只影响**新连接**；已建立的连接保持原参数，避免中途重启编码造成爆音。
- 相同参数组合复用同一个编码变体；每路流最多 4 个变体（可配），超出返回 429。
- 未知参数返回 400；`q` 是预设名到具体参数的快捷映射，可在配置里覆盖。
- `{id}` 是配置中定义的流 ID，可另设别名（如 `default`）；`kind` 缺省为 `audio`。

## 5. 质量参数

| 类别 | 参数 | 默认 |
|---|---|---|
| 音频 | codec / bitrate / sample rate / channels | MP3 CBR 128k / 44100 / 2 |
| 视频 | codec / 分辨率 / 帧率 / 码率 / profile / preset / GOP | H.264 / 1280x720 / 30 / 2500k / main / veryfast / 2s（档位 Phase 3 前再定） |
| 混流 | 上述两组 | 同默认 |
| 通用 | 音量归一化、重采样策略、起始偏移、循环 | 关闭 / swr / 0 / 关闭 |

- 运行时可通过 API 修改，立即生效（音频参数变更在当前曲目结束后生效，避免爆音）。
- 连接级参数（4.1 节）只作用于该连接，不写回配置；要改流默认值请调用 `/api/streams/{id}`。
- 面板提供「低延迟 / 均衡 / 高画质」三档预设。

## 6. 缓存

- 全局上限 **2 GiB**，LRU 淘汰；配置可调。
- 只缓存：外链下载产物、预转码产物；直播输入与实时输出不落盘。
- 键 = 规范化 URL / 文件路径 + 参数指纹；内容 sha256 去重；原子写入（临时文件 + rename）。
- 支持 Range 读取与断点续传；TTL 默认 7 天；磁盘水位 ≥90% 停止拉取并告警。
- 启动时校验索引与文件一致性，清理孤儿文件。

## 7. 前端面板

- 技术：当前为内置单页（原生 JS + CSS，无构建步骤），常驻 `/`；深色主题，风格对齐 webgateway。Vue 3 面板待确有复杂交互需求时再引入。
- 页面：流选择、音质档位（96/128/192/320 kbps）、起始偏移、单曲循环、播放/停止、当前曲目（SSE）、直链复制。
- 后续：源管理（本地/外链/RTMP）、缓存管理、日志与指标、歌词显示。
- 播放器：`<audio>` 直连 `/media/audio`；视频用 hls.js（Safari 原生 HLS）。
- 鉴权：默认开启 Token（`Authorization: Bearer` 或登录 Cookie），可在配置中关闭；登录态可撤销。
- 网络代理：面板可设置 HTTP/SOCKS5 代理，用于外链下载与解析；按「源/脚本」粒度配置，缺省跟随全局，再缺省读环境变量。

## 8. 兼容：BASS / VCMP（04rel004）

**已核对的事实**（`.work/vcmp/04rel004`）：
- VCMP `04rel004` 客户端为 32 位 PE；自带 `bass.dll`（109KB，受保护，仅能确认导入 `BASS_*` API），客户端通过 BASS 播放网络流。
- 因此服务端职责只有一条：**输出 BASS 能稳定解码的 HTTP 音频流**，不涉及 dll 内部协议。

**输出约束**：
- CBR MP3 128kbps / 44.1kHz / 立体声；`Content-Type: audio/mpeg`。
- 访问 URL：`http://host/media/{id}/audio`，可带 `?token=` / `?abr=` / `?q=`；不得依赖自定义 Header。
- 流首部可带 ID3v2（短），**中途绝不插入 ID3v2**；元数据走 ICY（`icy-name`、`icy-genre`、`icy-br`，`icy-metaint` 可选，默认关闭）。
- 兼容 HTTP/1.0 与 1.1、chunked 与 `Connection: close`；不依赖 Range。
- 断线重连由客户端负责，服务端不得因单连接断开影响其他听众。

**验收**：VCMP 客户端连续播放 ≥30 分钟无断流、切歌无爆音、拔网线恢复后能重新连上。

## 9. 非功能指标

- **延迟**：文件推流首播 ≤2s；直播 2–6s；音频直推稳态 ≤1s。
- **CPU**：单路 128k 音频转码 ≤0.3 核；源参数匹配时走 stream copy ≈0；整机目标 <50%。
- **并发**：默认 8 路输出、每路 64 听众，超限拒绝并给出明确错误。
- **内存**：常驻 <256 MiB（不含 FFmpeg 编码缓冲）。
- **磁盘**：缓存 2 GiB 硬上限；日志按天轮转，保留 14 天。
- **可观测**：结构化日志（英文、UTC）、`/healthz`、`/readyz`、`/metrics`（Prometheus）。
- **健壮性**：编码线程崩溃隔离并自动重启；RTMP 断流自动清理；优雅退出（排空连接、保存状态）。

## 10. 安全

- 面板鉴权、CSRF 防护、登录限速；默认只监听内网，公网经 webgateway。
- RTMP stream key 随机生成、可轮换；错误 key 直接断开。
- SSRF 防护：外链解析禁止环回/私网/链路本地地址，限制重定向次数与响应大小，禁止 `file://`。
- 路径白名单：本地媒体库目录之外一律拒绝；文件名校验防穿越。
- 密钥管理：平台 key、cookie 存 `.secrets/`（gitignore）或环境变量，不进数据库明文。
- 资源限制：请求体上限、连接数上限、单 URL 大小上限、下载并发上限。

## 11. 工程约定

- `git` 提交规范：`feat(backend): add push video stream`、`fix(frontend): ...`、`chore(ci): ...`；每个可独立工作的改动一个提交，功能开发另开分支。
- `CHANGELOG.md`：每次改动记录（Keep a Changelog 格式）。
- `AGENT.md`：恢复上下文——当前阶段、目录结构、已实现/未实现、踩坑、下一步。
- `.agents/summary_<datetime>.md`：每轮工作的摘要。
- 代码质量：`cargo fmt`、`cargo clippy -D warnings`、`cargo test`；前端 `type-check` + lint。
- CI：GitHub Actions 跑 fmt/clippy/test/前端构建，tag 触发 release，产出单二进制 + sha256 + 校验说明；可选 Docker 镜像。
- 许可：**GPL-3.0-or-later**（链接 GPL 版 FFmpeg/x264，并对外分发）；分发时随附源码与本许可证。
- 忽略目录：`.work/`（旧项目与样本 21M）、`.lh/`、`.secrets/`、`target/`、缓存与日志。

## 12. 风险与法律

1. **版权与条款**：bilibili / music.163.com 解析仅在个人使用范围内，不内置账号/密钥，不对外提供公开解析服务，不绕过 DRM；相关适配器默认关闭，使用者自担责任。
2. **许可传染**：静态/动态链接 GPL 版 FFmpeg（含 x264）后整体受 GPL 约束；对外分发必须提供对应源码。若坚持 MIT/Apache，则需自建 LGPL-only FFmpeg（去掉 x264），成本更高。
3. **安全**：外链功能天然是 SSRF 入口，必须默认拒绝内网地址；面板暴露公网前必须开鉴权。
4. **资源**：单机 2G 缓存 + 8 路转码有上限；超出需排队或拒绝，不能拖垮整机。
5. **依赖**：FFmpeg 大版本升级会破坏绑定，必须锁定版本并在 CI 验证。

## 13. 分期计划

| 阶段 | 内容 | 验收 |
|---|---|---|
| Phase 0 | 仓库初始化、骨架、配置、日志、CI、CHANGELOG/AGENT 约定 | `cargo run` 起来，`/healthz` 200，CI 绿 |
| Phase 1 | 单路本地音频：文件库 → MP3/ICY → 网页播放 + 面板控制 + SSE 曲目 | 浏览器与 VCMP 均能连续播放，切歌无爆音 |
| Phase 2 | 外链输入 + 全局缓存 + 代理 + 解析器（Rust，Node 回退） | 外链可播、缓存命中、断网重试 |
| Phase 3 | 视频/混流 + HLS + RTMP 接收 | OBS 推流 → 浏览器 HLS 2–6s |
| Phase 4 | 自有节点 RTMP 转发（可选）、BASS/VCMP 30min 实测、歌词 SSE、压测与发布 | 30min 稳定、CI 出包 |

## 14. 待定事项（不阻塞）

1. 视频默认档位在 Phase 3 前再定，暂按 720p / 2500k 推进。
2. 内容侧合规按第 12 节执行：第三方平台解析默认关闭、仅个人使用、不内置密钥。

## 15. 变更记录

- v0.5（本轮）：面板确定为内置单页常驻（不引入 Vue 构建）；服务端默认监听 `0.0.0.0`；音频支持每连接 `q/abr/t/loop` 变体。
- v0.4：许可定为 GPL-3.0-or-later；视频档位推迟到 Phase 3 前；确认无阻塞项。
- v0.3：路由改为 `/media/{id}/{kind}` + query 参数；代理改为按源/脚本配置；RTMP 明确只收不发（仅自有节点可选）。
- v0.2（本轮）：按答复收敛路由/延迟/输入/缓存/数据库/鉴权/并发/部署/许可；补充 BASS/VCMP 核对结论、安全、非功能指标、分期计划与待确认项。
- v0.1：初稿（ENTRY.md 原始内容）。

## 附：可用资产

- 旧项目（仅供参考）：`.work/repos/streamradio/streamradio`（Rust + ffmpeg subprocess + SSE，574 行，含 6 个 m4a 样本）。
- VCMP 客户端：`.work/vcmp/04rel004`（bass.dll、vcmp-game.dll）。
- 参考 UI：https://github.com/TTBNetwork/webgateway（Rust axum + PostgreSQL + Vue 3）。
