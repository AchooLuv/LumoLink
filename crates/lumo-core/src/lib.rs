pub mod accounts;
pub mod catalog;
pub mod dav;
pub mod db;
pub mod events;
pub mod ffmpeg;
pub mod media;
pub mod paths;
pub mod recipe;
pub mod server;
pub mod update;
pub mod video;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use crate::db::Db;
use crate::events::EventBus;
use crate::ffmpeg::Ffmpeg;
use crate::media::ThumbService;
use crate::paths::AppPaths;

pub struct HttpInfo {
    pub port: u16,
    pub token: String,
    pub base: String,
}

pub struct Core {
    pub paths: AppPaths,
    pub db: Db,
    pub events: EventBus,
    pub ffmpeg: Ffmpeg,
    pub thumbs: ThumbService,
    pub http: OnceLock<HttpInfo>,
    pub probe_tx: tokio::sync::mpsc::UnboundedSender<i64>,
    pub dav: dav::DavManager,
    scan_guard: Mutex<HashSet<i64>>,
    scan_pending: Mutex<HashSet<i64>>,
}

impl Core {
    pub async fn init() -> anyhow::Result<Arc<Core>> {
        let paths = AppPaths::resolve();
        let db = Db::open(&paths.db_file())?;
        let ffmpeg = Ffmpeg::discover(&paths.data_dir);
        let (probe_tx, probe_rx) = tokio::sync::mpsc::unbounded_channel();
        let core = Arc::new(Core {
            paths,
            db,
            events: EventBus::new(),
            ffmpeg,
            thumbs: ThumbService::new(),
            http: OnceLock::new(),
            probe_tx,
            dav: dav::DavManager::default(),
            scan_guard: Mutex::new(HashSet::new()),
            scan_pending: Mutex::new(HashSet::new()),
        });

        let info = server::start_local(core.clone()).await?;
        let _ = core.http.set(info);

        video::spawn_probe_workers(core.clone(), probe_rx);
        for id in catalog::pending_video_ids(&core, None) {
            let _ = core.probe_tx.send(id);
        }

        let cleanup_core = core.clone();
        tokio::spawn(async move {
            let limit_mb: u64 = accounts::get_setting(&cleanup_core.db, "cacheLimitMb")
                .and_then(|v| v.parse().ok())
                .unwrap_or(2048);
            let _ = tokio::task::spawn_blocking(move || {
                media::cleanup_cache(&cleanup_core, limit_mb * 1024 * 1024)
            })
            .await;
        });

        Ok(core)
    }

    pub fn base_url(&self) -> String {
        self.http.get().map(|h| h.base.clone()).unwrap_or_default()
    }

    pub fn port(&self) -> u16 {
        self.http.get().map(|h| h.port).unwrap_or(0)
    }

    pub fn token(&self) -> String {
        self.http.get().map(|h| h.token.clone()).unwrap_or_default()
    }

    /// Starts an incremental scan; concurrent requests for the same root coalesce into one extra pass.
    pub fn trigger_scan(self: &Arc<Self>, root_id: i64) {
        {
            let mut guard = self.scan_guard.lock().unwrap();
            if guard.contains(&root_id) {
                self.scan_pending.lock().unwrap().insert(root_id);
                return;
            }
            guard.insert(root_id);
        }
        let core = self.clone();
        tokio::spawn(async move {
            loop {
                let c = core.clone();
                let res = tokio::task::spawn_blocking(move || catalog::scan_root_blocking(&c, root_id)).await;
                if let Err(e) = res {
                    tracing::error!("scan task failed: {e}");
                }
                let again = core.scan_pending.lock().unwrap().remove(&root_id);
                if !again {
                    core.scan_guard.lock().unwrap().remove(&root_id);
                    break;
                }
            }
        });
    }
}
