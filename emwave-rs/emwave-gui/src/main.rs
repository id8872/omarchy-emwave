use std::collections::VecDeque;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints};
use emwave_core::{
    calc::{BIN_HZ, SPECTRUM_BINS},
    ChallengeLevel, CoherenceScore, CoherenceZone, EmWaveSensor, HmCalc, HmPpg, LedColor,
};

const MAX_PPG_POINTS: usize = 600; // ~5 seconds decimated
const MAX_BPM_POINTS: usize = 180; // ~2-3 minutes of beats

#[derive(Default)]
struct SharedState {
    status: String,
    connected: bool,
    ppg_wave: VecDeque<[f64; 2]>,
    bpm_history: VecDeque<[f64; 2]>,
    latest_bpm: Option<f64>,
    latest_ibi_ms: Option<i32>,
    latest_score: Option<CoherenceScore>,
    zone_counts: [u64; 3], // [Red, Blue, Green]
    elapsed_sec: f64,
    packet_count: u64,
}

struct WorkerControls {
    running: AtomicBool,
    demo_mode: AtomicBool,
    sync_led: AtomicBool,
    challenge_level: AtomicU8,
    reset_requested: AtomicBool,
}

struct EmWaveApp {
    state: Arc<Mutex<SharedState>>,
    controls: Arc<WorkerControls>,
    ui_level: u8,
    ui_demo: bool,
    ui_led: bool,
}

impl EmWaveApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let state = Arc::new(Mutex::new(SharedState {
            status: "Initializing sensor...".to_owned(),
            ..Default::default()
        }));

        let controls = Arc::new(WorkerControls {
            running: AtomicBool::new(true),
            demo_mode: AtomicBool::new(false),
            sync_led: AtomicBool::new(true),
            challenge_level: AtomicU8::new(2),
            reset_requested: AtomicBool::new(false),
        });

        let state_bg = Arc::clone(&state);
        let controls_bg = Arc::clone(&controls);
        let ctx_bg = cc.egui_ctx.clone();

        thread::spawn(move || sensor_worker(state_bg, controls_bg, ctx_bg));

        Self {
            state,
            controls,
            ui_level: 2,
            ui_demo: false,
            ui_led: true,
        }
    }
}

fn sensor_worker(
    state: Arc<Mutex<SharedState>>,
    controls: Arc<WorkerControls>,
    ctx: egui::Context,
) {
    let mut ppg = HmPpg::default_emwave();
    let mut calc = HmCalc::new(ChallengeLevel::Medium);
    let mut session_start = Instant::now();
    let mut decimate = 0u32;
    let mut sensor: Option<EmWaveSensor> = None;
    let mut demo_sample_idx = 0u64;

    loop {
        if controls.reset_requested.swap(false, Ordering::SeqCst) {
            let lvl = ChallengeLevel::from_u8(controls.challenge_level.load(Ordering::Relaxed))
                .unwrap_or(ChallengeLevel::Medium);
            ppg = HmPpg::default_emwave();
            calc = HmCalc::new(lvl);
            session_start = Instant::now();
            demo_sample_idx = 0;
            if let Ok(mut st) = state.lock() {
                st.ppg_wave.clear();
                st.bpm_history.clear();
                st.latest_bpm = None;
                st.latest_ibi_ms = None;
                st.latest_score = None;
                st.zone_counts = [0; 3];
                st.elapsed_sec = 0.0;
                st.packet_count = 0;
            }
        }

        if let Some(lvl) = ChallengeLevel::from_u8(controls.challenge_level.load(Ordering::Relaxed))
        {
            calc.set_challenge_level(lvl);
        }

        if !controls.running.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(50));
            continue;
        }

        let is_demo = controls.demo_mode.load(Ordering::Relaxed);

        if is_demo {
            // Synthetic coherent PPG wave (~65 BPM modulated cleanly at 0.1 Hz)
            sensor = None;
            let sr = 390.0;
            let mut batch = [0u8; 6];
            for slot in &mut batch {
                let t = demo_sample_idx as f64 / sr;
                let hr_hz = (65.0 + 8.0 * (2.0 * PI * 0.1 * t).sin()) / 60.0;
                let val = 128.0 + 65.0 * (2.0 * PI * hr_hz * t).sin();
                *slot = val.clamp(0.0, 255.0) as u8;
                demo_sample_idx += 1;
            }
            if let Ok(mut st) = state.lock() {
                st.connected = true;
                st.status = "Demo Mode (synthetic 0.1 Hz coherent PPG)".to_owned();
                st.packet_count += 1;
            }
            process_samples(
                &batch,
                &mut ppg,
                &mut calc,
                &mut decimate,
                session_start,
                &state,
                None,
                false,
            );
            ctx.request_repaint();
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        if sensor.is_none() {
            match EmWaveSensor::open_first() {
                Ok(dev) => {
                    if let Ok(mut st) = state.lock() {
                        st.connected = true;
                        st.status = format!("Connected: {}", dev.path().display());
                    }
                    sensor = Some(dev);
                }
                Err(e) => {
                    if let Ok(mut st) = state.lock() {
                        st.connected = false;
                        st.status = format!("Waiting for USB sensor ({e})");
                    }
                    ctx.request_repaint();
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }

        if let Some(dev) = sensor.as_mut() {
            match dev.read_packet() {
                Ok(pkt) => {
                    if let Ok(mut st) = state.lock() {
                        st.packet_count += 1;
                    }
                    let sync_led = controls.sync_led.load(Ordering::Relaxed);
                    process_samples(
                        &pkt.samples,
                        &mut ppg,
                        &mut calc,
                        &mut decimate,
                        session_start,
                        &state,
                        Some(dev),
                        sync_led,
                    );
                    ctx.request_repaint();
                }
                Err(e) => {
                    if let Ok(mut st) = state.lock() {
                        st.connected = false;
                        st.status = format!("Sensor disconnected: {e}");
                    }
                    sensor = None;
                    ctx.request_repaint();
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_samples(
    samples: &[u8; 6],
    ppg: &mut HmPpg,
    calc: &mut HmCalc,
    decimate: &mut u32,
    session_start: Instant,
    state: &Arc<Mutex<SharedState>>,
    mut sensor: Option<&mut EmWaveSensor>,
    sync_led: bool,
) {
    let elapsed = session_start.elapsed().as_secs_f64();

    for &raw in samples {
        let beat = ppg.collect_new_ibi(raw as i32);
        let filtered = ppg.filtered_value();

        *decimate += 1;
        let push_wave = (*decimate % 3) == 0;

        let score_opt = beat
            .as_ref()
            .and_then(|b| calc.push_live_ibi(b.ibi_ms as f64, b.is_artifact));

        if let (Some(score), Some(dev)) = (&score_opt, sensor.as_deref_mut()) {
            if sync_led {
                let _ = dev.set_led(LedColor::from(score.zone));
            }
        }

        if push_wave || beat.is_some() || score_opt.is_some() {
            if let Ok(mut st) = state.lock() {
                st.elapsed_sec = elapsed;
                if push_wave {
                    if st.ppg_wave.len() >= MAX_PPG_POINTS {
                        st.ppg_wave.pop_front();
                    }
                    st.ppg_wave.push_back([elapsed, filtered]);
                }
                if let Some(b) = beat {
                    st.latest_ibi_ms = Some(b.ibi_ms);
                    if !b.is_artifact {
                        st.latest_bpm = Some(b.bpm);
                        if st.bpm_history.len() >= MAX_BPM_POINTS {
                            st.bpm_history.pop_front();
                        }
                        st.bpm_history.push_back([elapsed, b.bpm]);
                    }
                }
                if let Some(s) = score_opt {
                    st.zone_counts[s.zone as usize] += 1;
                    st.latest_score = Some(s);
                }
            }
        }
    }
}

impl eframe::App for EmWaveApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let snap = self.state.lock().unwrap();
        let running = self.controls.running.load(Ordering::Relaxed);

        // Top toolbar
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("emWave RS");
                ui.separator();

                let btn_label = if running { "Pause" } else { "Resume" };
                if ui.button(btn_label).clicked() {
                    self.controls.running.store(!running, Ordering::Relaxed);
                }
                if ui.button("Reset Session").clicked() {
                    self.controls.reset_requested.store(true, Ordering::SeqCst);
                }

                ui.separator();
                ui.label("Challenge:");
                for (lvl, name) in [(1, "1:Low"), (2, "2:Med"), (3, "3:High"), (4, "4:Max")] {
                    if ui.selectable_value(&mut self.ui_level, lvl, name).changed() {
                        self.controls.challenge_level.store(lvl, Ordering::Relaxed);
                    }
                }

                ui.separator();
                if ui.checkbox(&mut self.ui_led, "Sensor LED").changed() {
                    self.controls.sync_led.store(self.ui_led, Ordering::Relaxed);
                }
                if ui.checkbox(&mut self.ui_demo, "Demo Mode").changed() {
                    self.controls
                        .demo_mode
                        .store(self.ui_demo, Ordering::Relaxed);
                    self.controls.reset_requested.store(true, Ordering::SeqCst);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let color = if snap.connected {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 180, 70)
                    };
                    ui.colored_label(color, &snap.status);
                });
            });
        });

        // Main dashboard
        egui::CentralPanel::default().show(ctx, |ui| {
            // Metrics strip
            ui.horizontal(|ui| {
                let mins = (snap.elapsed_sec as u64) / 60;
                let secs = (snap.elapsed_sec as u64) % 60;
                metric_card(ui, "Session", &format!("{mins:02}:{secs:02}"), None);

                let bpm_str = snap
                    .latest_bpm
                    .map(|b| format!("{b:.1} BPM"))
                    .unwrap_or_else(|| "-- BPM".to_owned());
                let ibi_sub = snap.latest_ibi_ms.map(|v| format!("IBI: {v} ms"));
                metric_card(ui, "Heart Rate", &bpm_str, ibi_sub.as_deref());

                let (zone_text, zone_color) = match snap.latest_score.as_ref().map(|s| s.zone) {
                    Some(CoherenceZone::Green) => ("HIGH (Green)", egui::Color32::from_rgb(60, 210, 110)),
                    Some(CoherenceZone::Blue) => ("MEDIUM (Blue)", egui::Color32::from_rgb(80, 160, 255)),
                    Some(CoherenceZone::Red) => ("LOW (Red)", egui::Color32::from_rgb(235, 85, 85)),
                    None => ("Warming up...", egui::Color32::GRAY),
                };
                colored_metric_card(ui, "Coherence Zone", zone_text, zone_color);

                let score_str = snap
                    .latest_score
                    .as_ref()
                    .map(|s| format!("{:.2}", s.score))
                    .unwrap_or_else(|| "--".to_owned());
                let ratio_sub = snap
                    .latest_score
                    .as_ref()
                    .map(|s| format!("Ratio: {:.2} | Peak: {:.3} Hz", s.ratio, s.peak_hz));
                metric_card(ui, "Coherence", &score_str, ratio_sub.as_deref());

                let ach_str = snap
                    .latest_score
                    .as_ref()
                    .map(|s| format!("{:.0}", s.achievement_score))
                    .unwrap_or_else(|| "0".to_owned());
                let total_z: u64 = snap.zone_counts.iter().sum();
                let pct_sub = if total_z > 0 {
                    format!(
                        "R:{:.0}% B:{:.0}% G:{:.0}%",
                        snap.zone_counts[0] as f64 * 100.0 / total_z as f64,
                        snap.zone_counts[1] as f64 * 100.0 / total_z as f64,
                        snap.zone_counts[2] as f64 * 100.0 / total_z as f64,
                    )
                } else {
                    "Scores every 5s after 20s".to_owned()
                };
                metric_card(ui, "Achievement", &ach_str, Some(&pct_sub));
            });

            ui.add_space(8.0);

            let avail_h = ui.available_height();
            let plot_h = ((avail_h - 48.0) / 3.0).max(110.0);

            // 1. Live PPG waveform
            ui.label("Live PPG Pulse Waveform");
            let ppg_pts: PlotPoints = snap.ppg_wave.iter().copied().collect();
            Plot::new("ppg_plot")
                .height(plot_h)
                .allow_drag(false)
                .allow_zoom(false)
                .show(ui, |plot_ui| {
                    plot_ui.line(
                        Line::new(ppg_pts)
                            .name("Filtered PPG")
                            .color(egui::Color32::from_rgb(255, 110, 130)),
                    );
                });

            // 2. Heart Rate / HRV trend
            ui.label("HRV Heart Rate Trend (BPM)");
            let bpm_pts: PlotPoints = snap.bpm_history.iter().copied().collect();
            Plot::new("hrv_plot")
                .height(plot_h)
                .allow_drag(false)
                .allow_zoom(false)
                .show(ui, |plot_ui| {
                    plot_ui.line(
                        Line::new(bpm_pts)
                            .name("BPM")
                            .color(egui::Color32::from_rgb(90, 195, 255)),
                    );
                });

            // 3. Power Spectrum (0.0 .. 0.4 Hz)
            ui.label("HRV Power Spectrum (0.0 – 0.4 Hz | Coherence Band ~0.1 Hz)");
            let bars: Vec<Bar> = if let Some(score) = &snap.latest_score {
                (1..SPECTRUM_BINS)
                    .map(|k| (k as f64 * BIN_HZ, score.psd[k]))
                    .filter(|(hz, _)| *hz <= 0.42)
                    .map(|(hz, power)| {
                        let color = if (0.04..=0.26).contains(&hz) {
                            egui::Color32::from_rgb(70, 210, 130)
                        } else {
                            egui::Color32::from_rgb(120, 130, 150)
                        };
                        Bar::new(hz, power).width(BIN_HZ * 0.8).fill(color)
                    })
                    .collect()
            } else {
                Vec::new()
            };

            Plot::new("psd_plot")
                .height(plot_h)
                .allow_drag(false)
                .allow_zoom(false)
                .show(ui, |plot_ui| {
                    plot_ui.bar_chart(BarChart::new(bars).name("PSD"));
                });
        });

        drop(snap);
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

fn metric_card(ui: &mut egui::Ui, title: &str, value: &str, subtitle: Option<&str>) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.small(title);
                ui.heading(value);
                if let Some(sub) = subtitle {
                    ui.small(sub);
                }
            });
        });
}

fn colored_metric_card(ui: &mut egui::Ui, title: &str, value: &str, color: egui::Color32) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.small(title);
                ui.colored_label(color, egui::RichText::new(value).heading().strong());
                ui.small("Red / Blue / Green");
            });
        });
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 720.0])
            .with_title("emWave RS — HeartMath Biofeedback"),
        ..Default::default()
    };

    eframe::run_native(
        "emWave RS",
        options,
        Box::new(|cc| Ok(Box::new(EmWaveApp::new(cc)))),
    )
}
