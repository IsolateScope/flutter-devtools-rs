use super::{Process, Sample};
use std::fmt::Write as _;

pub(super) const LIMIT: usize = 43_200;

#[derive(Default)]
pub(super) struct Recording {
    pub rows: Vec<Sample>,
    rx: Option<u64>,
    tx: Option<u64>,
    jank: Option<u64>,
    missed: Option<u64>,
}

impl Recording {
    pub fn push(&mut self, s: Sample) {
        for (total, delta) in [
            (&mut self.rx, s.rx_bytes),
            (&mut self.tx, s.tx_bytes),
            (&mut self.jank, s.jank),
            (&mut self.missed, s.missed),
        ] {
            if let Some(value) = delta {
                *total = Some(total.unwrap_or_default().saturating_add(value));
            }
        }
        self.rows.push(s);
    }

    pub fn summary(&self) -> String {
        let seconds = self.rows.last().map_or(0, |s| s.elapsed_ms / 1000);
        let count = |n: Option<u64>| n.map_or_else(|| "—".into(), |v| v.to_string());
        let bytes = |n: Option<u64>| {
            n.map_or_else(
                || "—".into(),
                |v| {
                    if v < 1024 {
                        format!("{v} B")
                    } else if v < 1048576 {
                        format!("{:.1} KiB", v as f64 / 1024.)
                    } else {
                        format!("{:.2} MiB", v as f64 / 1048576.)
                    }
                },
            )
        };
        format!(
            "{}:{:02}  ·  Received {}  ·  Sent {}  ·  Jank {}  ·  Est. dropped {}",
            seconds / 60,
            seconds % 60,
            bytes(self.rx),
            bytes(self.tx),
            count(self.jank),
            count(self.missed)
        )
    }

    // Compare four consecutive time buckets. A single allocation spike or
    // a stable plateau should not trigger a sustained-growth warning.
    pub fn growth(&self) -> Option<f64> {
        let end = self.rows.last()?.elapsed_ms;
        let start = end.checked_sub(60_000)?;
        let mut sums = [0.; 4];
        let mut counts = [0; 4];
        for s in self.rows.iter().rev().take_while(|s| s.elapsed_ms >= start) {
            let i = ((s.elapsed_ms - start) / 15_000).min(3) as usize;
            sums[i] += s.rss_mib?;
            counts[i] += 1;
        }
        for (sum, count) in sums.iter_mut().zip(counts) {
            if count < 4 {
                return None;
            }
            *sum /= f64::from(count);
        }
        let gain = sums[3] - sums[0];
        (gain >= 32. && gain >= sums[0] * 0.1 && sums.windows(2).all(|w| w[1] > w[0] + 1.))
            .then_some(gain)
    }
}

pub(super) fn csv(app: &Process, rows: &[Sample]) -> String {
    let mut out = String::from(
        "process,pid,uid,elapsed_ms,cpu_percent,rss_mib,fps,rx_kib_s,tx_kib_s,rx_bytes_delta,tx_bytes_delta,jank_intervals,estimated_dropped_frames\n",
    );
    // Process names are restricted by the ADB parser. Guard spreadsheet formulas too.
    let prefix = if app.name.starts_with('-') { "'" } else { "" };
    let decimal = |v: Option<f64>| v.map(|n| format!("{n:.3}")).unwrap_or_default();
    let count = |v: Option<u64>| v.map(|n| n.to_string()).unwrap_or_default();
    for s in rows {
        writeln!(
            out,
            "{prefix}{},{},{},{},{},{},{},{},{},{},{},{},{}",
            app.name,
            app.pid,
            app.uid,
            s.elapsed_ms,
            decimal(s.cpu),
            decimal(s.rss_mib),
            decimal(s.fps),
            decimal(s.rx_kib_s),
            decimal(s.tx_kib_s),
            count(s.rx_bytes),
            count(s.tx_bytes),
            count(s.jank),
            count(s.missed)
        )
        .unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradual_growth_warns_but_plateaus_and_missing_readings_do_not() {
        let mut r = Recording::default();
        for i in 0..=30 {
            r.push(Sample {
                elapsed_ms: i * 2000,
                rss_mib: Some(200. + i as f64 * 2.),
                ..Default::default()
            });
        }
        assert!(r.growth().is_some());
        r.rows[12].rss_mib = None;
        assert!(r.growth().is_none());
        for s in &mut r.rows {
            s.rss_mib = Some(if s.elapsed_ms < 30000 { 100. } else { 300. });
        }
        assert!(r.growth().is_none());
    }

    #[test]
    fn totals_and_csv_preserve_missing_intervals() {
        let mut r = Recording::default();
        r.push(Sample::default());
        for i in 1..=65 {
            r.push(Sample {
                elapsed_ms: i * 2000,
                rx_bytes: Some(10),
                jank: Some(1),
                missed: Some(2),
                ..Default::default()
            });
        }
        assert_eq!(r.rx, Some(650));
        assert_eq!(r.tx, None);
        assert_eq!(r.missed, Some(130));
        let data = csv(
            &Process {
                name: "com.demo".into(),
                pid: 42,
                uid: 10111,
            },
            &r.rows,
        );
        assert_eq!(data.lines().count(), 67);
        assert!(data.lines().all(|line| line.split(',').count() == 13));
        assert!(data.lines().last().unwrap().ends_with(",10,,1,2"));
    }
}
