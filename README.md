![流光 LumoLink · 电脑相册随身看，Windows 与 Android 双向传文件](docs/posters/hero.webp)

<div align="center">
  <a href="https://github.com/AchooLuv/LumoLink/releases/latest"><img src="https://img.shields.io/github/v/release/AchooLuv/LumoLink?label=Release&amp;color=8267de" alt="最新版本" /></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20%C2%B7%20x64-0078D6" alt="Windows 10 / 11 x64" />
  <img src="https://img.shields.io/badge/Android-10%2B%20%C2%B7%20arm64-23876e" alt="Android 10 及以上 arm64" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-556577" alt="MIT 许可证" /></a>
  <p><strong><a href="https://github.com/AchooLuv/LumoLink/releases/latest">下载安装包</a></strong> · <a href="#文件互传">文件互传</a> · <a href="#快速开始">快速开始</a> · <a href="https://github.com/AchooLuv/LumoLink/releases">版本记录</a></p>
</div>

用 **流光 LumoLink** 在 Windows 上管理本地照片和视频。开启局域网共享后，就能用 Android 手机浏览电脑相册、下载原图、播放视频，还能在两端互传文件、文字和链接。

## 文件互传

![Windows 显示等待送达和已送达的记录，Android 显示已接收文件和打开入口](docs/posters/transfer.webp)

Android 登录新版 Windows 的 WebDAV 后会自动建立互传连接，可在「设置 → 文件互传」查看。若电脑端只支持手动配对，在 Windows 的「文件互传」生成配对码，再用 Android 扫码或输入。

- **Windows → Android**：在互传页发送文件或剪贴板文本，也可以在资源管理器右键文件，选择「发送到 → 设备名」。Windows 11 可能需要先点「显示更多选项」。手机离线时会排队，连上后自动接收。
- **Android → Windows**：在互传页选文件或发送剪贴板，也可以从其他应用的系统分享菜单选择「流光」。两端默认存到各自的「下载/LumoLink」，Windows 可更改目录。同名文件会保留两份，收到的文字可手动复制。
- 接收方保存后，两端会显示完成记录并发送系统通知。Android 可从传输记录或接收通知打开文件。开启「后台接收」并允许通知后，锁屏或切到其他应用仍可收件。系统省电策略或强行停止应用可能中断接收。

互传复用 WebDAV 端口，请在可信局域网内使用。文件不限扩展名，每批最多 1,000 个，文件夹可先压缩。文字和链接最多 1 MiB。

## 图片管理

![图片库按文件夹筛选照片，以瀑布流排列，点击照片后显示大图](docs/posters/photos.webp)

- 合并浏览多个文件夹，分别设置递归深度。滚动时按需加载，拖动滑块调整缩略图大小。
- 按文件名搜索，按最近修改时间、拍摄时间、文件名或大小排序。
- 打开图片详情，查看尺寸、格式、路径和文件大小。有 EXIF 数据时还能查看拍摄参数和器材信息。

## 滤镜与取色

![在湖面放大取色，右侧显示尼康云创滤镜目录和取色结果](docs/posters/creative.webp)

- 在尼康云创在线目录中选择滤镜，实时调节强度，按住对比原图，再另存为 JPEG。
- 用放大镜定位像素，查看 HEX、RGB 和 HSL 色值，点击画面即可复制。

## 视频播放

![视频库的封面与时长，以及 Windows 播放器的进度条、字幕控件和播放列表](docs/posters/video.webp)

- 悬停在封面上预览片段。视频库支持和图片库相同的搜索与排序方式。
- Windows 播放器使用 mpv 原生解码，支持硬件加速、倍速、全屏、播放列表和媒体信息。
- 支持内嵌文本字幕和外挂 SRT、ASS、VTT 字幕，可调整字幕延迟。

## 截图与贴图

- 在 Windows「设置 → 截图与贴图」中开启，默认快捷键为 F1，可自行修改。
- 支持框选、窗口识别、放大镜，以及矩形、椭圆、箭头、画笔、文字和马赛克标注。
- 截图可复制、保存或钉在桌面，贴图支持拖动、缩放和透明度调整。

## 局域网共享

![Windows 共享页显示 WebDAV 示例地址、二维码和只读及读写账号](docs/posters/share.webp)

- 共享目录保留电脑上的文件夹层级。除流光 Android 端外，也可用 Infuse、VLC、nPlayer 等 WebDAV 客户端访问。
- 为不同设备或家庭成员分配账号。只读账号可浏览、播放和下载，读写账号还能上传、重命名和删除文件。
- 服务使用 HTTP Basic 认证，密码以 Argon2id 哈希保存在电脑上。**HTTP 传输未加密，请仅在可信局域网内开启共享。**

## Android 客户端

![Android 图片详情、同文件夹视频列表及带小窗入口的横屏播放器](docs/posters/android.webp)

- 按文件夹筛选图片和视频，左右滑动翻图，查看详情或下载原图。使用读写账号删除照片时，电脑上的原文件也会删除。
- 横滑调整播放进度。全屏方向随视频画幅切换，全屏时也能选择同文件夹内的其他视频。
- 在支持画中画的设备上，点播放器右上角的小窗按钮，即可边看视频边使用其他应用。

## 界面与主题

![同一组照片在 Windows 浅色与深色主题下的对比](docs/posters/themes.webp)

Windows 端可在侧栏切换深浅主题，标题栏、任务栏和托盘图标随之变化。支持开机自启，关闭窗口时可选择询问、最小化到托盘或直接退出。

## 快速开始

1. [下载安装包](https://github.com/AchooLuv/LumoLink/releases/latest)，在 Windows 的「设置」里添加媒体文件夹。
2. 要用手机访问，在电脑的「共享」页创建账号并开启 WebDAV。
3. 让 Android 手机和电脑连接同一局域网，在手机上扫共享页的二维码，输入账号和密码。

Windows 和 Android 都可在设置中检查更新、查看更新内容并下载安装。

[开发与构建](docs/BUILD.md) · [MIT 许可证](LICENSE) · [海报素材来源](docs/posters/credits.md)

## 友情链接

[LINUX DO](https://linux.do/)
