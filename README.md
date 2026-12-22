# omarchy-emwave

A standalone **Omarchy Shell** bar plugin and pure-Rust biofeedback suite for the **HeartMath emWave USB Pulse Sensor** (`0e30:0002`), featuring live heart rate (BPM), HRV coherence scoring, color-coded bar status, and configurable **Hyprland active window border & shadow glow** feedback.

## Features

- **Omarchy Bar Widget (`jasone.emwave`)**
  - Displays live heart rate (`♡ 68 ●`) color-coded by HRV coherence zone (**Cyan** warming up, **Red** low, **Blue** medium, **Green** high)—even when Hyprland visual effects are disabled.
  - **Left-click** opens a native `PopupCard` control panel; **right-click** toggles sensor monitoring.
- **Configurable Hyprland Feedback (Hyprland 0.57+ Lua `hl.config`)**
  - **Hyprland Border:** Tints `general.col.active_border` and `group.col.border_active` to match your live coherence zone.
  - **Hyprland Glow:** Enables and colors `decoration.shadow` around the active window with a live **Glow radius (8–40 px)** slider.
  - **Clean Restore:** Snapshots your original Hyprland border & shadow settings and restores them automatically whenever feedback is disabled or monitoring is paused.
- **Sensor Controls & Dashboard**
  - **Challenge Levels 1–4** (Low / Medium / High / Max).
  - **Physical Sensor LED Sync** (mirrors Red / Blue / Green to the USB sensor's built-in LED).
  - **Demo Mode** to preview live coherence cycling and Hyprland border/glow effects without wearing the sensor.
  - **Native Desktop GUI (`emwave-gui`)** built with `eframe`/`egui` + `egui_plot` showing live PPG waveform, HRV/BPM trend, and 0.0–0.4 Hz power spectrum.

## Requirements

- Linux with **Omarchy** and **Hyprland** (0.57+ with `hyprctl eval`)
- **Rust** toolchain (`sudo pacman -S --needed rust`) to build from source
- **HeartMath emWave USB Pulse Sensor** (`VID 0x0e30`, `PID 0x0002`) — or use **Demo Mode** without hardware

## Quick Install

```bash
git clone https://github.com/id8872/omarchy-emwave.git
cd omarchy-emwave
./install.sh
```

`install.sh` builds `emwave-cli` and `emwave-gui` in release mode, bundles them into a self-contained plugin at `~/.config/omarchy/plugins/jasone.emwave/`, validates the plugin, enables it, and adds it to the right section of your Omarchy bar.

### Optional: udev rule for non-root `/dev/hidraw*` access

If your system restricts `/dev/hidraw*` permissions for the sensor, add `/etc/udev/rules.d/99-heartmath-emwave.rules`:

```udev
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="0e30", ATTRS{idProduct}=="0002", MODE="0666"
```

Then reload udev rules:

```bash
sudo udevadm control --reload-rules && sudo udevadm trigger
```

## Project Structure

```text
├── emwave-rs/
│   ├── emwave-core/   # Pure-Rust USB HID driver, PPG-to-IBI detector, 128-pt FFT HRV coherence engine
│   ├── emwave-cli/    # Streaming CLI (--json NDJSON mode + --demo mode)
│   └── emwave-gui/    # Native egui/eframe biofeedback dashboard
├── plugin/
│   ├── manifest.json
│   ├── BarWidget.qml
│   ├── hypr-feedback.sh
│   └── i18n/en.json
└── install.sh
```

## License

MIT — see [LICENSE](LICENSE).

*HeartMath and emWave are trademarks of Quantum Intech, Inc. This is an independent, clean-room open-source project and is not affiliated with or endorsed by HeartMath.*
