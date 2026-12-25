use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Ffmpeg {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
}

impl Ffmpeg {
    pub fn discover(data_dir: &Path) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(custom) = std::env::var("LUMOLINK_FFMPEG_DIR") {
            dirs.push(PathBuf::from(custom));
        }
        if let Some(dir) = &exe_dir {
            dirs.push(dir.join("bin"));
            dirs.push(dir.clone());
            if let Some(parent) = dir.parent() {
                dirs.push(parent.join("bin"));
                dirs.push(parent.to_path_buf());
            }
        }
        dirs.push(data_dir.join("bin"));

        let find = |name: &str| -> Option<PathBuf> {
            let file = if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_string()
            };
            for dir in &dirs {
                let candidate = dir.join(&file);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            which::which(name).ok()
        };

        Self {
            ffmpeg: find("ffmpeg"),
            ffprobe: find("ffprobe"),
        }
    }

    pub fn ffmpeg(&self) -> Result<&PathBuf, String> {
        self.ffmpeg
            .as_ref()
            .ok_or_else(|| "未找到 FFmpeg".to_string())
    }

    pub fn ffprobe(&self) -> Result<&PathBuf, String> {
        self.ffprobe
            .as_ref()
            .ok_or_else(|| "未找到 ffprobe".to_string())
    }

    pub fn ffmpeg_version(&self) -> Option<String> {
        let exe = self.ffmpeg.as_ref()?;
        let mut cmd = Command::new(exe);
        cmd.arg("-version");
        // GUI 进程启动控制台程序（ffmpeg.exe）时会弹出黑色控制台窗口，必须隐藏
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
