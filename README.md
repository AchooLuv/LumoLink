<div align="center">
  <img src="public/logo-dark.png" width="88" alt="LumoLink" />
  <h1>流光 LumoLink</h1>
  <p>Windows 本地图片 / 视频管理与局域网共享工具</p>
  <p>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.82%2B-000000?logo=rust&logoColor=white" alt="Rust" /></a>
    <a href="https://tauri.app/"><img src="https://img.shields.io/badge/Tauri-2.13-24C8DB?logo=tauri&logoColor=white" alt="Tauri" /></a>
    <a href="https://vuejs.org/"><img src="https://img.shields.io/badge/Vue-3.5-42b883?logo=vuedotjs&logoColor=white" alt="Vue" /></a>
    <a href="https://vitejs.dev/"><img src="https://img.shields.io/badge/Vite-6.4-646cff?logo=vite&logoColor=white" alt="Vite" /></a>
    <a href="https://www.typescriptlang.org/"><img src="https://img.shields.io/badge/TypeScript-5.7-3178c6?logo=typescript&logoColor=white" alt="TypeScript" /></a>
    <a href="https://pinia.vuejs.org/"><img src="https://img.shields.io/badge/Pinia-3.0-ffd859?logo=pinia&logoColor=black" alt="Pinia" /></a>
    <a href="https://www.sqlite.org/"><img src="https://img.shields.io/badge/SQLite-3-003B57?logo=sqlite&logoColor=white" alt="SQLite" /></a>
    <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?logo=windows11&logoColor=white" alt="Windows 10 / 11" /></a>
  </p>
</div>

![图片库](docs/screenshots/images-dark.jpg)

## 功能

### 图片库

- 多文件夹合并浏览，递归深度可设，按文件夹筛选
- 瀑布流网格，行高无级缩放，滚动按需加载
- 搜索与排序：最近修改 / 拍摄时间 / 文件名 / 文件大小
- 图片详情：尺寸、大小、格式、路径，以及 EXIF 拍摄与器材信息
- 取色器：悬停放大镜取色，显示 HEX / RGB / HSL，点击复制色值
- 尼康云创滤镜：在线滤镜目录、实时预览、强度调节、按住对比、另存为 JPEG

| 云创滤镜 | 取色器 |
| --- | --- |
| ![云创滤镜](docs/screenshots/filter-dark.jpg) | ![取色器](docs/screenshots/picker-dark.jpg) |

### 视频库

- 封面与悬停预览
- 内置播放器（mpv 原生解码，支持硬件加速）：播放列表、媒体信息、倍速、字幕（外挂 SRT / ASS / VTT 与内嵌文本轨）、音量、全屏
- 搜索与排序：最近修改 / 拍摄时间 / 文件名 / 文件大小

| 视频列表 | 内置播放器 |
| --- | --- |
| ![视频列表](docs/screenshots/videos-dark.jpg) | ![内置播放器](docs/screenshots/player-dark.jpg) |

### WebDAV 共享

- 同一 Wi-Fi 下的手机、平板、电脑、电视可直接访问图片和视频
- 多个访问账号，支持只读 / 读写权限；Basic Auth + Argon2id 密码哈希
- 每个根目录按文件夹名挂载到根路径下，保持真实磁盘层级
- 显示访问地址与二维码，支持 Windows 资源管理器、Infuse、VLC、nPlayer、ES 文件浏览器等客户端

![WebDAV 共享](docs/screenshots/share-dark.jpg)

### 界面与主题

- 暗色 / 浅色双主题，标题栏 Logo、任务栏与托盘图标随主题切换
- 无边框自定义标题栏与主题化托盘菜单
- 关闭主窗口可询问、最小化到托盘或直接退出

![浅色主题](docs/screenshots/images-light.jpg)

## 开发

前置：Rust、Node.js 20+、WebView2 Runtime。

```bash
npm install
npm run tauri dev    # 开发
npm run tauri build  # 构建普通 NSIS 安装包，不执行代码签名
```

发布版需将 mpv 运行时（`mpv.exe`）放入 `src-tauri/bin/`，不纳入 Git；元数据探测、视频缩略图与悬停预览片段均由 mpv 完成，无需额外的 ffmpeg / ffprobe。

### Windows x64 自签名打包

首次使用且没有 LumoLink 代码签名证书时，运行 `npm run sign:cert`。已有证书可直接使用。

```powershell
npm run tauri:build:signed
```

脚本用 Windows PowerShell 签署主程序，再由 NSIS 打包，最后签署安装器。整个过程无需安装 `signtool.exe`。默认输出为 `target/release/bundle/nsis/LumoLink_<版本>_x64-setup.exe`。

单独运行 `npm run sign` 只能签署磁盘上已有的文件，无法更新安装包内的主程序。其他电脑默认不信任本机自签名证书，安装时仍可能提示未知发布者。

## 许可证

[MIT](LICENSE)
