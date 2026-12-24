use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub video_thumbs_dir: PathBuf,
    pub video_previews_dir: PathBuf,
    pub recipe_dir: PathBuf,
    pub recipe_covers_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let base = std::env::var_os("LUMOLINK_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_local_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("LumoLink")
            });
        let cache_dir = base.join("cache");
        let thumbs_dir = cache_dir.join("thumbs");
        let video_thumbs_dir = cache_dir.join("video").join("thumbs");
        let video_previews_dir = cache_dir.join("video").join("previews");
        let recipe_dir = cache_dir.join("recipe");
        let recipe_covers_dir = recipe_dir.join("covers");

        for dir in [
            &base,
            &cache_dir,
            &thumbs_dir,
            &video_thumbs_dir,
            &video_previews_dir,
            &recipe_dir,
            &recipe_covers_dir,
        ] {
            let _ = std::fs::create_dir_all(dir);
        }

        Self {
            data_dir: base,
            cache_dir,
            thumbs_dir,
            video_thumbs_dir,
            video_previews_dir,
            recipe_dir,
            recipe_covers_dir,
        }
    }

    pub fn db_file(&self) -> PathBuf {
        self.data_dir.join("lumo.db")
    }
}
