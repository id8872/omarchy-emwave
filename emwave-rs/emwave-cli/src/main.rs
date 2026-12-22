use std::env;
use std::f64::consts::PI;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use emwave_core::{ChallengeLevel, CoherenceZone, EmWaveSensor, HmCalc, HmPpg, LedColor};

fn emit_json(line: &str) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn zone_name(zone: CoherenceZone) -> &'static str {
    match zone {
        CoherenceZone::Red => "red",
        CoherenceZone::Blue => "blue",
        CoherenceZone::Green => "green",
    }
}

fn main() {
    let mut level = ChallengeLevel::Medium;
    let mut duration_secs: Option<u64> = None;
    let mut enable_led = true;
    let mut json_mode = false;
    let mut demo_mode = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--level" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<u8>().ok()) {
                    if let Some(l) = ChallengeLevel::from_u8(v) {
                        level = l;
                    }
                }
            }
            "--duration" => {
                duration_secs = args.next().and_then(|s| s.parse::<u64>().ok());
            }
            "--no-led" => enable_led = false,
            "--json" => json_mode = true,
            "--demo" => demo_mode = true,
            "--help" | "-h" => {
                println!(
                    "Usage: emwave-cli [--level 1..4] [--duration SECS] [--no-led] [--json] [--demo]"
                );
                return;
            }
            _ => {}
        }
    }

    let mut ppg = HmPpg::default_emwave();
    let mut calc = HmCalc::new(level);
    let start = Instant::now();
    let mut pkt_count = 0u64;

    if demo_mode {
        if json_mode {
            emit_json(r#"{"type":"status","connected":true,"device":"demo"}"#);
        } else {
            println!("Running in Demo Mode (synthetic 0.1 Hz coherent PPG)...");
        }
        // Shorter warmup in demo mode so users see live zone changes quickly
        calc.set_start_score_sec(10.0);

        let mut sample_idx = 0u64;
        let sr = 390.0;
        loop {
            if let Some(limit) = duration_secs {
                if start.elapsed() >= Duration::from_secs(limit) {
                    break;
                }
            }
            let mut batch = [0u8; 6];
            for slot in &mut batch {
                let t = sample_idx as f64 / sr;
                // Slowly cycle coherence from low -> high -> medium so users can preview colors
                let phase = (t / 20.0) % 3.0;
                let hr_bpm = if phase < 1.0 {
                    65.0 + 8.0 * (2.0 * PI * 0.1 * t).sin() // coherent green
                } else if phase < 2.0 {
                    70.0 + 5.0 * (2.0 * PI * 0.1 * t).sin() + 4.0 * (2.0 * PI * 0.28 * t).sin() // blue
                } else {
                    78.0 + 6.0 * (2.0 * PI * 0.33 * t).sin() + 5.0 * (2.0 * PI * 0.04 * t).sin() // red
                };
                let val = 128.0 + 65.0 * (2.0 * PI * (hr_bpm / 60.0) * t).sin();
                *slot = val.clamp(0.0, 255.0) as u8;
                sample_idx += 1;
            }
            handle_batch(&batch, &mut ppg, &mut calc, start, json_mode, None, false);
            thread::sleep(Duration::from_millis(15));
        }
        return;
    }

    let mut sensor: Option<EmWaveSensor> = None;

    loop {
        if let Some(limit) = duration_secs {
            if start.elapsed() >= Duration::from_secs(limit) {
                if !json_mode {
                    println!("\nCompleted {limit}s capture ({pkt_count} packets).");
                }
                break;
            }
        }

        if sensor.is_none() {
            match EmWaveSensor::open_first() {
                Ok(s) => {
                    if json_mode {
                        emit_json(&format!(
                            r#"{{"type":"status","connected":true,"device":"{}"}}"#,
                            s.path().display()
                        ));
                    } else {
                        println!(
                            "Connected to HeartMath emWave sensor at {} (Challenge Level: {:?})",
                            s.path().display(),
                            level
                        );
                        println!("Place ear/finger clip on sensor. Streaming live PPG...\n");
                    }
                    sensor = Some(s);
                }
                Err(e) => {
                    if json_mode {
                        emit_json(r#"{"type":"status","connected":false,"device":""}"#);
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    } else {
                        eprintln!("Error opening HeartMath USB sensor: {e}");
                        std::process::exit(1);
                    }
                }
            }
        }

        let Some(dev) = sensor.as_mut() else {
            continue;
        };

        match dev.read_packet() {
            Ok(pkt) => {
                pkt_count += 1;
                handle_batch(
                    &pkt.samples,
                    &mut ppg,
                    &mut calc,
                    start,
                    json_mode,
                    Some(dev),
                    enable_led,
                );
            }
            Err(e) => {
                if json_mode {
                    emit_json(r#"{"type":"status","connected":false,"device":""}"#);
                    sensor = None;
                    thread::sleep(Duration::from_secs(1));
                } else {
                    eprintln!("Read error: {e}");
                    break;
                }
            }
        }
    }
}

fn handle_batch(
    samples: &[u8; 6],
    ppg: &mut HmPpg,
    calc: &mut HmCalc,
    start: Instant,
    json_mode: bool,
    mut sensor: Option<&mut EmWaveSensor>,
    enable_led: bool,
) {
    for &raw in samples {
        if let Some(beat) = ppg.collect_new_ibi(raw as i32) {
            if json_mode {
                emit_json(&format!(
                    r#"{{"type":"beat","bpm":{:.1},"ibi_ms":{},"artifact":{}}}"#,
                    beat.bpm, beat.ibi_ms, beat.is_artifact
                ));
            } else {
                let flag = if beat.is_artifact { " [artifact]" } else { "" };
                println!(
                    "[{:6.1}s] Beat: IBI = {:4} ms | BPM = {:5.1}{}",
                    start.elapsed().as_secs_f64(),
                    beat.ibi_ms,
                    beat.bpm,
                    flag
                );
            }

            if let Some(score) = calc.push_live_ibi(beat.ibi_ms as f64, beat.is_artifact) {
                if enable_led {
                    if let Some(dev) = sensor.as_deref_mut() {
                        let _ = dev.set_led(LedColor::from(score.zone));
                    }
                }

                if json_mode {
                    emit_json(&format!(
                        r#"{{"type":"score","zone":"{}","score":{:.2},"ratio":{:.3},"peak_hz":{:.3},"achievement":{:.1}}}"#,
                        zone_name(score.zone),
                        score.score,
                        score.ratio,
                        score.peak_hz,
                        score.achievement_score
                    ));
                } else {
                    let zone_str = match score.zone {
                        CoherenceZone::Red => "RED (Low)",
                        CoherenceZone::Blue => "BLUE (Medium)",
                        CoherenceZone::Green => "GREEN (High)",
                    };
                    println!(
                        "  >>> COHERENCE: {:<13} | Score = {:.2} | Ratio = {:.3} | Peak = {:.3} Hz | Achievement = {:.1}",
                        zone_str, score.score, score.ratio, score.peak_hz, score.achievement_score
                    );
                }
            }
        }
    }
}
