use serde::Serialize;
use tokio::sync::broadcast;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AppEvent {
    ScanProgress {
        root_id: i64,
        scope: String,
        done: u64,
        added: u64,
    },
    ScanFinished {
        root_id: i64,
        scope: String,
        total: u64,
    },
    VideoProbed {
        id: i64,
    },
    TransferChanged,
    TransferDevicePaired {
        id: String,
        name: String,
    },
    TransferDeviceUnpaired {
        id: String,
    },
    TransferCompleted {
        name: String,
        count: u64,
        incoming: bool,
    },
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(1024);
        Self { tx }
    }

    pub fn emit(&self, event: AppEvent) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.tx.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}
