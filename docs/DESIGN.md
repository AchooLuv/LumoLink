# 流光 LumoLink · 设计方案（v0.2 · 已对齐，前端栈待确认）

> 面向 Windows 10/11 的本地图片 / 视频库与局域网 WebDAV 共享工具。
> 技术底座：Rust + Tauri 2 + Vue 3（WebView2）。
> 设计原则：**不做过度防御编程**；性能是一等公民；UI 简约、酷炫、动效丝滑。

---

## 1. 产品定位

一个「打开就能看」的本地媒体库：把散落在多个文件夹里的照片和视频合并成一个流畅的网格，点开有信息、有滤镜、有取色器、有播放器；打开共享后，手机 / 平板 / 电视 / 其它电脑可以通过 WebDAV 直接访问这些文件夹。

不做的事（v1 明确边界）：不做云同步、不做相册/AI 分类、不做图片编辑（裁剪/修复）、不做多存储聚合网关（WebDAV 只暴露本地文件夹）、不做 HTTPS。

---

## 2. 技术选型

| 层 | 选择 | 理由 |
|---|---|---|
| 语言 | Rust（stable） | 已定 |
| 应用框架 | **Tauri 2** | Rust 后端 + WebView2 前端；安装包小、内存低、Windows 原生集成好 |
| 前端 | **Vue 3 + TypeScript + Vite** | 动效与交互表现力最强（CSS / WAAPI / FLIP / Canvas / WebGL），虚拟列表生态成熟；与既往项目技术栈一致 |
| 状态 | Pinia + 组合式 API | 轻量够用 |
| 异步运行时 | tokio | HTTP 服务、FFmpeg 子进程、并发 IO |
| HTTP 服务 | axum / hyper | 一套代码同时承载「本地媒体服务」与「WebDAV」 |
| 数据库 | SQLite（rusqlite，bundled，WAL） | 十万级条目的排序 / 过滤 / 增量重扫；零外部依赖 |
| 图片解码 | `image` + `zune-jpeg` + `fast_image_resize` | 纯 Rust，SIMD 缩放 |
| RAW | `rawler`（优先读内嵌 JPEG 预览） | 覆盖 NEF / NRW / CR2 / CR3 / ARW / RAF / DNG / ORF |
| EXIF | `kamadak-exif` | 纯 Rust，支持 JPEG / TIFF 及 TIFF 结构的 RAW |
| 视频 | **FFmpeg / ffprobe（内置精简构建）** | 随安装包分发，开箱即用；独立进程调用，LGPL 合规 |
| 云创目录 | reqwest + serde | 参考 NikonLink 的接口与缓存策略 |
| 字幕 | Rust 侧转 WebVTT（`encoding_rs` 处理 GBK） | 前端 `<track>` 原生渲染，零额外依赖 |
| 其它 | `walkdir`、`qrcode`、`argon2`、`tracing`、`anyhow/thiserror` | |

### 为什么不是纯 Rust GUI

| 方案 | 能做什么 | 卡在哪 |
|---|---|---|
| egui | 纯 Rust、即时模式、上手快、适合工具面板 | 无保留式布局与动画系统：过渡、阴影、毛玻璃、渐变描边都要手搓，观感偏「工具」；无视频 / 音频 / 字幕能力，播放器、A/V 同步、字幕渲染全部自建；十万级虚拟瀑布流也要自己写 |
| iced | Elm 架构，有动画 API 与 canvas，比 egui 更「应用框架」 | CSS 级视觉（backdrop blur、多层描边）仍缺；视频、字幕、虚拟网格同样自建；生态与组件少，编译慢 |
| Slint | 声明式 DSL，适合嵌入式与工具类界面 | 视觉效果与动画能力有限；视频集成与复杂列表成本高 |
| GPUI / Dioxus(Blitz) / Makepad / Freya | 新一代 Rust UI，方向很好 | GPUI 的 Windows 支持未成熟；其余仍处早期，缺视频 / 字幕 / 成熟控件，不适合作为交付底座 |
| Win32 / WinUI（windows-rs） | 能力上限最高、最原生 | DirectComposition 动画、Media Foundation 播放、虚拟列表、文字排版全部手写，单人成本不可接受 |
| **Tauri 2 + WebView2** | Chromium 提供合成器动画、`backdrop-filter`、View Transitions、`<video>` 硬解 + WebVTT、Canvas / WebGL、成熟虚拟滚动 | WebView2 运行时依赖（Win11 自带，Win10 由 Edge 维护）；多一个 Chromium 进程的基线内存（约 100–200MB）；前后端两门语言，需要克制 CSS 避免掉帧 |

**结论**：Rust 仍然承担所有重活——扫描、索引、解码、缩略图、滤镜、转码、字幕转换、WebDAV；WebView2 只负责「画像素」，这正是它最擅长的事。纯 Rust GUI 要做到同等「丝滑」，补的工程量远大于 WebView2 的上述代价。若坚持 100% Rust，最现实的是 iced（或 egui），需接受动效、播放器、字幕的体验降级与更长工期。

### 其它已定细节

- **FFmpeg 内置**：随安装包内置 LGPL 共享构建（BtbN `ffmpeg-master-latest-win64-lgpl-shared` 的 `bin/`，约 157MB，位于 `src-tauri/bin/` 并由 `bundle.resources` 入包）：H.264 / HEVC / 10bit / AV1 / VP9 等解码，H.264 编码使用 **OpenH264**（BSD，LGPL 构建内置，不引入 GPL 的 libx264）+ AAC，mp4 / mkv / webm / mov / avi / ts 解封装与 mp4 封装，scale / setpts / atempo 等滤镜。`ffmpeg.exe + ffprobe.exe` 独立进程调用，不链接进主程序；随包附 FFmpeg LICENSE。
- **WebView2 依赖**：Win11 自带；Win10 由 Edge 自动维护，安装包做静默引导安装即可。
- **工具链现状**：实际使用 `x86_64-pc-windows-gnu`（rustc 1.100 + WinLibs MinGW-w64）完成构建与 NSIS 打包；WebView2 在本机 GNU 构建下需附加 `--no-sandbox` 启动参数（已写入 `tauri.conf.json`）。

---

## 3. 总体架构

```
┌────────────────────────────── Tauri 窗口 ──────────────────────────────┐
│  WebView2 前端 (Vue 3 + TS)                                             │
│  ├─ 图片页 / 图片详情(信息·取色·滤镜)                                   │
│  ├─ 视频页 / 播放器(列表·信息·倍速·字幕)                                │
│  ├─ 共享页(WebDAV)  ├─ 设置页  └─ 设计系统(tokens / 动效 / 虚拟网格)     │
│         │ invoke(命令)                  │ http://127.0.0.1:{port}/m/…    │
└─────────┼───────────────────────────────┼───────────────────────────────┘
          ▼                               ▼
┌──────────────────────────── src-tauri（壳）────────────────────────────┐
│ 命令 / 事件 / 窗口(无边框) / 托盘 / 单实例 / 文件对话框 / 全局快捷键       │
└─────────┬───────────────────────────────────────────────────────────────┘
          ▼
┌──────────────────────── crates/lumo-core（内核，可单测）─────────────────┐
│ catalog  根目录校验 · 扫描(流式/可取消) · SQLite 索引 · 查询分页           │
│ media    图片探测/EXIF · 缩略图 · 代理图 · 滤镜渲染(CPU) · 导出            │
│ video    ffprobe 探测 · 封面 · 悬停片段 · 直通判定 · 实时转码流 · 字幕     │
│ recipe   尼康云创目录抓取/缓存 · 配方解析 · LUT/色调/锐化                 │
│ server   本地媒体 HTTP(缩略图/代理/渲染/播放/转码/字幕) + WebDAV          │
│ store    设置 · 账号 · 缓存目录与容量管理                                 │
└──────────────────────────────────────────────────────────────────────────┘
```

### 3.1 为什么内嵌一个本地 HTTP 服务

`<img>` / `<video>` 的 `src` 需要 URL，而大图、视频拖动进度、实时转码流都要求 **Range / 流式响应**。与其和 Tauri 自定义协议较劲，不如在 `127.0.0.1` 随机端口起一个 axum 服务，用一次性 token 作为路径前缀（`/m/{token}/…`），同时：

- 浏览器自身完成图片懒加载、并发控制与请求取消，前端不需要维护缩略图请求队列；
- 视频直通播放、拖动、转码流天然支持 Range / chunked；
- CORS 允许 canvas 读取像素（取色放大镜直接在前端画）；
- WebDAV 开启时，复用同一套路由与流式文件逻辑，另起 `0.0.0.0:{port}` 监听。

### 3.2 目录结构

```
LumoLink/
├─ Cargo.toml                 # workspace
├─ crates/lumo-core/          # 领域内核（无 UI 依赖）
│  ├─ catalog/  media/  video/  recipe/  server/  store/
├─ src-tauri/                 # Tauri 壳（命令、事件、窗口、打包配置）
│  └─ bin/                    # 内置 ffmpeg.exe / ffprobe.exe（精简构建）
├─ src/                       # 前端
│  ├─ design/                 # tokens、动效工具、基础组件
│  ├─ pages/                  # 图片 / 视频 / 共享 / 设置
│  ├─ components/             # 虚拟网格、查看器、播放器、滤镜面板、取色器…
│  └─ api/                    # invoke 与 HTTP 封装
├─ docs/DESIGN.md
└─ README.md
```

---

## 4. 数据与存储

### 4.1 SQLite（`%LOCALAPPDATA%\LumoLink\lumo.db`，WAL）

```sql
-- 图片库、视频库各自一份根目录列表
roots(id, scope, path, name, color, max_depth, created_at)
-- scope: image | video；UNIQUE(scope, path)

items(
  id, root_id, rel_path, kind,            -- kind: image | video（与 root.scope 一致）
  size, mtime_ms,
  width, height,                          -- 扫描时即得（图片读文件头；视频探测后回填）
  taken_at,                               -- EXIF 拍摄时间 / 视频 creation_time，可空
  duration_ms, v_codec, a_codec,          -- 视频
  probe_state,                            -- 0 未探测 / 1 已探测
  thumb_key,                              -- 缓存键：hash(path,size,mtime)
  UNIQUE(root_id, rel_path)
)
-- 索引：items(kind, mtime_ms)、items(root_id, kind, mtime_ms)、items(kind, taken_at)

accounts(id, username UNIQUE, password_hash, can_write, enabled, created_at)
settings(key, value)
```

- 全库条目不常驻前端：前端按 `offset/limit` 分页拉取，配合虚拟网格，十万条目也只是 SQL 查询。
- 文件名搜索用 `LIKE '%kw%'`（SQLite 单表 10 万行约 10–30ms）；不做 FTS。
- 重扫 = 与库内 `(rel_path, size, mtime_ms)` 比对：未变跳过，新增插入，消失删除；批量事务写入。

### 4.2 缓存（`%LOCALAPPDATA%\LumoLink\cache`）

```
thumbs/{key}_{size}.jpg      # 网格缩略图 360px、详情代理 2560px（按需生成）
video/thumbs/{key}.jpg       # 视频封面
video/previews/{key}.mp4     # 悬停预览片段（480p，4s，无音轨）
recipe/catalog.json  covers/ # 云创目录与封面
```

统一 LRU 容量上限（默认 2 GB，设置可调 / 可清空）；缓存键包含 `size + mtime`，源文件变了自然失效。

---

## 5. 文件夹与扫描

### 5.1 规则

- **图片库、视频库各自维护一份文件夹列表（分开配置）**：图片页只扫、只展示图片；视频页只扫、只展示视频。同一文件夹可以同时加入两边，互不影响；两边的重叠校验也互不干扰。
- **禁止重叠**：同一列表内，新增目录若位于已有根目录内部、或已包含已有根目录，直接拒绝并说明原因；重复路径拒绝。
- **递归深度**：默认 5 层子目录（根目录下的文件为第 0 层），可在设置中调整 1–10；每个根目录可单独覆盖。
- 默认跳过隐藏 / 系统属性文件、`$RECYCLE.BIN`、`System Volume Information`、`.git`、`node_modules`；不跟随符号链接 / 联接点（防循环）。
- 媒体类型按扩展名白名单：
  - 图片：jpg jpeg png webp gif bmp tif tiff avif + RAW（nef nrw cr2 cr3 arw raf dng orf rw2）；HEIC 后置
  - 视频：mp4 mov m4v mkv avi webm wmv flv mts m2ts ts 3gp mpg mpeg
- 首次添加 / 手动刷新 / 启动时增量重扫。不启用实时文件监听（十万级目录的 watcher 成本高、收益低）。

### 5.2 扫描性能

- 每个根目录一个阻塞线程 `walkdir`（`max_depth`、`follow_links(false)`），不占 tokio 运行时。
- **流式**：每 150ms 或每 500 条批量发事件给前端 + 批量写库；首批结果目标 < 0.5s 出现，UI 立即可用。
- 图片在扫描时只多读一次文件头：`imagesize` 取宽高（微秒级），`kamadak-exif` 取拍摄时间（约 0.1–1ms）；视频只记 stat，宽高 / 时长 / 编码交给后台低优先级 ffprobe 队列补齐（`probe_state` 回填后事件通知局部刷新卡片比例与时长角标）。
- 可取消：切换目录 / 删除根目录时置取消标记，批次边界检查后退出。

---

## 6. 缩略图 / 代理图 / 取色

- **全部按需生成，从不预先批量生成**。浏览器请求 `/m/{token}/thumb/{id}`：
  1. 命中磁盘缓存 → 直接返回文件；
  2. 未命中 → single-flight（同一 key 只生成一次）+ 全局信号量限并发（默认 `min(核数, 6)`）→ 解码 → 按 EXIF 方向摆正 → `fast_image_resize` 缩放 → JPEG 编码（q82）→ 写缓存 → 返回。
- 图片缩略图：解码用 `zune-jpeg`（JPEG）/ `image`（其余）；RAW 优先取内嵌 JPEG；损坏文件返回占位图并记 `thumb_key = broken`，不反复重试。
- 详情代理图 `/proxy/{id}`：最长边 2560px（小于此值直接返回原图缓存副本），内存 + 磁盘各一层，切换相邻图时预加载。
- **取色器**：详情页的取色放大镜在前端用 Canvas 完成——图片带 CORS 头加载，鼠标悬停绘制 11×11 像素放大镜，点击取当前所见画面（含滤镜结果）的像素，换算 HEX / RGB / HSL，点击即复制。所见即所得，无需额外 IPC；Rust 侧不参与。
- 滤镜导出与预览用同一张代理图 / 原图，见 §8。

---

## 7. 图片详情

- 布局：全屏浮层；背景是当前图的模糊放大 + 深色遮罩；中间图片；左右切换按钮 + 键盘 ←/→ + 滚轮翻页（节流）；底部居中显示 `序号 / 总数` 与文件名。
- 右侧滑出面板，两个页签：
  - **信息**：文件名、路径、根目录、格式、尺寸、文件大小、拍摄时间；相机、镜头、焦距、光圈、快门、ISO、曝光补偿、色彩空间；GPS（有则显示经纬度，可复制）。
  - **滤镜**：云创配方网格（封面 + 名称 + 作者），搜索、收藏置顶、点击即时套用；强度滑杆（0–100%，与原图混合）；「按住看原图」对比按钮；「另存为 JPEG」（默认不覆盖原图，可切换）。
- 相邻图预加载代理图；切换动画 220ms 滑入 + 淡入；有滤镜时切换后自动重新渲染。
- 取色器入口在底部工具条，开启后鼠标变为吸管 + 跟随放大镜。

---

## 8. 尼康云创滤镜（复刻 NikonLink）

### 8.1 数据来源（非官方接口，参考 NikonLink）

- 目录列表：`POST https://api.user.cwp.imagingcloud.nikon.com.cn/bff/recipe/release`，body `{ownerUserId:"nikon", bookId:"01HXDNNTHY1AZ6RVMMXSXY3BTK", sortType:0, lang_code:"zhCn", country:"CN"}`；字段 `id / name / picture_controll_name / public_date / img.url`。
- 配方参数：`GET https://api.user.ir.imagingcloud.nikon.com.cn/publicrecipe/{id}/?sortType=0&isPagenation=false` → `pictureControl` 对象（`saturation / contrast / highlight / shadow / whiteLevel / blackLevel / brightness / clarity / sharpening / middleRangeSharp / hue / baseName` 等；`"-"` 与 `gamma` 视为不调整）。
- 封面图按 id 缓存到本地。目录 24h 后台刷新一次，手动可刷新；**接口失败时用本地缓存**，无缓存则空状态 + 重试，不影响其它功能。

### 8.2 渲染算法（与 NikonLink 的 `RecipeFilter` 保持一致）

1. 饱和度 + 色相旋转（色彩矩阵）。
2. 每通道一条 256 级色调 LUT：阴影 / 高光 / 黑位 / 白位 / 亮度用 smoothstep 遮罩叠加，再做对比度与中间调对比（clarity、middleRangeSharp）；`baseName` 含 `MORNING` 时加暖（R×1.045、B×0.955、lift +0.012）。
3. 锐化：3×3 均值反锐化掩模（sharpening、clarity、middleRangeSharp 加权）。

### 8.3 实现与性能

- **只在 Rust 侧实现一份**（`rayon` 并行 + 查表），预览与导出完全一致，不存在前后端两套算法漂移。
- 预览走 `/render/{id}?recipe=…&strength=…&v=…`：≤1600px 代理图，单次约 15–30ms（含 JPEG 编码），点击切换与滑杆节流后依然跟手；内存缓存最近若干张渲染结果。
- 导出：原图全分辨率渲染（45MP 约 0.3–0.8s，后台线程），JPEG q92，保留原 EXIF；默认「另存为」，不覆盖原图。
- 这是对官方配方的**近似模拟**（Nikon 未公开真实 3D LUT），观感与 NikonLink 一致。

---

## 9. 视频

### 9.1 网格

- 16:9 卡片；封面 `/thumb/{id}` 由 FFmpeg 取关键帧（`-ss min(1s, 10%) -frames:v 1 -vf scale=480:-2`），缓存；探测完成前用 16:9 占位 + 骨架微光。
- 卡片角标：时长（右下）、根目录名（左下，与图片一致）；鼠标悬停 250ms 后淡入预览。

### 9.2 悬停预览（混合策略）

- 编码为 H.264 / VP9 / AV1 + 常见音频且容器为 mp4 / mov / webm → **直接播放原片**（`<video muted loop>` 指向 `/media/{id}`，Range 流式，零额外开销）。
- 其它（HEVC、10bit、ProRes、MKV 内非常规编码等）→ 请求 `/preview/{id}`：首次触发 FFmpeg 生成 480p、4s、无音轨的 H.264 片段（从 10% 处开始），写缓存后返回；生成期间卡片显示细进度微光，第二次悬停即时播放。
- 鼠标移出立即暂停并淡出；同时只允许一个悬停预览在播。

### 9.3 播放器

- 点击封面 → 播放视图（从卡片 FLIP 展开）：左侧大画面，右侧列表（当前库 / 当前根目录的全部视频，虚拟滚动，当前项高亮并自动滚动可见），右上角可展开「信息」面板（编码、分辨率、帧率、码率、时长、大小、路径）。
- 自定义控制条（自动隐藏）：播放 / 暂停、时间轴、时间、音量、**倍速**、**字幕**、全屏、上一个 / 下一个；键盘：空格、←/→ 5s、↑/↓ 音量、Esc 退出。
- **直通播放**：H.264 8bit MP4 / WebM（VP9/AV1）→ `/media/{id}` 支持 Range，原生 `<video>` 拖动。
- **实时转码**：其余编码 → `/stream/{id}?t={秒}&speed={倍速}`，后端拉起
  `ffmpeg -ss t -i file -c:v libopenh264 -b:v 2500k -maxrate 4000k -bufsize 8000k -pix_fmt yuv420p -g 48 -c:a aac -movflags frag_keyframe+empty_moov+default_base_moof -f mp4 pipe:1`，
  分块写入响应；前端自定义时间轴：拖动时中止当前流、以新 `t` 重启，时间显示为 `t + currentTime`。管道背压天然实现暂停缓冲；关闭播放器即杀进程。
- **倍速（0.5–3×）**：直通播放直接 `playbackRate`（Chromium 默认保留音调）；转码流优先 `playbackRate`，若后端转码跟不上（缓冲持续见底）则改用 `setpts=PTS/{speed}` + `atempo={speed}` 重启转码流，从源头降低输出帧率。
- **字幕**：
  - 外挂：自动匹配视频同目录同名字幕（`影片.srt / .ass / .ssa / .vtt`，以及 `影片.zh.srt` 这类带语言后缀的）；Rust 侧统一转 WebVTT（ASS/SSA 去样式保留文本与换行；SRT 先按 UTF-8 解析，失败回退 GBK），前端用 `<track>` 渲染。
  - 内嵌：MKV / MP4 内的文本字幕轨，ffprobe 列出后用 `ffmpeg -map 0:s:N -f webvtt` 按需提取；PGS / VobSub 等图形字幕不支持（菜单中标注「图形字幕不支持」）。
  - 控制：字幕开关、轨道选择、延迟微调（±10s，0.1s 步进）；字幕字号 / 描边 / 位置后置。
- 可选硬件编码（NVENC / QSV / AMF）作为设置项，失败自动回退 libopenh264（不是必需，v1 可后置）。

---

## 10. WebDAV 共享

### 10.1 服务

- 独立监听 `0.0.0.0:{port}`（默认 5180，可改），仅在共享页开关打开时运行；端口占用给出明确报错。首次开启会触发 Windows 防火墙授权提示，界面给出指引。
- 认证：HTTP Basic（realm `LumoLink`），账号存 SQLite，密码 Argon2 哈希；账号字段：用户名、密码、权限（只读 / 读写）、启用。默认只读。无匿名访问。
- 明文 HTTP（局域网内），**v1 不做 HTTPS**；不做登录限速等过度设计。

### 10.2 虚拟文件系统

- 每个媒体根目录挂载为 `/{根目录名}`（重名加后缀，非法字符替换）；根 `/` 列出全部挂载点（图片库与视频库的根目录都暴露）。路径结构 = 真实磁盘目录结构，不生成缩略图、不做聚合。
- 方法：
  - 只读：`OPTIONS`、`PROPFIND`（Depth 0 / 1；`infinity` 返回 403）、`GET`、`HEAD`。
  - 读写：追加 `PUT`、`DELETE`、`MKCOL`、`MOVE`、`COPY`、`LOCK` / `UNLOCK`（无状态占位实现，满足 Windows / macOS 客户端要求）。
- `PROPFIND` 只读当前这一层目录（`read_dir` + `metadata`），不递归、不查库、不依赖扫描结果；标准属性集（`displayname / resourcetype / getcontentlength / getlastmodified / getcontenttype / getetag`）。过滤 `._*`、`.DS_Store`、`Thumbs.db` 等噪声文件。
- `GET / HEAD`：`Accept-Ranges: bytes`、单段 `Range`（206）、`ETag`（size-mtime）、`Last-Modified`、`Content-Type`（按扩展名）；`tokio::fs` + `ReaderStream` 流式输出，内存占用与文件大小无关——大视频拖动即时。
- 读写模式下写操作成功后就地更新索引（重扫该目录），不触发全库重扫。
- 参考 AList 的 WebDAV 行为（虚拟目录、Basic Auth、PROPFIND depth 0/1、Range 流式）；不做多存储聚合。

### 10.3 共享页 UI

- 大号开关卡片（开启时带流光渐变描边 + 呼吸光晕）；显示本机全部局域网地址（`http://192.168.x.x:5180`）列表，一键复制；二维码（手机扫码直接导入配置）。
- 账号列表：添加 / 编辑 / 删除、启用开关、只读 / 读写徽标；端口设置；运行状态与请求计数。
- 提示：Windows 资源管理器作为 WebDAV 客户端默认禁止明文 Basic 认证（需 `BasicAuthLevel=2`），手机 / 电视 / Infuse / VLC 等不受影响——写入帮助提示。

---

## 11. UI / 交互 / 动效

### 11.1 视觉语言

- **v1 仅中文、深色优先**（浅色主题后置）；媒体应用深色更衬内容。中性冷黑层次：`#0A0B0F` 底 / `#12141A` 面板 / `#1A1D26` 浮层，1px 白色 8% 描边。
- **流光**：主强调色为青→紫→粉渐变（`#6EE7F9 → #8B5CF6 → #F472B6`），只用在关键处：激活导航条、开关、进度、聚焦环、按钮悬停描边；配 40–80ms 的色相缓慢流动（仅激活元素）。
- 玻璃质感：`backdrop-filter: blur(24px) saturate(140%)`，用于顶栏、详情信息面板、徽标。
- 字体：`Segoe UI Variable` + `Microsoft YaHei UI`，数字用 `tabular-nums`；圆角 10–16px。
- 根目录配色：每个根目录分配一个色点 / 徽标色，筛选 chips 与卡片角标一致，一眼区分来源。

### 11.2 信息架构

- 无边框窗口 + 自绘标题栏（可拖拽区域、窗口控制）；左侧 64px 导航栏：图片 / 视频 / 共享 / 设置；底部显示扫描进度与总数。
- 图片页：顶栏（根目录筛选 chips、排序、缩略图尺寸滑杆、搜索）；下面是 **justified 瀑布流**虚拟网格（按宽高比排行、行高由滑杆控制 140–320px、间距 8–12px，只渲染可视行 ± 2 屏）；卡片 hover 轻微上浮 + 图片 1.04 倍缩放 + 描边流光；左下角根目录名玻璃徽标；点击 → 共享元素展开到详情。
- 视频页：同顶栏 + 16:9 卡片网格（封面、时长、根目录徽标、悬停预览）。
- 共享页 / 设置页：卡片式分区，内容克制。
- 空状态：首次启动引导（拖入文件夹 / 选择文件夹），流光球体视觉。

### 11.3 动效系统

- 令牌：时长 120 / 180 / 260 / 360ms；标准缓动 `cubic-bezier(0.22, 1, 0.36, 1)`；弹性用轻量 spring；只动 `transform / opacity / filter`。
- **共享元素过渡（FLIP）**：卡片 → 图片详情 / 视频播放器，图片位置与圆角从卡片矩形过渡到目标矩形，返回时反向；切换相邻图用 220ms 横滑 + 淡入。
- 网格入场：首批卡片按 16ms 间隔错峰淡入上浮（最多错峰 10 个），滚动加载的新卡片不重复播放入场。
- 详情背景：当前图的模糊版本交叉淡入（260ms）；信息 / 滤镜面板从右侧滑出（260ms，带轻微延迟的 stagger）。
- 播放器：控制条悬停浮现、静止 2.5s 自动隐藏；列表切换有平滑滚动。
- 全局：尊重 `prefers-reduced-motion`；避免布局属性动画，虚拟列表滚动零重排。

### 11.4 前端性能

- 虚拟网格 + 后端分页查询；前端只保留可视窗口附近的数据。
- 缩略图由浏览器懒加载（`loading="lazy"` + `IntersectionObserver` 预取下一屏）；详情预加载相邻 1–2 张代理图。
- 搜索 / 排序 200ms 防抖；扫描事件批量合帧（rAF）更新。

---

## 12. 工程原则

**禁止过度防御编程**

- 错误只在真实边界处理：文件 IO、FFmpeg 子进程、网络请求、WebDAV 输入、用户输入；内部路径信任类型与不变量（如 `MediaId`、已校验的 `RootPath`、`enum MediaKind`）。
- 不写无意义的重复校验、不吞错、不层层兜底；失败就明确报错并在 UI 可见。外部 JSON / XML 用最小必要解析。
- 不用 `unwrap` 掩盖「不可能失败」，该传播的 `Result` 一路传播。

**性能纪律**

- 懒加载优先：缩略图、代理图、视频封面、悬停片段、探测全部按需；扫描不预生成任何图像。
- 流式与分页：扫描流式入库、查询分页、HTTP 流式、转码管道流式。
- 有界并发：解码信号量、ffprobe 队列、转码进程单实例随播放器生命周期。
- 增量与缓存：重扫按 `(size, mtime)` 跳过；缓存键含 `(size, mtime)`；LRU 限额。
- 预算：10 万条目库冷启动首屏 < 0.5s 出内容；常驻内存 < 200MB（不含 WebView）；滚动 60/120fps；WebDAV 传输内存与文件大小无关。

---

## 13. 里程碑

| 阶段 | 内容 | 验收 |
|---|---|---|
| M0 | 安装 Rust 工具链；Tauri 2 + Vue 3 脚手架；FFmpeg 精简构建入包；设计 tokens / 壳 / 导航 / 动效基础 | `tauri dev` 跑通，空壳动效顺滑，内置 ffmpeg 可调用 |
| M1 | 内核：根目录校验（图片 / 视频分开）、扫描、SQLite、本地 HTTP、图片缩略图；图片页虚拟瀑布流 | 添加多文件夹合并预览、深度限制、10 万文件不卡 |
| M2 | 图片详情：EXIF、取色器、左右切换、FLIP 过渡 | 切换流畅，取色准确 |
| M3 | 视频：探测、封面、悬停预览、播放器（列表 / 信息 / 倍速 / 字幕 / 转码） | 直通与转码播放、拖动、倍速、外挂与内嵌字幕、列表切换 |
| M4 | 云创滤镜：目录缓存、渲染、详情集成、导出 | 离线可用，切换跟手，导出与原图不覆盖 |
| M5 | WebDAV：服务、账号、虚拟 FS、二维码 / 地址页 | 手机 / 电脑客户端可浏览、拖动播放 |
| M6 | 设置页、缓存管理、打包（NSIS）、性能与兼容性测试 | 安装包可用，全流程验收 |

---

## 14. 已确认决策（2026-12-24）

1. 前端栈：**Tauri 2 + Vue 3 + TS**（唯一待确认项：是否接受 WebView2 方案，见 §2）。
2. FFmpeg：**随安装包内置**（精简 LGPL 构建）。
3. 文件夹：**图片库、视频库分开配置**，各自维护根目录列表；深度默认 5、范围 1–10。
4. WebDAV：只读 / 读写两种权限，默认只读；**v1 不做 HTTPS**。
5. 播放器：**内置**，支持**倍速（0.5–3×）**与**字幕（外挂 + 内嵌文本轨）**。
6. 滤镜：沿用 NikonLink 的近似模拟 + 同一云创目录，增加强度调节与「另存为 JPEG」。
7. 范围：v1 中文 + 深色；HEIC/HEIF 与浅色主题后置。
