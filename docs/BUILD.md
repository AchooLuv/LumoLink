# Windows 开发与构建

Windows 端使用 Rust、Tauri 2、Vue 3、TypeScript、Pinia、Vite 和 SQLite。[Android 客户端源码](https://github.com/AchooLuv/LumoLinkAPP) 单独维护。

前置：Rust、Node.js 20+、WebView2 Runtime。

```bash
npm install
npm run tauri dev    # 开发
npm run tauri build  # 构建普通 NSIS 安装包，不执行代码签名
```

发布版需将 mpv 运行时（`mpv.exe`）放入 `src-tauri/bin/`，不纳入 Git；元数据探测、视频缩略图与悬停预览片段均由 mpv 完成，无需额外的 ffmpeg / ffprobe。

## Windows x64 自签名打包

首次使用且没有 LumoLink 代码签名证书时，运行 `npm run sign:cert`。已有证书可直接使用。

```powershell
npm run tauri:build:signed
```

公开发布请用 `npm run tauri:build:release`。它会在构建前核对签名证书是否与应用内更新使用的指纹一致。开发用签名包仍可用 `npm run tauri:build:signed` 生成。

脚本用 Windows PowerShell 签署主程序，再由 NSIS 打包，最后签署安装器。整个过程无需安装 `signtool.exe`。默认输出为 `target/release/bundle/nsis/LumoLink_<版本>_x64-setup.exe`。

应用内更新从主仓库的正式 Release 获取安装包。发布时上传带 SHA-256 摘要的 `LumoLink_v<版本>_x64-setup.exe` 和 `LumoLink-v<版本>-arm64.apk`。Windows 更新会核对安装器的发布证书。更换签名证书前，需要先随使用原证书的版本发布对新证书的支持。Android 更新必须沿用已安装版本认可的签名，并递增 `versionCode`。

单独运行 `npm run sign` 只能签署磁盘上已有的文件，无法更新安装包内的主程序。其他电脑默认不信任本机自签名证书，安装时仍可能提示未知发布者。
