//! Opt-in Android smoke test. Only counts are printed, never device log contents.
use isolatescope_capture::{Capture, CaptureConfig, ConnStatus, Target};
use isolatescope_store::logs::LogSource;
use isolatescope_vm::devices::{DeviceWatch, DeviceWatchConfig, PlatformState, WatchStatus};
use std::{sync::Arc, time::Duration};
use tokio::{runtime::Handle, sync::watch, time::timeout};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "set ISOLATESCOPE_LOGCAT_SERIAL to an authorized ADB device that is producing logs"]
async fn discover_stream_and_disconnect() {
    let serial = std::env::var("ISOLATESCOPE_LOGCAT_SERIAL").expect("choose an ADB serial");
    let mut cfg = DeviceWatchConfig::detect();
    cfg.xcrun = None;
    cfg.state_dir = None;
    let (tx, mut status) = watch::channel(WatchStatus::default());
    let _watch = DeviceWatch::spawn(
        &Handle::current(),
        cfg,
        Arc::new(watch::channel(Arc::from([])).0),
        Arc::new(tx),
    );
    let device = timeout(Duration::from_secs(10), async {
        loop {
            status.changed().await.unwrap();
            match &status.borrow_and_update().android {
                PlatformState::Android { devices, .. } => {
                    if let Some(device) = devices.iter().find(|d| d.serial == serial) {
                        return device.clone();
                    }
                }
                PlatformState::Unavailable(why) => panic!("ADB unavailable: {why}"),
                _ => {}
            }
        }
    })
    .await
    .expect("device not discovered");
    let cap = Capture::start(Handle::current(), CaptureConfig::default(), None);
    let mut snapshots = cap.snapshots();
    let mut state = cap.status();
    cap.connect(Target::Logcat(device));
    let snapshot = timeout(
        Duration::from_secs(15),
        snapshots.wait_for(|s| s.logs.len() >= 2),
    )
    .await
    .expect("no live records")
    .unwrap()
    .clone();
    assert_eq!(snapshot.logs.row(0).source, LogSource::Logcat);
    eprintln!("Logcat records received: {}", snapshot.logs.len());
    assert!(matches!(*state.borrow(), ConnStatus::Connected { .. }));
    cap.disconnect();
    timeout(
        Duration::from_secs(3),
        state.wait_for(|s| matches!(s, ConnStatus::Disconnected { .. })),
    )
    .await
    .unwrap()
    .unwrap();
}
