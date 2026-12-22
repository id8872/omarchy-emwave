//! Linux `/dev/hidraw*` USB HID driver for the HeartMath emWave Pulse Sensor (`0e30:0002`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::calc::CoherenceZone;

pub const HEARTMATH_VID: u16 = 0x0E30;
pub const HEARTMATH_PID: u16 = 0x0002;

/// Parsed 8-byte USB HID input report (`0x01`, `seq`, 6 × `u8` PPG samples).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PpgPacket {
    pub sequence: u8,
    pub samples: [u8; 6],
}

/// LED color commands reverse-engineered from `EmSensor::setSensorScore` (`FUN_180005c40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedColor {
    Red,
    Blue,
    Green,
}

impl From<CoherenceZone> for LedColor {
    fn from(zone: CoherenceZone) -> Self {
        match zone {
            CoherenceZone::Red => LedColor::Red,
            CoherenceZone::Blue => LedColor::Blue,
            CoherenceZone::Green => LedColor::Green,
        }
    }
}

impl LedColor {
    /// 8-bit HSV Hue byte used by `emDesktopSensor.dll` (`0x00` Red, `0x55` Green, `0xAA` Blue).
    pub fn hue_byte(self) -> u8 {
        match self {
            LedColor::Red => 0x00,
            LedColor::Green => 0x55,
            LedColor::Blue => 0xAA,
        }
    }

    /// Builds the 8-byte HID Output report payload (without Windows Report ID prefix).
    pub fn output_report(self, brightness: u8) -> [u8; 8] {
        [0x00, self.hue_byte(), brightness, 0x00, 0x00, 0x00, 0x00, 0x00]
    }
}

/// Handle to a connected HeartMath emWave USB HID sensor on Linux (`/dev/hidraw*`).
pub struct EmWaveSensor {
    path: PathBuf,
    file: File,
    last_seq: Option<u8>,
}

impl EmWaveSensor {
    /// Auto-discovers the first `/dev/hidraw*` matching `VID 0x0E30` / `PID 0x0002`.
    pub fn find_device_path() -> io::Result<Option<PathBuf>> {
        let sys_dir = Path::new("/sys/class/hidraw");
        if !sys_dir.exists() {
            return Ok(None);
        }

        let target_id = format!("HID_ID=0003:{:08X}:{:08X}", HEARTMATH_VID, HEARTMATH_PID);

        let mut entries: Vec<_> = fs::read_dir(sys_dir)?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let uevent_path = entry.path().join("device/uevent");
            if let Ok(contents) = fs::read_to_string(&uevent_path) {
                if contents.lines().any(|line| line.eq_ignore_ascii_case(&target_id)) {
                    let dev_path = Path::new("/dev").join(entry.file_name());
                    return Ok(Some(dev_path));
                }
            }
        }

        Ok(None)
    }

    /// Opens the auto-discovered HeartMath USB HID sensor.
    pub fn open_first() -> io::Result<Self> {
        let path = Self::find_device_path()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "HeartMath emWave USB sensor (0e30:0002) not found in /sys/class/hidraw",
            )
        })?;
        Self::open_path(path)
    }

    /// Opens a specific `/dev/hidraw*` path.
    pub fn open_path(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let file = OpenOptions::new().read(true).write(true).open(&path)?;
        Ok(Self {
            path,
            file,
            last_seq: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the next valid, non-duplicate 8-byte PPG packet from the sensor.
    pub fn read_packet(&mut self) -> io::Result<PpgPacket> {
        let mut buf = [0u8; 8];
        loop {
            let n = self.file.read(&mut buf)?;
            if n < 8 {
                continue;
            }
            if buf[0] != 0x01 {
                continue;
            }
            let seq = buf[1];
            if self.last_seq == Some(seq) {
                continue;
            }
            self.last_seq = Some(seq);
            return Ok(PpgPacket {
                sequence: seq,
                samples: [buf[2], buf[3], buf[4], buf[5], buf[6], buf[7]],
            });
        }
    }

    /// Sends an 8-byte LED color output report to the sensor (default brightness 200 = `0xC8`).
    pub fn set_led(&mut self, color: LedColor) -> io::Result<()> {
        let report = color.output_report(200);
        self.file.write_all(&report)?;
        Ok(())
    }
}
