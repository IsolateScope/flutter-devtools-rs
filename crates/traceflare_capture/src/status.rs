use traceflare_store::run::AppInfo;
use traceflare_store::time::RunId;
use traceflare_vm::discovery::AppKey;

#[derive(Clone, Debug, PartialEq)]
pub enum ConnStatus {
    Idle,
    Connecting {
        label: String,
    },
    Connected {
        run: RunId,
        app: AppInfo,
        recording: bool,
    },
    Disconnected {
        app: Option<AppInfo>,
        reason: String,
        waiting_for: Option<AppKey>,
    },
    Failed {
        message: String,
        details: String,
    },
}

impl ConnStatus {
    /// A Logcat transport supports recording, but cannot serve VM RPCs.
    pub fn vm_connected(&self) -> bool {
        matches!(self, Self::Connected { app, .. } if app.mode != traceflare_store::run::Mode::Logcat)
    }
}
