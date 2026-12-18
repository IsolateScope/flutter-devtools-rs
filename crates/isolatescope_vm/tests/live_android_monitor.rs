//! Opt-in device check. Set ANDROID_SERIAL and MONITOR_PACKAGE to a running app.
use isolatescope_vm::devices::monitor::{Update, start};
use tokio::runtime::Handle;

#[tokio::test]
#[ignore = "requires an authorized Android device and a running app"]
async fn live_android_monitor() {
    let serial = std::env::var("ANDROID_SERIAL").unwrap();
    let package = std::env::var("MONITOR_PACKAGE").unwrap();
    let handle = Handle::current();
    let mut list = start(&handle, serial.clone(), None);
    let app = match list.recv().await.unwrap() {
        Update::Apps(apps) => apps
            .into_iter()
            .find(|p| p.name == package)
            .expect("app not running"),
        Update::Stopped(reason) => panic!("{reason}"),
        _ => unreachable!(),
    };
    let mut stream = start(&handle, serial, Some(app));
    for _ in 0..4 {
        match stream.recv().await.unwrap() {
            Update::Reading(s) => {
                println!("{s:?}");
                assert!(s.rss_mib.is_some());
                assert!(s.cpu.is_some());
            }
            Update::Stopped(reason) => panic!("{reason}"),
            _ => unreachable!(),
        }
    }
}
