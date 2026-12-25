use std::path::{Path, PathBuf};
use std::process::Command;

/// mpv 播放器可执行文件定位（解码、渲染、元数据探测、缩略图与预览片都交给 mpv）
#[derive(Clone, Debug)]
pub struct Mpv {
    pub exe: Option<PathBuf>,
}

impl Mpv {
    pub fn discover(data_dir: &Path) -> Self {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(custom) = std::env::var("LUMOLINK_MPV") {
            let p = PathBuf::from(custom);
            if p.is_file() {
                return Self { exe: Some(p) };
            }
        }
        if let Ok(custom) = std::env::var("LUMOLINK_MPV_DIR") {
            dirs.push(PathBuf::from(custom));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.join("bin"));
                // Tauri 将 bundle.resources 放在安装目录的 resources 子目录。
                // 开发构建通常是 exe 同级的 bin，两个位置都保留。
                dirs.push(dir.join("resources").join("bin"));
                dirs.push(dir.join("resources"));
                dirs.push(dir.to_path_buf());
                if let Some(parent) = dir.parent() {
                    dirs.push(parent.join("bin"));
                    dirs.push(parent.join("resources").join("bin"));
                    dirs.push(parent.to_path_buf());
                }
            }
        }
        dirs.push(data_dir.join("bin"));

        let file = if cfg!(windows) { "mpv.exe" } else { "mpv" };
        let mut found = None;
        for dir in &dirs {
            let candidate = dir.join(file);
            if candidate.is_file() {
                found = Some(candidate);
                break;
            }
        }
        if found.is_none() {
            found = which::which("mpv").ok();
        }
        Self { exe: found }
    }

    pub fn exe(&self) -> Result<&PathBuf, String> {
        self.exe
            .as_ref()
            .ok_or_else(|| "未找到 mpv 播放器组件".to_string())
    }

    /// `mpv --version` 第一行（如 `mpv v0.42.0-269-gafd386480 ...`）
    pub fn version(&self) -> Option<String> {
        let exe = self.exe.as_ref()?;
        let mut cmd = Command::new(exe);
        cmd.arg("--version");
        // GUI 进程启动控制台程序时会弹出黑色窗口，必须隐藏
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let out = cmd.output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .next()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
    }
}
