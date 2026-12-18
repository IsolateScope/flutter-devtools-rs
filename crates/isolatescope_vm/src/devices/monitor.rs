//! Read-only Android process monitoring. No VM service, app changes or root required.
use super::{
    DeviceWatchConfig,
    follow::{Children, run_once},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::mpsc};

const PERIOD: Duration = Duration::from_secs(2);
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub uid: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub elapsed_ms: u64,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub jank: Option<u64>,
    pub missed: Option<u64>,
    pub cpu: Option<f64>,
    pub rss_mib: Option<f64>,
    pub fps: Option<f64>,
    pub rx_kib_s: Option<f64>,
    pub tx_kib_s: Option<f64>,
}

pub enum Update {
    Apps(Vec<Process>),
    Reading(Sample),
    Stopped(&'static str),
}

struct Adb {
    path: PathBuf,
    serial: String,
    children: Children,
}

impl Adb {
    async fn shell(&self, cmd: &str) -> Option<String> {
        run_once(
            &self.path,
            &["-s", &self.serial, "shell", cmd],
            TIMEOUT,
            &self.children,
        )
        .await
    }

    async fn apps(&self) -> Result<Vec<Process>, &'static str> {
        let text = self
            .shell("ps -A -w -o PID,UID,RSS,NAME")
            .await
            .ok_or("Could not list processes. Check ADB authorization and refresh.")?;
        let mut apps: Vec<_> = text.lines().filter_map(process).map(|(p, _)| p).collect();
        apps.sort_by(|a, b| (&a.name, a.pid).cmp(&(&b.name, b.pid)));
        Ok(apps)
    }

    // Prefer SurfaceView presentation timestamps over the host window. Android's gfxinfo counts
    // UI toolkit draws, which can be unrelated to the Flutter surface.
    async fn frames(&self, app: &Process) -> Option<(String, Vec<u64>)> {
        if app.name.contains(':') {
            return None;
        }
        let layers = self.shell("dumpsys SurfaceFlinger --list").await?;
        let layer = surface(&layers, &app.name)?;
        let times = self
            .shell(&format!("dumpsys SurfaceFlinger --latency '{layer}'"))
            .await?;
        let mut frames: Vec<_> = times
            .lines()
            .filter_map(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
            .filter(|&v| v > 0 && v < i64::MAX as u64)
            .collect();
        frames.sort_unstable();
        frames.dedup();
        (!frames.is_empty()).then(|| (layer.to_owned(), frames))
    }

    async fn traffic(&self, uid: u32) -> Option<(Instant, u64, u64)> {
        // Keep unrelated UIDs and the network history on the device.
        let cmd = format!(
            "dumpsys netstats | sed -n '/mAppUidStatsMap:/,/^[[:space:]]*$/p' \
             | grep -E '^[[:space:]]*{uid}[[:space:]]'"
        );
        let out = self.shell(&cmd).await?;
        let (rx, tx) = counters(&out, uid)?;
        Some((Instant::now(), rx, tx))
    }

    async fn sample(&self, app: &Process, previous: &mut Previous) -> Result<Sample, &'static str> {
        let pid = app.pid;
        let cpu_cmd = format!("top -b -n 2 -d 1 -p {pid} -o PID,%CPU");
        let (top, frames, traffic) = tokio::join!(
            self.shell(&cpu_cmd),
            self.frames(app),
            self.traffic(app.uid)
        );
        // Recheck the full identity before publishing, including after a PID reuse.
        let ps = self
            .shell(&format!("ps -w -p {pid} -o PID,UID,RSS,NAME"))
            .await
            .ok_or("Process unavailable. Check the device and reopen the app.")?;
        let (_, rss) = ps
            .lines()
            .filter_map(process)
            .find(|(p, _)| p == app)
            .ok_or("The process stopped. Choose a running app to continue.")?;
        let (rx_bytes, tx_bytes) = match (previous.traffic, traffic) {
            (Some((then, a, b)), Some((now, x, y))) if now > then => {
                (x.checked_sub(a), y.checked_sub(b))
            }
            _ => (None, None),
        };
        let (rx_kib_s, tx_kib_s) = previous.traffic(traffic);
        let pacing = previous.frame.as_ref().and_then(|(_, old, last)| {
            let (layer, times) = frames.as_ref()?;
            (layer == old).then(|| pacing(times, *last)).flatten()
        });
        Ok(Sample {
            elapsed_ms: 0,
            rx_bytes,
            tx_bytes,
            jank: pacing.map(|p| p.0),
            missed: pacing.map(|p| p.1),
            cpu: top.as_deref().and_then(|s| cpu_percent(s, pid)),
            rss_mib: rss.map(|kb| kb as f64 / 1024.),
            fps: previous.fps(frames, Instant::now()),
            rx_kib_s,
            tx_kib_s,
        })
    }
}

fn process(row: &str) -> Option<(Process, Option<u64>)> {
    let mut fields = row.split_whitespace();
    let pid = fields.next()?.parse().ok()?;
    let uid: u32 = fields.next()?.parse().ok()?;
    let rss = fields.next()?.parse().ok();
    let name = fields.next()?;
    if uid % 100_000 < 10_000
        || !name.contains('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
    {
        return None;
    }
    Some((
        Process {
            pid,
            uid,
            name: name.into(),
        },
        rss,
    ))
}

fn cpu_percent(text: &str, pid: u32) -> Option<f64> {
    // The first top report can cover the entire process lifetime.
    let mut values = text.lines().filter_map(|s| {
        let mut fields = s.split_whitespace();
        if fields.next()?.parse::<u32>().ok()? != pid {
            return None;
        }
        let n = fields.next()?.trim_end_matches('%').parse::<f64>().ok()?;
        (n.is_finite() && n >= 0.).then_some(n)
    });
    values.next()?;
    values.next()
}

fn counters(text: &str, uid: u32) -> Option<(u64, u64)> {
    // mAppUidStatsMap columns: uid rxBytes rxPackets txBytes txPackets.
    text.lines().find_map(|row| {
        let mut it = row.split_whitespace();
        if it.next()?.parse::<u32>().ok()? != uid {
            return None;
        }
        let rx = it.next()?.parse().ok()?;
        it.next()?.parse::<u64>().ok()?;
        let tx = it.next()?.parse().ok()?;
        it.next()?.parse::<u64>().ok()?;
        it.next().is_none().then_some((rx, tx))
    })
}

fn surface<'a>(text: &'a str, package: &str) -> Option<&'a str> {
    let prefix = format!("{package}/");
    let window = format!("VRI-{prefix}");
    text.lines()
        // Android 17 --list wraps the actual layer name with hierarchy metadata.
        .map(|line| {
            let Some(state) = line.strip_prefix("RequestedLayerState{") else {
                return line;
            };
            state.split_once(" parentId=").map_or_else(
                || state.strip_suffix('}').unwrap_or(state),
                |(name, _)| name,
            )
        })
        .filter(|line| {
            !line.contains(['\'', '\r', '\0'])
                && (line.starts_with(&window)
                    || (line.contains("SurfaceView")
                        && !line.contains("Background")
                        && line
                            .split_once(&prefix)
                            .is_some_and(|(left, _)| left.ends_with(['[', ' ', '{', '(']))))
        })
        .max_by_key(|line| (!line.starts_with(&window), line.contains("BLAST")))
}

// Infer the active cadence from new presentations so a steady 30 FPS app
// on a 120 Hz panel does not appear to drop three frames per presentation.
fn pacing(times: &[u64], last: u64) -> Option<(u64, u64)> {
    let start = times.partition_point(|&t| t <= last).saturating_sub(1);
    let mut gaps: Vec<_> = times[start..]
        .windows(2)
        .filter(|w| w[0] >= last)
        .map(|w| w[1] - w[0])
        .filter(|&gap| (2_000_000..250_000_000).contains(&gap))
        .collect();
    if gaps.len() < 8 {
        return None;
    }
    let mid = gaps.len() / 2;
    let cadence = *gaps.select_nth_unstable(mid).1;
    let mut jank = 0;
    let mut missed = 0;
    for gap in gaps {
        let slots = (gap + cadence / 2) / cadence;
        if slots > 1 {
            jank += 1;
            missed += slots - 1;
        }
    }
    Some((jank, missed))
}

#[derive(Default)]
struct Previous {
    traffic: Option<(Instant, u64, u64)>,
    frame: Option<(Instant, String, u64)>,
}

impl Previous {
    fn traffic(&mut self, next: Option<(Instant, u64, u64)>) -> (Option<f64>, Option<f64>) {
        let old = std::mem::replace(&mut self.traffic, next);
        let (Some((then, a, b)), Some((now, x, y))) = (old, next) else {
            return (None, None);
        };
        let seconds = now.duration_since(then).as_secs_f64();
        let rate = |delta: Option<u64>| {
            delta
                .filter(|_| seconds > 0.)
                .map(|n| n as f64 / 1024. / seconds)
        };
        (rate(x.checked_sub(a)), rate(y.checked_sub(b)))
    }
    fn fps(&mut self, next: Option<(String, Vec<u64>)>, now: Instant) -> Option<f64> {
        let old = self.frame.take();
        let (layer, frames) = next?;
        let last = *frames.last()?;
        self.frame = Some((now, layer.clone(), last));
        let (then, prior, prev) = old?;
        if prior != layer || last < prev {
            return None;
        }
        if frames[0] > prev {
            // The compositor ring wrapped. Use the interval covered by retained frames.
            return (last > frames[0])
                .then(|| (frames.len() - 1) as f64 * 1e9 / (last - frames[0]) as f64);
        }
        let dt = now.duration_since(then).as_secs_f64();
        (dt > 0.).then(|| (frames.len() - frames.partition_point(|v| *v <= prev)) as f64 / dt)
    }
}

/// Dropping the receiver cancels any in-flight commands as well as the sampling timer.
pub fn start(handle: &Handle, serial: String, app: Option<Process>) -> mpsc::Receiver<Update> {
    let (tx, rx) = mpsc::channel(1);
    handle.spawn(async move {
        let Some(path) = DeviceWatchConfig::detect().adb else {
            let _ = tx
                .send(Update::Stopped(
                    "ADB is unavailable. Check Android SDK Platform-Tools.",
                ))
                .await;
            return;
        };
        let adb = Adb {
            path,
            serial,
            children: Children::default(),
        };
        tokio::select! {
            _ = tx.closed() => {},
            _ = run(&adb, app, &tx) => {}
        }
    });
    rx
}

async fn run(adb: &Adb, app: Option<Process>, tx: &mpsc::Sender<Update>) {
    let Some(app) = app else {
        let _ = tx
            .send(match adb.apps().await {
                Ok(apps) => Update::Apps(apps),
                Err(msg) => Update::Stopped(msg),
            })
            .await;
        return;
    };
    let mut previous = Previous::default();
    let started = Instant::now();
    let mut tick = tokio::time::interval(PERIOD);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        match adb.sample(&app, &mut previous).await {
            Ok(mut sample) => {
                sample.elapsed_ms = started.elapsed().as_millis() as u64;
                if tx.send(Update::Reading(sample)).await.is_err() {
                    break;
                }
            }
            Err(msg) => {
                let _ = tx.send(Update::Stopped(msg)).await;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_app_processes_and_current_cpu() {
        for row in [
            "PID UID RSS NAME",
            "1 1000 999 com.android.system",
            "8 10001 9 /bin/sh",
        ] {
            assert!(process(row).is_none());
        }
        let (app, rss) = process("42 110012 10240 com.example:worker").unwrap();
        assert_eq!(app.name, "com.example:worker");
        assert_eq!(rss, Some(10240));
        assert_eq!(cpu_percent("PID %CPU\n42 9.0\n43 23", 42), None);
        assert_eq!(cpu_percent("42 9.0\n42 159.5%", 42), Some(159.5));
    }

    #[test]
    fn cadence_excludes_idle_time_and_already_counted_frames() {
        let mut times: Vec<_> = (1..=11).map(|n| n * 33_333_333).collect();
        assert_eq!(pacing(&times, times[0]), Some((0, 0)));
        times.push(times[10] + 100_000_000);
        times.push(times[11] + 500_000_000);
        assert_eq!(pacing(&times, times[0]), Some((1, 2)));
        assert_eq!(pacing(&times, times[11]), None);
        assert_eq!(pacing(&times, 0), Some((1, 2)));
    }

    #[test]
    fn uid_rates_handle_gaps_and_resets() {
        assert_eq!(
            counters("10003 5 9 7 3\n10002 200 3 400 5", 10002),
            Some((200, 400))
        );
        assert_eq!(counters("10002 200 3 400", 10002), None);
        let mut p = Previous::default();
        let t = Instant::now();
        assert_eq!(p.traffic(Some((t, 100, 200))), (None, None));
        assert_eq!(
            p.traffic(Some((t + PERIOD, 2148, 4296))),
            (Some(1.), Some(2.))
        );
        assert_eq!(p.traffic(Some((t + PERIOD * 2, 0, 4296))), (None, Some(0.)));
        assert_eq!(p.traffic(None), (None, None));
        assert_eq!(p.traffic(Some((t + PERIOD * 3, 100, 200))), (None, None));
    }

    #[test]
    fn surface_matches_exact_package_and_safe_layer_names() {
        assert_eq!(
            surface(
                "RequestedLayerState{VRI-com.app/Main#9 parentId=8}",
                "com.app"
            ),
            Some("VRI-com.app/Main#9")
        );
        assert_eq!(
            surface("SurfaceView[com.app/Main]#4\nVRI-com.app/Main#9", "com.app"),
            Some("SurfaceView[com.app/Main]#4")
        );
        assert_eq!(surface("VRI-com.app.extra/Main#9", "com.app"), None);
        assert_eq!(
            surface(
                "RequestedLayerState{abc SurfaceView[com.app/Main](BLAST)#489 parentId=488 z=2}",
                "com.app"
            ),
            Some("abc SurfaceView[com.app/Main](BLAST)#489")
        );
        assert_eq!(
            surface(
                "SurfaceView[other.com.app/Main]\nSurfaceView[com.app/Main]'\nBackground SurfaceView[com.app/Main]",
                "com.app"
            ),
            None
        );
        assert_eq!(
            surface(
                "SurfaceView[com.app/Main]\nSurfaceView[com.app/Main](BLAST)#3",
                "com.app"
            ),
            Some("SurfaceView[com.app/Main](BLAST)#3")
        );
    }

    #[test]
    fn frames_handle_idle_surface_ring_wrap_and_replacement() {
        let mut p = Previous::default();
        let t = Instant::now();
        let frames = |v| Some(("layer".to_string(), v));
        assert_eq!(p.fps(frames(vec![1]), t), None);
        assert_eq!(p.fps(frames(vec![1, 2, 3]), t + PERIOD), Some(1.));
        assert_eq!(p.fps(frames(vec![1, 2, 3]), t + PERIOD * 2), Some(0.));
        assert_eq!(
            p.fps(frames(vec![10, 20_000_010]), t + PERIOD * 3),
            Some(50.)
        );
        assert_eq!(p.fps(Some(("new".into(), vec![100])), t + PERIOD * 4), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wireless_adb_targets_one_device_and_detects_pid_reuse() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("adb");
        fs::write(&path,r#"#!/bin/sh
[ "$1 $2 $3" = "-s 192.0.2.1:5555 shell" ] || exit 1
case "$4" in
  "ps -A "*) echo "42 10002 1024 com.demo" ;;
  "ps -w -p 42 "*) echo "42 10002 2048 com.demo" ;;
  "top "*"-p 42 "*) printf '42 0\n42 12.5\n' ;;
  "dumpsys SurfaceFlinger --list") echo "SurfaceView[com.demo/Main]" ;;
  "dumpsys SurfaceFlinger --latency 'SurfaceView[com.demo/Main]'") printf '16666666\n1 200 3\n2 9223372036854775807 4\n' ;;
  "dumpsys netstats "*"10002"*) echo "10002 1000 1 900 2" ;;
  *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let adb = Adb {
            path,
            serial: "192.0.2.1:5555".into(),
            children: Children::default(),
        };
        let mut app = adb.apps().await.unwrap().remove(0);
        let mut prev = Previous::default();
        let sample = adb.sample(&app, &mut prev).await.unwrap();
        assert_eq!(sample.cpu, Some(12.5));
        assert_eq!(sample.rss_mib, Some(2.));
        assert_eq!(prev.frame.as_ref().unwrap().2, 200);
        assert_eq!(prev.traffic.unwrap().1, 1000);
        app.uid += 1;
        assert!(adb.sample(&app, &mut prev).await.is_err());
    }
}
