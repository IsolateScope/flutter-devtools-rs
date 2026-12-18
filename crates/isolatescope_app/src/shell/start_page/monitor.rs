//! The Android monitor lives on Connect, independently of any open Flutter recording.
mod recording;
use super::*;
use gpui_kit::relative;
use isolatescope_vm::devices::{
    android::AndroidDevice,
    monitor::{Process, Sample, Update},
};
use std::collections::VecDeque;

const HISTORY: usize = 60;
pub(super) struct Panel {
    pub(super) device: AndroidDevice,
    app: Option<Process>,
    apps: Vec<Process>,
    samples: VecDeque<Sample>,
    recording: recording::Recording,
    export_status: Option<&'static str>,
    stopped: bool,
    message: Option<&'static str>,
    filter: Entity<InputState>,
    _changes: Subscription,
    task: Option<Task<()>>,
}

impl Panel {
    fn update(&mut self, event: Update) {
        self.message = None;
        self.stopped = matches!(event, Update::Stopped(_));
        match event {
            Update::Apps(apps) => {
                if apps.is_empty() {
                    self.message = Some(
                        "No running app processes found. Open an app on the device and refresh.",
                    );
                }
                self.apps = apps;
            }
            Update::Reading(sample) => {
                if self.samples.len() == HISTORY {
                    self.samples.pop_front();
                }
                self.samples.push_back(sample);
                self.recording.push(sample);
                if self.recording.rows.len() >= recording::LIMIT {
                    self.task = None;
                    self.stopped = true;
                    self.message =
                        Some("Recording limit reached. Export CSV before starting again.");
                }
            }
            Update::Stopped(reason) => self.message = Some(reason),
        }
    }
}

impl StartPage {
    pub(super) fn disconnect_monitor(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.monitor
            && !panel.recording.rows.is_empty()
        {
            panel.task = None;
            panel.update(Update::Stopped(
                "Device disconnected. Export CSV to save your recording.",
            ));
            cx.notify();
        } else {
            self.close_monitor(cx);
        }
    }

    fn export_monitor(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.monitor else {
            return;
        };
        let Some(app) = panel.app.clone() else { return };
        let rows = panel.recording.rows.clone();
        let identity = panel.filter.clone();
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&folder, Some("isolatescope-monitor.csv"));
        cx.spawn(async move |this, cx| {
            let status = match dialog.await {
                Ok(Ok(Some(path))) => {
                    let result = cx
                        .background_spawn(async move {
                            std::fs::write(path, recording::csv(&app, &rows))
                        })
                        .await;
                    if result.is_ok() {
                        "CSV snapshot saved."
                    } else {
                        "Could not save CSV. Choose a writable folder."
                    }
                }
                Ok(Ok(None)) => return,
                _ => "Could not open the save dialog.",
            };
            let _ = this.update(cx, |page, cx| {
                if let Some(panel) = &mut page.monitor
                    && panel.filter == identity
                    && panel.app.is_some()
                {
                    panel.export_status = Some(status);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn close_monitor(&mut self, cx: &mut Context<Self>) {
        if self.monitor.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn open_monitor(
        &mut self,
        device: AndroidDevice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter by package or PID"));
        let changes = cx.subscribe(&filter, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        });
        self.monitor = Some(Panel {
            device,
            app: None,
            apps: Vec::new(),
            samples: VecDeque::new(),
            recording: recording::Recording::default(),
            export_status: None,
            stopped: false,
            message: None,
            filter,
            _changes: changes,
            task: None,
        });
        self.monitor_app(None, cx);
    }

    fn monitor_app(&mut self, app: Option<Process>, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.monitor else {
            return;
        };
        panel.task = None;
        panel.stopped = false;
        panel.app = app.clone();
        panel.apps.clear();
        panel.samples.clear();
        panel.recording = recording::Recording::default();
        panel.export_status = None;
        panel.message = Some(if app.is_some() {
            "Collecting the first sample…"
        } else {
            "Loading running apps…"
        });
        cx.notify();
        if !cx.has_global::<CaptureHost>() {
            panel.update(Update::Stopped("Capture service unavailable."));
            return;
        }
        let mut updates = cx
            .global::<CaptureHost>()
            .monitor_android(panel.device.serial.clone(), app);
        panel.task = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = updates.recv().await {
                if this
                    .update(cx, |page, cx| {
                        if let Some(panel) = &mut page.monitor {
                            panel.update(event);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    pub(super) fn monitor_body(&self, panel: &Panel, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *cx.tokens();
        let muted = Hsla::from(t.text_muted);
        let hint = |s: &'static str| div().text_size(font::DENSE).text_color(muted).child(s);
        let mut body = vec![
            div()
                .flex()
                .items_center()
                .gap(space::S8)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(font::PAGE)
                        .font_weight(font::SEMIBOLD)
                        .child("Android Device Monitor"),
                )
                .child(
                    Button::new("monitor-back")
                        .label("Back to Connect")
                        .compact()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_monitor(cx);
                            window.focus(&this.list_focus, cx);
                        })),
                )
                .into_any_element(),
            div()
                .text_color(muted)
                .text_size(font::DENSE)
                .child(format!("{} · {}", panel.device.model, panel.device.serial))
                .into_any_element(),
        ];
        if let Some(app) = &panel.app {
            let mut controls = div()
                .flex()
                .items_center()
                .gap(space::S8)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(font::MONO)
                        .text_size(font::BODY)
                        .child(format!("{} · PID {}", app.name, app.pid)),
                )
                .child(
                    Button::new("monitor-change")
                        .label("Change app")
                        .compact()
                        .on_click(cx.listener(|this, _, _, cx| this.monitor_app(None, cx))),
                );
            if !panel.recording.rows.is_empty() {
                controls = controls.child(
                    Button::new("monitor-export")
                        .label("Export CSV")
                        .compact()
                        .on_click(cx.listener(|this, _, _, cx| this.export_monitor(cx))),
                );
            }
            if !panel.stopped {
                controls = controls.child(
                    Button::new("monitor-stop")
                        .label("Stop")
                        .compact()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(panel) = &mut this.monitor {
                                panel.task = None;
                                panel.update(Update::Stopped(
                                    "Monitoring stopped. Start again for a fresh chart.",
                                ));
                                cx.notify();
                            }
                        })),
                );
            } else {
                let selected = app.clone();
                controls = controls.child(
                    Button::new("monitor-restart")
                        .label("Start again")
                        .compact()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.monitor_app(Some(selected.clone()), cx)
                        })),
                );
            }
            body.push(controls.into_any_element());
            if let Some(message) = panel.message {
                body.push(hint(message).into_any_element());
            }
            if let Some(status) = panel.export_status {
                body.push(hint(status).into_any_element());
            }
            if !panel.recording.rows.is_empty() {
                let state = if panel.stopped {
                    "Stopped"
                } else {
                    "Recording"
                };
                body.push(
                    div()
                        .text_size(font::DENSE)
                        .child(format!("{state}  ·  {}", panel.recording.summary()))
                        .into_any_element(),
                );
                if let Some(gain) = panel.recording.growth() {
                    body.push(div().text_size(font::DENSE).text_color(Hsla::from(t.warning))
                        .child(format!("Sustained memory growth · +{gain:.0} MiB across the last minute. Check whether RSS settles when idle.")).into_any_element());
                }
            }
            let chart = |name, unit, color, metric: fn(&Sample) -> Option<f64>| {
                chart(name, unit, color, &panel.samples, metric, &t)
            };
            body.push(
                div()
                    .flex()
                    .gap(space::S12)
                    .child(chart("CPU · one core", "%", t.accent, |s| s.cpu))
                    .child(chart("Resident memory", " MiB", t.success, |s| s.rss_mib))
                    .child(chart("Presented frames", " FPS", t.warning, |s| s.fps))
                    .into_any_element(),
            );
            body.push(
                div()
                    .flex()
                    .gap(space::S12)
                    .child(chart(
                        "Received · app UID",
                        " KiB/s",
                        t.lane_network,
                        |s| s.rx_kib_s,
                    ))
                    .child(chart("Sent · app UID", " KiB/s", t.lane_state, |s| {
                        s.tx_kib_s
                    }))
                    .into_any_element(),
            );
            body.push(hint("Charts show the last 60 samples. Export CSV saves the full session. Export before leaving or restarting.").into_any_element());
            body.push(hint("CPU can exceed 100% across cores. Totals cover observed UID traffic. Jank and drops are estimates from frame gaps. A dash means waiting or unavailable.").into_any_element());
        } else {
            body.push(
                hint("Choose a running process. Release builds work without a Dart VM connection.")
                    .into_any_element(),
            );
            body.push(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&panel.filter).cleanable(true)),
                    )
                    .child(
                        Button::new("monitor-refresh")
                            .label("Refresh")
                            .compact()
                            .on_click(cx.listener(|this, _, _, cx| this.monitor_app(None, cx))),
                    )
                    .into_any_element(),
            );
            let query = panel.filter.read(cx).value().trim().to_ascii_lowercase();
            let mut rows = Vec::new();
            for app in panel.apps.iter().filter(|app| {
                app.name.to_ascii_lowercase().contains(&query)
                    || app.pid.to_string().contains(&query)
            }) {
                let selected = app.clone();
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S12)
                        .py(space::S4)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font::BODY)
                                .font_family(font::MONO)
                                .child(app.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(font::DENSE)
                                .text_color(muted)
                                .child(format!("PID {}", app.pid)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("monitor-pid-{}", app.pid)))
                                .label("Monitor")
                                .compact()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.monitor_app(Some(selected.clone()), cx)
                                })),
                        ),
                );
            }
            if rows.is_empty() {
                body.push(
                    hint(panel.message.unwrap_or("No matching processes.")).into_any_element(),
                );
            } else {
                body.push(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .children(rows)
                        .into_any_element(),
                );
            }
        }
        body
    }
}

fn chart(
    name: &'static str,
    unit: &'static str,
    color: isolatescope_ui::tokens::Color,
    samples: &VecDeque<Sample>,
    metric: fn(&Sample) -> Option<f64>,
    t: &isolatescope_ui::tokens::Palette,
) -> AnyElement {
    let peak = samples.iter().filter_map(metric).fold(0.0_f64, f64::max);
    let value = samples
        .back()
        .and_then(metric)
        .map_or_else(|| "—".to_owned(), |n| format!("{n:.1}{unit}"));
    let bars = samples.iter().enumerate().filter_map(|(i, s)| {
        let n = metric(s)?;
        let x = (HISTORY - samples.len() + i) as f32 / HISTORY as f32;
        Some(
            div()
                .absolute()
                .bottom_0()
                .left(relative(x))
                .w(relative(1. / HISTORY as f32))
                .h(relative((n / peak.max(f64::EPSILON)) as f32))
                .min_h(layout::BORDER)
                .bg(Hsla::from(color)),
        )
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(space::S6)
        .rounded(radius::PANEL)
        .p(space::S12)
        .bg(Hsla::from(t.surface))
        .border(layout::BORDER)
        .border_color(t.border)
        .child(
            div()
                .text_color(Hsla::from(t.text_muted))
                .text_size(font::DENSE)
                .child(name),
        )
        .child(
            div()
                .text_color(Hsla::from(color))
                .text_size(font::PAGE)
                .font_family(font::MONO)
                .child(value),
        )
        .child(
            div()
                .relative()
                .h(layout::HUD_GRAPH_HEIGHT)
                .bg(Hsla::from(t.elevated))
                .children(bars),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::tests::click;
    use super::*;
    use crate::test_support::{exists, open_start};
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn monitor_selects_stops_restarts_and_disconnects(cx: &mut TestAppContext) {
        let (shell, cx, _fake, _tx) = open_start(cx, Some(vec![]));
        let page = shell.update_in(cx, |s, _, _| s.start_page().unwrap().clone());
        page.update(cx, |p, cx| {
            p.set_android(
                PlatformState::Android {
                    devices: vec![AndroidDevice {
                        serial: "usb-123".into(),
                        model: "Pixel".into(),
                    }],
                    unauthorized: false,
                    offline: false,
                },
                cx,
            )
        });
        cx.run_until_parked();
        click(cx, "start-monitor-0");
        page.update(cx, |p, cx| {
            let panel = p.monitor.as_mut().unwrap();
            panel.update(Update::Apps(vec![Process {
                name: "com.example".into(),
                pid: 42,
                uid: 10001,
            }]));
            cx.notify();
        });
        click(cx, "monitor-pid-42");
        page.update(cx, |p, cx| {
            let panel = p.monitor.as_mut().unwrap();
            assert_eq!(panel.app.as_ref().unwrap().pid, 42);
            for i in 0..65 {
                panel.update(Update::Reading(Sample {
                    cpu: Some(i as f64),
                    ..Default::default()
                }));
            }
            assert_eq!(panel.recording.rows.len(), 65);
            assert_eq!(panel.samples.len(), HISTORY);
            assert_eq!(panel.samples.front().unwrap().cpu, Some(5.));
            cx.notify();
        });
        click(cx, "monitor-stop");
        assert!(exists(cx, "monitor-restart"));
        assert!(exists(cx, "monitor-export"));
        page.update(cx, |p, cx| {
            p.set_android(PlatformState::Off, cx);
            assert_eq!(p.monitor.as_ref().unwrap().recording.rows.len(), 65);
            p.set_android(
                PlatformState::Android {
                    devices: vec![p.monitor.as_ref().unwrap().device.clone()],
                    unauthorized: false,
                    offline: false,
                },
                cx,
            );
        });
        click(cx, "monitor-restart");
        page.update(cx, |p, _| {
            assert!(p.monitor.as_ref().unwrap().samples.is_empty())
        });
        click(cx, "monitor-change");
        assert!(exists(cx, "monitor-refresh"));
        click(cx, "monitor-back");
        assert!(exists(cx, "start-monitor-0"));
        click(cx, "start-monitor-0");
        page.update(cx, |p, cx| {
            p.set_android(PlatformState::Off, cx);
            assert!(p.monitor.is_none());
        });
    }
}
