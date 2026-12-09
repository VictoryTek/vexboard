use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::broadcast;

/// A snapshot of system-level metrics.
#[derive(Debug, Clone, Serialize)]
pub struct SystemSnapshot {
    pub cpu_percent: f64,
    pub memory_total_kb: u64,
    pub memory_used_kb: u64,
    pub memory_percent: f64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    /// Average rates since the previous broadcast; `None` without a previous sample.
    pub net_rx_bytes_per_sec: Option<u64>,
    pub net_tx_bytes_per_sec: Option<u64>,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub disk_free_kb: u64,
    pub disk_total_kb: u64,
}

/// Read a single snapshot of current system metrics from /proc.
pub async fn read_snapshot() -> anyhow::Result<SystemSnapshot> {
    let cpu = read_cpu_percent().await?;
    let (mem_total, mem_used) = read_memory().await?;
    let (net_rx, net_tx) = read_network().await?;
    let (disk_r, disk_w) = read_disk().await?;
    let (disk_free, disk_total) = read_disk_space();

    let mem_percent = if mem_total > 0 {
        (mem_used as f64 / mem_total as f64) * 100.0
    } else {
        0.0
    };

    Ok(SystemSnapshot {
        cpu_percent: cpu,
        memory_total_kb: mem_total,
        memory_used_kb: mem_used,
        memory_percent: mem_percent,
        net_rx_bytes: net_rx,
        net_tx_bytes: net_tx,
        net_rx_bytes_per_sec: None,
        net_tx_bytes_per_sec: None,
        disk_read_bytes: disk_r,
        disk_write_bytes: disk_w,
        disk_free_kb: disk_free,
        disk_total_kb: disk_total,
    })
}

/// Read available and total disk space for the root filesystem via statvfs.
#[cfg(unix)]
fn read_disk_space() -> (u64, u64) {
    use std::ffi::CString;
    let Ok(path) = CString::new("/") else {
        return (0, 0);
    };
    // SAFETY: path is a valid C string, stat is fully initialised via zeroed().
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::statvfs(path.as_ptr(), &mut stat) };
    if ret != 0 {
        return (0, 0);
    }
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let free_kb = (stat.f_bavail as u64).saturating_mul(block_size) / 1024;
    let total_kb = (stat.f_blocks as u64).saturating_mul(block_size) / 1024;
    (free_kb, total_kb)
}

#[cfg(not(unix))]
fn read_disk_space() -> (u64, u64) {
    (0, 0)
}

/// Background loop that reads system metrics and broadcasts them at the configured interval.
#[tracing::instrument(skip_all)]
pub async fn metrics_loop(tx: broadcast::Sender<SystemSnapshot>, interval_ms: u64) {
    let interval = Duration::from_millis(interval_ms);
    tracing::info!(?interval, "Starting system metrics broadcast loop");

    let mut previous: Option<(Instant, u64, u64)> = None;

    loop {
        match read_snapshot().await {
            Ok(mut snapshot) => {
                let now = Instant::now();
                if let Some((then, rx, tx)) = previous {
                    let elapsed = now - then;
                    snapshot.net_rx_bytes_per_sec =
                        Some(bytes_per_sec(rx, snapshot.net_rx_bytes, elapsed));
                    snapshot.net_tx_bytes_per_sec =
                        Some(bytes_per_sec(tx, snapshot.net_tx_bytes, elapsed));
                }
                previous = Some((now, snapshot.net_rx_bytes, snapshot.net_tx_bytes));
                let _ = tx.send(snapshot);
            }
            Err(e) => {
                tracing::warn!("Failed to read system metrics: {e}");
            }
        }
        tokio::time::sleep(interval).await;
    }
}

/// Average rate between two readings of a byte counter. A counter that went
/// backwards (reset, interface removed) reads as zero.
fn bytes_per_sec(previous: u64, current: u64, elapsed: Duration) -> u64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 {
        return 0;
    }
    (current.saturating_sub(previous) as f64 / secs) as u64
}

/// Read CPU utilization by sampling /proc/stat twice with a 1-second delay.
async fn read_cpu_percent() -> anyhow::Result<f64> {
    let stat1 = tokio::fs::read_to_string("/proc/stat").await?;
    let (idle1, total1) = parse_cpu_line(&stat1)?;

    tokio::time::sleep(Duration::from_millis(250)).await;

    let stat2 = tokio::fs::read_to_string("/proc/stat").await?;
    let (idle2, total2) = parse_cpu_line(&stat2)?;

    let idle_delta = idle2.saturating_sub(idle1) as f64;
    let total_delta = total2.saturating_sub(total1) as f64;

    if total_delta == 0.0 {
        return Ok(0.0);
    }

    Ok(((total_delta - idle_delta) / total_delta) * 100.0)
}

fn parse_cpu_line(stat: &str) -> anyhow::Result<(u64, u64)> {
    let line = stat
        .lines()
        .find(|l| l.starts_with("cpu "))
        .ok_or_else(|| anyhow::anyhow!("No cpu line in /proc/stat"))?;

    let parts: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        // user..steal; the guest fields that follow are already in user and nice
        .take(8)
        .filter_map(|s| s.parse().ok())
        .collect();

    if parts.len() < 4 {
        return Err(anyhow::anyhow!("Unexpected /proc/stat format"));
    }

    // idle + iowait: waiting on disk is not CPU work
    let idle = parts[3] + parts.get(4).copied().unwrap_or(0);
    let total: u64 = parts.iter().sum();

    Ok((idle, total))
}

/// Read memory info from /proc/meminfo and, if ZFS is loaded, its ARC statistics.
async fn read_memory() -> anyhow::Result<(u64, u64)> {
    let meminfo = tokio::fs::read_to_string("/proc/meminfo").await?;
    // In LXC, meminfo is the container's but arcstats is the host's.
    let mountinfo = tokio::fs::read_to_string("/proc/self/mountinfo")
        .await
        .unwrap_or_default();
    let arcstats = if meminfo_is_virtualized(&mountinfo) {
        None
    } else {
        tokio::fs::read_to_string("/proc/spl/kstat/zfs/arcstats")
            .await
            .ok()
    };
    parse_memory(&meminfo, arcstats.as_deref())
}

/// True when lxcfs is mounted over /proc/meminfo.
fn meminfo_is_virtualized(mountinfo: &str) -> bool {
    // The fifth field of a mountinfo line is the mount point.
    mountinfo
        .lines()
        .any(|l| l.split_whitespace().nth(4) == Some("/proc/meminfo"))
}

/// Return (total, used) memory in KiB.
fn parse_memory(meminfo: &str, arcstats: Option<&str>) -> anyhow::Result<(u64, u64)> {
    let mut total = 0u64;
    let mut available = 0u64;

    for line in meminfo.lines() {
        if line.starts_with("MemTotal:") {
            total = parse_meminfo_value(line)?;
        } else if line.starts_with("MemAvailable:") {
            available = parse_meminfo_value(line)?;
        }
    }

    let mut used = total.saturating_sub(available);

    // ZFS ARC is reclaimable cache that MemAvailable does not include.
    let arc = arcstats.and_then(parse_arc_size_kb).unwrap_or(0);
    if arc < used {
        used -= arc;
    }
    Ok((total, used))
}

fn parse_arc_size_kb(arcstats: &str) -> Option<u64> {
    // Lines are `name type value`; size is in bytes.
    let line = arcstats.lines().find(|l| l.starts_with("size "))?;
    let bytes: u64 = line.split_whitespace().nth(2)?.parse().ok()?;
    Some(bytes / 1024)
}

fn parse_meminfo_value(line: &str) -> anyhow::Result<u64> {
    let val = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Invalid meminfo line: {line}"))?
        .parse::<u64>()?;
    Ok(val)
}

/// Read network I/O totals from /proc/net/dev.
async fn read_network() -> anyhow::Result<(u64, u64)> {
    let content = tokio::fs::read_to_string("/proc/net/dev").await?;
    Ok(parse_net_dev(&content, |name| {
        std::path::Path::new("/sys/class/net")
            .join(name)
            .join("device")
            .exists()
    }))
}

/// Sum (rx, tx) byte counters across physical interfaces, so traffic is not
/// counted again on bridges, taps and veths. A container sees no physical
/// interface, so there every non-loopback interface is counted.
fn parse_net_dev(content: &str, is_physical: impl Fn(&str) -> bool) -> (u64, u64) {
    let mut all = (0u64, 0u64);
    let mut physical: Option<(u64, u64)> = None;

    for line in content.lines().skip(2) {
        // Skip header lines
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 10 {
            continue;
        }
        let Some(name) = parts[0].strip_suffix(':') else {
            continue;
        };
        // Skip loopback
        if name == "lo" {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (parts[1].parse::<u64>(), parts[9].parse::<u64>()) {
            all = (all.0 + rx, all.1 + tx);
            if is_physical(name) {
                let sum = physical.get_or_insert((0, 0));
                *sum = (sum.0 + rx, sum.1 + tx);
            }
        }
    }

    physical.unwrap_or(all)
}

/// Read disk I/O from /proc/diskstats.
async fn read_disk() -> anyhow::Result<(u64, u64)> {
    let content = tokio::fs::read_to_string("/proc/diskstats").await?;
    let mut read_sectors = 0u64;
    let mut write_sectors = 0u64;

    // /sys/block only lists whole/top-level block devices; partitions live
    // nested under their parent (e.g. /sys/block/sda/sda1), so this covers
    // every device family (sd*, vd*, xvd*, nvme*n*, mmcblk*, md*, dm-*)
    // without hardcoding per-family name patterns.
    let mut whole_disks = std::collections::HashSet::new();
    if let Ok(mut entries) = tokio::fs::read_dir("/sys/block").await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if let Some(name) = entry.file_name().to_str() {
                whole_disks.insert(name.to_string());
            }
        }
    }

    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 14 {
            continue;
        }
        let name = parts[2];
        if !whole_disks.contains(name) {
            continue;
        }

        if let (Ok(r), Ok(w)) = (parts[5].parse::<u64>(), parts[9].parse::<u64>()) {
            read_sectors += r;
            write_sectors += w;
        }
    }

    // Sectors are typically 512 bytes
    Ok((read_sectors * 512, write_sectors * 512))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMINFO: &str = "MemTotal: 32000000 kB\nMemFree: 3000000 kB\nMemAvailable: 6000000 kB\n";

    /// arcstats reporting an ARC of `kib` KiB.
    fn arcstats(kib: u64) -> String {
        format!("name type data\nc_max 4 99\nsize 4 {}\n", kib * 1024)
    }

    #[test]
    fn memory_without_zfs() {
        assert_eq!(
            parse_memory(MEMINFO, None).unwrap(),
            (32_000_000, 26_000_000)
        );
    }

    #[test]
    fn memory_excludes_zfs_arc() {
        let arc = arcstats(11_000_000);
        assert_eq!(
            parse_memory(MEMINFO, Some(&arc)).unwrap(),
            (32_000_000, 15_000_000)
        );
    }

    #[test]
    fn memory_ignores_arc_larger_than_used() {
        let arc = arcstats(27_000_000);
        assert_eq!(
            parse_memory(MEMINFO, Some(&arc)).unwrap(),
            (32_000_000, 26_000_000)
        );
    }

    #[test]
    fn meminfo_virtualized_only_under_lxcfs() {
        let host = "23 28 0:21 / /proc rw - proc proc rw\n";
        let lxc = "90 23 0:50 /proc/meminfo /proc/meminfo rw - fuse.lxcfs lxcfs rw\n";
        assert!(!meminfo_is_virtualized(host));
        assert!(meminfo_is_virtualized(&format!("{host}{lxc}")));
    }

    #[test]
    fn cpu_counts_guest_once_and_iowait_as_idle() {
        // user nice system idle iowait irq softirq steal guest guest_nice
        let stat = "cpu  100 10 50 800 40 0 0 0 60 5\n";
        assert_eq!(parse_cpu_line(stat).unwrap(), (840, 1000));
    }

    const NET_DEV: &str = "h1\nh2\n\
        lo: 5 0 0 0 0 0 0 0 5 0\n\
        eno1: 100 0 0 0 0 0 0 0 200 0\n\
        vmbr0: 90 0 0 0 0 0 0 0 190 0\n\
        tap1i0: 30 0 0 0 0 0 0 0 40 0\n";

    #[test]
    fn network_rate_is_per_second_and_never_negative() {
        let two = Duration::from_secs(2);
        assert_eq!(bytes_per_sec(1000, 5000, two), 2000);
        assert_eq!(bytes_per_sec(5000, 1000, two), 0);
    }

    #[test]
    fn network_counts_physical_interfaces_only() {
        assert_eq!(parse_net_dev(NET_DEV, |n| n == "eno1"), (100, 200));
    }

    #[test]
    fn network_falls_back_when_no_physical_interface() {
        assert_eq!(parse_net_dev(NET_DEV, |_| false), (220, 430));
    }
}
