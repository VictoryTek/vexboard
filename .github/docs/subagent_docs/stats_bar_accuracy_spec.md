# Stats bar accuracy

## Current state / problem
- RAM = MemTotal - MemAvailable; counts ZFS ARC as used (vexmox: 80% shown, 46% without ARC).
- CPU sums every /proc/stat field: guest/guest_nice counted twice (already in user/nice), iowait counted busy.
- IN/OUT are totals since boot over every non-lo interface (bridges, taps, veths double count).
- Order is CPU, RAM, IN, OUT, DISK.

## Solution (metrics/system.rs, components/metric_bar.rs)
- Used RAM: subtract `size` from /proc/spl/kstat/zfs/arcstats when present and smaller than used (as Beszel does).
  Skipped when lxcfs is mounted over /proc/meminfo (LXC): that ARC belongs to the host.
- CPU: total = first 8 fields (user..steal); idle = idle + iowait.
- Net: count interfaces having /sys/class/net/<if>/device; if none (container netns), all non-lo.
- New snapshot fields net_rx_bytes_per_sec / net_tx_bytes_per_sec: average since previous broadcast tick,
  null on first tick and on /snapshot. UI shows rate, "—" when null.
- Order: CPU, RAM, DISK, IN, OUT. DISK stays root filesystem only.

## Dependencies / config
None.

## Risks
Counter reset or interface removal: saturating subtraction.

## Verification
cargo fmt --check, clippy --workspace -D warnings, test -p vexboard-server, release build of vexboard-server, preflight.
