//! Device-wide logs are a separate, explicitly selected connection, independent of the Dart VM.
use super::Fail;
use crate::capture::SessionMsg;
use crate::ingest::{Ingest, Sink};
use isolatescope_store::clock::{Calibration, host_now_us};
use isolatescope_store::logs::{LogInput, LogLevel, LogSource};
use isolatescope_store::run::{AppInfo, Mode};
use isolatescope_vm::devices::android::AndroidDevice;
use std::path::Path;
use std::process::Stdio;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

/// Brief format: `W/My tag  ( 1234): message`. Split from the PID so tags can contain
/// spaces, slashes and parentheses. Skip buffer headers and adb diagnostics.
fn parse(line: &str) -> Option<(LogLevel, &str, u32, &str)> {
    let (priority, rest) = line.split_once('/')?;
    let level = match priority {
        "V" | "D" => LogLevel::Debug,
        "I" => LogLevel::Info,
        "W" => LogLevel::Warning,
        "E" | "F" | "A" => LogLevel::Error,
        _ => return None,
    };
    let (header, message) = rest.split_once("):")?;
    let (tag, pid) = header.rsplit_once('(')?;
    Some((
        level,
        tag.trim_end(),
        pid.trim().parse().ok()?,
        message.strip_prefix(' ').unwrap_or(message),
    ))
}

fn record(sink: &Sink, line: &[u8]) -> Option<LogInput> {
    let line = String::from_utf8_lossy(line);
    let (level, tag, pid, message) = parse(line.trim_end_matches('\r'))?;
    // Device wall time may differ from the host. Use receipt time on the session axis.
    let stamp = sink.clock.from_epoch_us(host_now_us());
    Some(LogInput {
        run: sink.run,
        time: stamp.time,
        clamped: stamp.clamped,
        source: LogSource::Logcat,
        level,
        logger: tag.to_owned(),
        text: format!("[{pid}] {message}"),
        error: None,
    })
}

pub(super) async fn stream(
    adb: &Path,
    device: &AndroidDevice,
    conn: u64,
    tx: &mpsc::UnboundedSender<SessionMsg>,
) -> Result<String, Fail> {
    let failure = |details: String| Fail {
        message:
            "Could not start Logcat. Check that the device is connected and authorized in ADB."
                .into(),
        details,
    };
    let mut cmd = Command::new(adb);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let mut child = cmd
        .args([
            "-s",
            &device.serial,
            "logcat",
            "-v",
            "brief",
            "-T",
            "1",
            "*:V",
        ])
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| failure(e.to_string()))?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut buf = [0; 16384];
    // An unavailable transport exits immediately. A quiet device is still connected.
    let first =
        tokio::time::timeout(std::time::Duration::from_secs(1), stdout.read(&mut buf)).await;
    let mut n = match first {
        Ok(Ok(0)) => {
            return Err(failure("ADB closed the log stream before sending any records. Check the device status with `adb devices -l`.".into()));
        }
        Ok(Err(e)) => return Err(failure(e.to_string())),
        Ok(Ok(n)) => n,
        Err(_) => 0,
    };
    let (reply, rx) = oneshot::channel();
    let app = AppInfo {
        name: "Android Logcat".into(),
        device: Some(device.model.clone()),
        mode: Mode::Logcat,
        flutter_version: None,
        workspace: None,
        vm_uri: String::new(),
        pid: None,
    };
    let _ = tx.send(SessionMsg::Ingest(
        conn,
        Ingest::StartRun {
            app: Box::new(app),
            vm_start_time: None,
            refresh_hz: None,
            calibration: Calibration {
                skew_us: 0,
                timeline_to_wall_us: 0,
            },
            connect_timeline_us: 0,
            reply,
        },
    ));
    let shared = rx.await.map_err(|_| failure("Session closed.".into()))?;
    let mut partial = Vec::new();
    loop {
        let sink = shared.get();
        let mut batch = Vec::new();
        for part in buf[..n].split_inclusive(|b| *b == b'\n') {
            let chunk = part.strip_suffix(b"\n").unwrap_or(part);
            // Bound the carry buffer even if a device sends malformed output.
            let available = 65536 - partial.len();
            partial.extend_from_slice(&chunk[..available.min(chunk.len())]);
            if part.ends_with(b"\n") {
                if let Some(log) = record(&sink, &partial) {
                    batch.push(log);
                }
                partial.clear();
            }
        }
        if !batch.is_empty() {
            let (ack, done) = oneshot::channel();
            sink.send(Ingest::Logcat(batch, ack));
            // A new session can discard a pending batch and its acknowledgement.
            let _ = done.await;
        }
        match stdout.read(&mut buf).await {
            Ok(0) => return Ok("Logcat disconnected.".into()),
            Err(e) => return Ok(format!("Logcat read failed: {e}")),
            Ok(count) => n = count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brief_priorities_and_tags() {
        for (p, level) in [
            ('V', LogLevel::Debug),
            ('D', LogLevel::Debug),
            ('I', LogLevel::Info),
            ('W', LogLevel::Warning),
            ('E', LogLevel::Error),
            ('F', LogLevel::Error),
        ] {
            let line = format!("{p}/My tag (x)/y  (  123): hello: (42): hi");
            assert_eq!(
                parse(&line),
                Some((level, "My tag (x)/y", 123, "hello: (42): hi"))
            );
        }
        for line in [
            "--------- beginning of main",
            "E/Tag(x): msg",
            "adb: no device",
        ] {
            assert!(parse(line).is_none());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wifi_serial_and_fragmented_output() {
        use crate::ingest::SharedSink;
        use isolatescope_store::{clock::RunClock, time::RunId};
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let adb = dir.path().join("adb");
        std::fs::write(
            &adb,
            r#"#!/bin/sh
[ "$*" = "-s 192.0.2.1:38123 logcat -v brief -T 1 *:V" ] || exit 2
printf '%s\n' '--------- beginning of main'
printf 'W/Some tag(  42): partial'
sleep 0.1
printf ' message\r\nE/Other(22): broken\377\n'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&adb, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx_for_sink = tx.downgrade();
        let task = tokio::spawn(async move {
            stream(
                &adb,
                &AndroidDevice {
                    serial: "192.0.2.1:38123".into(),
                    model: "Pixel".into(),
                },
                7,
                &tx,
            )
            .await
            .is_ok()
        });
        let mut logs = Vec::new();
        while let Some(msg) = rx.recv().await {
            match msg {
                SessionMsg::Ingest(
                    7,
                    Ingest::StartRun {
                        reply,
                        app,
                        calibration,
                        ..
                    },
                ) => {
                    assert_eq!(app.device.as_deref(), Some("Pixel"));
                    let sink = Sink::new(
                        RunId(1),
                        RunClock::new(host_now_us(), calibration),
                        7,
                        0,
                        tx_for_sink.upgrade().unwrap(),
                    );
                    assert!(reply.send(SharedSink::new(sink)).is_ok());
                }
                SessionMsg::Ingest(7, Ingest::Logcat(batch, ack)) => {
                    logs.extend(batch);
                    ack.send(()).unwrap();
                    if logs.len() == 2 {
                        break;
                    }
                }
                _ => panic!("unexpected Logcat event"),
            }
        }
        assert!(task.await.unwrap());
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].source, LogSource::Logcat);
        assert_eq!(logs[0].logger, "Some tag");
        assert_eq!(logs[0].text, "[42] partial message");
        assert_eq!(logs[1].text, "[22] broken�");
    }
}
