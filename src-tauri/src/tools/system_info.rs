//! `system_info` tool: "سیستمم چطوره؟" — CPU and RAM use, free disk space, battery.
//!
//! CPU, RAM and disks come from `sysinfo` (Windows, Linux and macOS). It has no battery API, so the battery
//! is read here: `GetSystemPowerStatus` on Windows, `/sys/class/power_supply` on Linux, unknown elsewhere.
//! CPU use is the difference between two samples, so one `System` is kept and sampled twice per call.

use super::{ToolCtx, ToolOutput};
use serde_json::{json, Value};
use std::{sync::Mutex, time::Duration};
use sysinfo::{Disks, System};

/// Disks listed at most (the biggest fixed ones).
const MAX_DISKS: usize = 4;

pub fn schema() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "system_info",
            "description": "The user's PC right now: CPU and RAM use, free disk space, battery.",
            "parameters": { "type": "object", "properties": {} }
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub plugged_in: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiskInfo {
    pub mount: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub cpu_percent: f32,
    pub cpu_name: Option<String>,
    pub threads: usize,
    pub ram_used: u64,
    pub ram_total: u64,
    pub disks: Vec<DiskInfo>,
    pub battery: Option<Battery>,
}

#[derive(Default)]
pub struct Sampler {
    /// Created on first use (`None` inside until then, or if the platform isn't supported).
    sys: Mutex<Option<System>>,
}

impl Sampler {
    fn with<T>(&self, f: impl FnOnce(&mut System) -> T) -> Option<T> {
        let mut guard = self.sys.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = System::new().ok();
        }
        guard.as_mut().map(f)
    }

    pub async fn run(&self, ctx: &ToolCtx) -> ToolOutput {
        if self.with(|s| s.refresh_cpu_all()).is_none() {
            return ToolOutput::err("system information isn't available on this system");
        }
        tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(250))).await;
        let Some(mut snap) = self.with(|s| {
            s.refresh_cpu_all();
            s.refresh_memory();
            let cpus = s.cpus();
            Snapshot {
                cpu_percent: s.global_cpu_usage(),
                cpu_name: cpus.first().map(|c| c.brand().trim().to_string()).filter(|b| !b.is_empty()),
                threads: cpus.len(),
                ram_used: s.total_memory().saturating_sub(s.available_memory()),
                ram_total: s.total_memory(),
                disks: Vec::new(),
                battery: None,
            }
        }) else {
            return ToolOutput::err("system information isn't available on this system");
        };
        snap.disks = disks();
        snap.battery = battery();
        let info = json!({
            "cpu": snap.cpu_percent.round(),
            "ram": percent(snap.ram_used, snap.ram_total),
            "battery": snap.battery.map(|b| b.percent),
        });
        ToolOutput::ok(json!({ "ok": true, "status": describe(&snap, ctx.compact) }), info)
    }
}

fn percent(part: u64, total: u64) -> u64 {
    if total == 0 {
        0
    } else {
        ((part as f64 / total as f64) * 100.0).round() as u64
    }
}

fn gb(bytes: u64) -> String {
    let g = bytes as f64 / 1_073_741_824.0;
    if g >= 100.0 {
        format!("{g:.0}")
    } else {
        format!("{g:.1}")
    }
}

/// Fixed disks, biggest first (removable drives and duplicates left out).
fn disks() -> Vec<DiskInfo> {
    let Ok(list) = Disks::new_with_refreshed_list() else { return Vec::new() };
    let mut out: Vec<DiskInfo> = Vec::new();
    for d in list.iter() {
        if d.is_removable() || d.total_space() == 0 {
            continue;
        }
        let mount = d.mount_point().display().to_string();
        if out.iter().any(|o| o.mount == mount) {
            continue;
        }
        out.push(DiskInfo { mount, free: d.available_space(), total: d.total_space() });
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.total));
    out.truncate(MAX_DISKS);
    out
}

/// One line for the model, e.g. "CPU 12% (Intel Core i7, 8 threads) · RAM 9.1 of 15.8 GB used (58%) ·
/// disk C:\ 120 of 476 GB free · battery 80%, plugged in". Compact mode leaves out the CPU name.
pub fn describe(s: &Snapshot, compact: bool) -> String {
    let mut parts = Vec::new();
    let cpu = format!("CPU {:.0}%", s.cpu_percent.clamp(0.0, 100.0));
    parts.push(match (&s.cpu_name, compact) {
        (Some(name), false) => format!("{cpu} ({name}, {} threads)", s.threads),
        _ => cpu,
    });
    if s.ram_total > 0 {
        parts.push(format!("RAM {} of {} GB used ({}%)", gb(s.ram_used), gb(s.ram_total), percent(s.ram_used, s.ram_total)));
    }
    for d in &s.disks {
        parts.push(format!("disk {} {} of {} GB free", d.mount, gb(d.free), gb(d.total)));
    }
    parts.push(match s.battery {
        Some(b) => format!("battery {}%{}", b.percent, if b.plugged_in { ", plugged in" } else { ", on battery" }),
        None => "no battery (desktop PC or unknown)".to_string(),
    });
    parts.join(" · ")
}

#[cfg(windows)]
fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the function only fills the struct we pass.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // BatteryFlag 128 = no system battery, 255 = unknown; BatteryLifePercent 255 = unknown.
    if status.BatteryFlag & 128 != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: status.BatteryLifePercent, plugged_in: status.ACLineStatus == 1 })
}

#[cfg(target_os = "linux")]
fn battery() -> Option<Battery> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in dir.flatten() {
        let path = entry.path();
        let kind = std::fs::read_to_string(path.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let Some(percent) = std::fs::read_to_string(path.join("capacity")).ok().and_then(|c| c.trim().parse::<u8>().ok()) else {
            continue;
        };
        let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
        let plugged_in = matches!(status.trim(), "Charging" | "Full" | "Not charging");
        return Some(Battery { percent: percent.min(100), plugged_in });
    }
    None
}

#[cfg(not(any(windows, target_os = "linux")))]
fn battery() -> Option<Battery> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        Snapshot {
            cpu_percent: 12.4,
            cpu_name: Some("Intel Core i7-1165G7".into()),
            threads: 8,
            ram_used: 9_771_000_000,
            ram_total: 17_000_000_000,
            disks: vec![DiskInfo { mount: "C:\\".into(), free: 128_849_018_880, total: 511_101_108_224 }],
            battery: Some(Battery { percent: 80, plugged_in: true }),
        }
    }

    #[test]
    fn describes_the_status_in_one_line() {
        assert_eq!(
            describe(&snap(), false),
            "CPU 12% (Intel Core i7-1165G7, 8 threads) · RAM 9.1 of 15.8 GB used (57%) · disk C:\\ 120 of 476 GB free · battery 80%, plugged in"
        );
        let compact = describe(&Snapshot { battery: None, ..snap() }, true);
        assert!(compact.starts_with("CPU 12% · RAM"), "{compact}");
        assert!(compact.ends_with("no battery (desktop PC or unknown)"));
        assert!(compact.chars().count() <= super::super::RESULT_CHARS_COMPACT);
    }

    #[tokio::test]
    async fn samples_this_machine() {
        // Whatever machine runs the tests: it must not fail or panic, and the numbers must be sane.
        let s = Sampler::default();
        let ctx = super::super::ToolCtx {
            clock: crate::chat::Clock { local: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(), ts_ms: 0 },
            compact: false,
        };
        let out = s.run(&ctx).await;
        if out.ok {
            let cpu = out.info["cpu"].as_f64().unwrap();
            assert!((0.0..=100.0).contains(&cpu), "{cpu}");
            assert!(out.content.contains("RAM"), "{}", out.content);
        }
    }
}
