pub mod accounts;
pub mod catalog;
pub mod dav;
pub mod db;
pub mod events;
pub mod mpv;
pub mod media;
pub mod paths;
pub mod recipe;
pub mod server;
pub mod transfer;
pub mod update;
pub mod video;

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::db::Db;
use crate::events::EventBus;
use crate::mpv::Mpv;
use crate::media::ThumbService;
use crate::paths::AppPaths;

pub struct HttpInfo {
    pub port: u16,
    pub token: String,
}

pub struct Core {
    pub paths: AppPaths,
    pub db: Db,
    pub events: EventBus,
    pub mpv: Mpv,
    pub thumbs: ThumbService,
    pub http: OnceLock<HttpInfo>,
    pub probe_tx: tokio::sync::mpsc::UnboundedSender<i64>,
    pub dav: dav::DavManager,
    pub transfer: transfer::TransferState,
    scans: Mutex<HashMap<i64, bool>>,
}

impl Core {
    pub async fn init() -> anyhow::Result<Arc<Core>> {
        let paths = AppPaths::resolve();
        let db = Db::open(&paths.db_file())?;
        let mpv = Mpv::discover(&paths.data_dir);
        let (probe_tx, probe_rx) = tokio::sync::mpsc::unbounded_channel();
        let core = Arc::new(Core {
            paths,
            db,
            events: EventBus::new(),
            mpv,
            thumbs: ThumbService::new(),
            http: OnceLock::new(),
            probe_tx,
            dav: dav::DavManager::default(),
            transfer: transfer::TransferState::default(),
            scans: Mutex::new(HashMap::new()),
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

    pub fn port(&self) -> u16 {
        self.http.get().map(|h| h.port).unwrap_or(0)
    }

    pub fn token(&self) -> String {
        self.http.get().map(|h| h.token.clone()).unwrap_or_default()
    }

    /// Starts an incremental scan; concurrent requests for the same root coalesce into one extra pass.
    pub fn trigger_scan(self: &Arc<Self>, root_id: i64) {
        {
            match self.scans.lock().unwrap().entry(root_id) {
                Entry::Occupied(mut scan) => {
                    scan.insert(true);
                    return;
                }
                Entry::Vacant(scan) => {
                    scan.insert(false);
                }
            }
        }
        let core = self.clone();
        tokio::spawn(async move {
            loop {
                let c = core.clone();
                let res = tokio::task::spawn_blocking(move || catalog::scan_root_blocking(&c, root_id)).await;
                if let Err(e) = res {
                    tracing::error!("scan task failed: {e}");
                }
                let mut scans = core.scans.lock().unwrap();
                if !std::mem::take(scans.get_mut(&root_id).unwrap()) {
                    scans.remove(&root_id);
                    break;
                }
            }
        });
    }
}
