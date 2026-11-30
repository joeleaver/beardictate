//! The computer: what a "GPU acceleration doesn't work" report needs first.

use serde_json::json;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::{drivers, os_build};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{drivers, os_build};

/// The day of a Windows FILETIME (100 ns since 1601), as `2024-06-21`.
#[cfg(any(windows, test))]
fn day(filetime: u64) -> String {
    // Civil from days, with the era counted from 0000-03-01 (1601-01-01 is
    // 584_694 days after it).
    let days = filetime / (24 * 3600 * 10_000_000) + 584_694;
    let (era, of_era) = (days / 146_097, days % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let date = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{date:02}")
}

/// Records the `system` event: the OS, processor, memory, the build's
/// features, and every device llama.cpp finds (loading its backends, as a
/// cleanup model's first load would).
pub fn record_system() {
    std::thread::Builder::new()
        .name("bd-telemetry-system".into())
        .spawn(|| {
            let sys = sysinfo::System::new_with_specifics(
                sysinfo::RefreshKind::nothing()
                    .with_memory(sysinfo::MemoryRefreshKind::nothing().with_ram())
                    .with_cpu(sysinfo::CpuRefreshKind::nothing()),
            );
            let cpu = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
            let backend = bd_cleanup::shared_backend().err().map(|e| e.to_string());
            let gpus: Vec<_> = bd_cleanup::devices()
                .into_iter()
                .map(|d| json!({"name": d.name, "description": d.description, "backend": d.backend, "free_mb": d.free_mb, "total_mb": d.total_mb}))
                .collect();
            let mut features = Vec::new();
            for (on, name) in [
                (cfg!(feature = "vulkan"), "vulkan"),
                (cfg!(feature = "vulkan-dl"), "vulkan-dl"),
                (cfg!(feature = "pipewire"), "pipewire"),
                (cfg!(feature = "nemotron-hotwords"), "nemotron-hotwords"),
            ] {
                if on {
                    features.push(name);
                }
            }
            super::record("system", None, || {
                json!({
                    "os_version": sysinfo::System::long_os_version(),
                    "os_build": os_build(),
                    "drivers": drivers(),
                    "arch": std::env::consts::ARCH,
                    "cpu": cpu,
                    "cores": sys.cpus().len(),
                    "ram_mb": sys.total_memory() >> 20,
                    "features": features,
                    "gpus": gpus,
                    "llama_backend_error": backend,
                })
            });
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::day;

    const DAY: u64 = 24 * 3600 * 10_000_000;

    #[test]
    fn a_drivers_date_is_read() {
        assert_eq!(day(0), "1601-01-01");
        // Windows' own drivers' date, 2006-06-21.
        assert_eq!(day(127_953_216_000_000_000), "2006-06-21");
        // The Unix epoch, and a leap day.
        assert_eq!(day(116_444_736_000_000_000), "1970-01-01");
        assert_eq!(day(116_444_736_000_000_000 + 19_782 * DAY), "2024-02-29");
        assert_eq!(day(116_444_736_000_000_000 + 19_783 * DAY + DAY - 1), "2024-03-01");
    }
}
