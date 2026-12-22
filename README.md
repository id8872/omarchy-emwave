# emWave HRV (Omarchy Plugin)

> **Intended Audience / Hardware Requirement:** This plugin is built specifically for users who own a **HeartMath emWave USB Pulse Sensor** (`VID 0x0e30`, `PID 0x0002`). It also includes a built-in **Demo Mode** if you want to preview the bar widget and Hyprland feedback without the physical sensor.

A standalone **Omarchy Shell** bar plugin (`io.github.id8872.emwave`) and pure-Rust biofeedback suite featuring live heart rate (BPM), HRV coherence scoring, color-coded bar status, and opt-in **Hyprland active window border & shadow glow** feedback.

![emWave HRV Bar Widget Preview](preview.png)

## Features

- **Color-Coded Omarchy Bar Widget (`io.github.id8872.emwave`)**
  - Displays live heart rate (`♡ 68 ●`) color-coded by HRV coherence zone (**Cyan** warming up, **Red** low, **Blue** medium, **Green** high)—even when Hyprland visual effects are turned off.
  - **Left-click** opens a native `PopupCard` control panel; **right-click** toggles sensor monitoring.
- **Opt-In Hyprland Feedback (Hyprland 0.57+ Lua `hl.config`)**
  - **Hyprland Border:** Tints `general.col.active_border` and `group.col.border_active` at runtime to match your live coherence zone.
  - **Hyprland Glow:** Enables and colors `decoration.shadow` around the active window with a live **Glow radius (8–40 px)** slider.
  - **Non-destructive:** Does not modify any Hyprland config files on disk; snapshots your active runtime border/shadow settings and restores them automatically whenever feedback is turned off or monitoring is paused.
- **Sensor Controls & Native Rust Dashboard**
  - **Challenge Levels 1–4** (Low / Medium / High / Max).
  - **Physical Sensor LED Sync** (mirrors Red / Blue / Green to the USB sensor's built-in LED).
  - **Demo Mode** to simulate coherent HRV without wearing the clip.
  - **Native Desktop GUI (`emwave-gui`)** built with `eframe`/`egui` + `egui_plot` showing live PPG waveform, HRV/BPM trend, and 0.0–0.4 Hz power spectrum.

## External Dependencies

- **Omarchy** (`omarchy-shell` / Quickshell) and **Hyprland 0.57+** (`hyprctl eval`)
- **Rust toolchain** (`sudo pacman -S --needed rust`) to compile the bundled `emwave-cli` and `emwave-gui` binaries from source
- **HeartMath emWave USB Pulse Sensor** (`VID 0x0e30`, `PID 0x0002`) for live readings (optional if using Demo Mode)

## Installation

### 1. Install the plugin via Omarchy CLI

```bash
omarchy plugin add https://github.com/id8872/omarchy-emwave --enable
```

### 2. Build the Rust sensor binaries

Because this repository ships clean Rust source (no precompiled binaries), compile the local `emwave-cli` and `emwave-gui` binaries once inside the installed plugin directory:

```bash
cd ~/.config/omarchy/plugins/io.github.id8872.emwave
./install.sh
omarchy bar put io.github.id8872.emwave --section right
omarchy-shell shell reloadPlugins
```

### Optional: udev rule for non-root `/dev/hidraw*` access

If your system restricts `/dev/hidraw*` permissions for the USB sensor, create `/etc/udev/rules.d/99-heartmath-emwave.rules`:

```udev
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="0e30", ATTRS{idProduct}=="0002", MODE="0666"
```

Then reload udev rules:

```bash
sudo udevadm control --reload-rules && sudo udevadm trigger
```

## Removal

1. If Hyprland border/glow feedback is currently active, pause monitoring in the popup (or run `~/.config/omarchy/plugins/io.github.id8872.emwave/hypr-feedback.sh restore`) to restore your original border/shadow state.
2. Remove the plugin with Omarchy:

```bash
omarchy plugin remove io.github.id8872.emwave
```

3. Optionally remove saved plugin settings and cache:

```bash
rm -f ~/.config/omarchy/emwave-settings.json
rm -rf ~/.cache/omarchy-emwave
```

## Project Structure

```text
├── manifest.json          # Omarchy plugin manifest (io.github.id8872.emwave)
├── BarWidget.qml          # Omarchy bar widget + PopupCard controls
├── hypr-feedback.sh       # Runtime Hyprland hl.config border/glow helper
├── i18n/en.json           # Translations catalog
├── preview.png            # Marketplace preview image
├── install.sh             # Builds emwave-cli and emwave-gui into bin/
└── emwave-rs/
    ├── emwave-core/       # Pure-Rust USB HID driver, PPG detector, 128-pt FFT coherence engine
    ├── emwave-cli/        # NDJSON streaming daemon + demo mode
    └── emwave-gui/        # Native egui/eframe biofeedback dashboard
```

## License

MIT — see [LICENSE](LICENSE).

*HeartMath and emWave are trademarks of Quantum Intech, Inc. This is an independent, clean-room open-source project and is not affiliated with or endorsed by HeartMath.*
