# Conflux architecture

Conflux is a local-first download manager. The first deliverable is a Rust
engine that binds connections to network interfaces and splits files with
dynamic HTTP ranges. The Tauri UI comes after that engine is proven.

## Goals

1. Use every selected independent network for one file.
2. Keep every live connection busy by splitting the largest remaining range.
3. Never write a file that is silently incomplete or mixed from two versions.
4. Stay small enough for an 8 GB M1 MacBook Air.

## Non-goals for the first engine

- Electron, Node.js, or a mock-backed UI
- Simulated speed numbers
- Claiming that two adapters on one router double throughput

## Process layout

```
conflux-cli          Phase 2–4 proof binary
conflux-engine       library: bind, HTTP, segments, schedule, persist
conflux-testserver   local HTTP origin with throttle and failure knobs

later:
conflux-core         queues, SQLite manager, checksums, categories
app/                 Tauri 2 + React
extension/           Chromium + Firefox
native-host/         browser bridge
```

The engine has no UI dependency. The CLI and later the Tauri commands call the
same library.

## Download path

```
probe (bound socket)
  -> validators, size, range support, file name
create part file, preallocate
spawn workers pinned to interfaces
  loop:
    acquire or split a range
    HTTP Range on that worker's interface
    token-bucket limit
    write_all_at(offset)
    checkpoint after fsync
fsync, optional SHA-256, atomic rename
```

## Interface bind

| OS | Mechanism |
| --- | --- |
| macOS | `bind(local address)` then `IP_BOUND_IF` / `IPV6_BOUND_IF` |
| Linux | `SO_BINDTODEVICE` plus source bind; source bind only if the kernel refuses |
| Windows | `IP_UNICAST_IF` / `IPV6_UNICAST_IF` plus source bind |

Each worker owns one HTTP/1.1 connection on one interface. HTTP/2 multiplexing
is off for bulk transfer so each range keeps its own congestion window.

DNS for a bound connection uses the system resolver today. A later revision
should pin DNS to the same interface where the OS allows it. Until then the
engine documents this as a residual leak surface.

## Segment table

The file `[0, total)` is a partition of segments `[start, end)`.

Each segment stores:

- `start`, `end`
- `pos`: bytes received
- `written`: bytes handed to the OS
- `owner`: worker id or none

An idle worker:

1. Takes the unowned unfinished segment with the largest remainder.
2. Otherwise splits the owned segment with the largest remainder, if both
   halves would be at least `min_split` (default 256 KiB, 4 KiB aligned).
3. Otherwise stops. It does not fetch a range another worker is already
   fetching.

A victim notices a shrunk `end` on the next chunk, writes only up to the new
end, and drops the rest of that response.

Resume restores the partition from durable `written` frontiers after validator
checks.

## Scheduler

Measurements are per interface, updated from real byte counts:

- throughput EWMA, alpha 0.25, sampled about every 250 ms
- connect latency EWMA
- failure count and last error
- consecutive refusals from the origin

Target connections for interface `i`:

```
weight_i = max(ewma_bps_i, floor) / (1 + latency_penalty_i)
share_i  = weight_i / sum(weight)
n_i      = clamp(round(share_i * budget), 1, per_interface_cap)
```

`budget` is the user connection cap (default 32), reduced when the origin
refuses extra connections.

Rules:

- A slow interface never holds a unique large tail. Idle workers on faster
  interfaces split that tail.
- If an interface disappears, its workers stop, their segments become unowned,
  and surviving interfaces take them.
- Enabling an interface mid-download adds workers up to the new share.
- Per-interface and global token buckets pause socket reads. TCP backpressure
  slows the origin.
- `429` / `503` use exponential backoff with jitter and honor `Retry-After`.
- If connections from a second public path fail while the first path still
  receives data, the origin is treated as single-path and extra interfaces are
  withdrawn for that download.
- Metered interfaces stay unused until the user consents.

Moving averages are required. A single fast sample must not steal the whole
budget.

## Reliability

- Pause stops workers, fsyncs, and writes durable segment state.
- Resume sends `If-Range` with a strong ETag, else Last-Modified.
- Size, ETag, or Last-Modified mismatch fails the resume. The engine does not
  append new bytes onto an old version.
- Completion: fsync, size check, optional SHA-256, rename part file to the
  final name.
- Filename sanitization rejects path separators, `..`, and control characters.
- Disk full returns a typed error and leaves the part file plus checkpoint.
- Logs omit cookies, Authorization, and full URLs with query secrets. Host and
  path only.

## Persistence

SQLite WAL stores jobs, validators, and durable segments. The engine also
writes a sidecar next to the part file so a CLI resume works without the
desktop database.

Checkpoint order:

1. flush positioned writes
2. `fsync` the part file
3. persist segment `written` values

A crash may lose bytes after the last fsync. It must not mark missing bytes as
present.

## Test environment

`conflux-testserver` serves a deterministic byte pattern and can set:

- size
- per-connection throttle
- first-byte delay
- range support on or off
- drop after N bytes
- max concurrent connections
- ETag / Last-Modified

Integrity tests hash the origin pattern and the written file.

Interface tests bind real sockets. If only one WAN interface exists, the test
records that dual-WAN aggregation was not exercised. Loopback can prove bind
and multi-connection segmentation. It cannot prove a WAN speedup.

## Later phases

Phase 5: Tauri 2 shell, original monochrome UI, live engine snapshots at a
UI-chosen interval (engine events stay higher frequency internally).

Phase 6: browser host, FTP/FTPS, HLS/DASH for unprotected media, optional
yt-dlp/FFmpeg subprocesses. The desktop app accepts magnet links and
`.torrent` files through librqbit. Finished torrent pieces are mapped onto
the same chunk ranges as HTTP segments. A torrent session binds to one
network device; HTTP chunk aggregation across interfaces does not apply to
torrents.

Phase 7: CPU, memory, disk, and network profiles on the M1 target; packaged
builds. Benchmarks compare single connection, multi-connection one network,
aria2, Plexo, Prism, and Conflux under the same origin. Combined networks are
reported only when two independent paths exist.

## Known limitations of the current engine

See `docs/LIMITATIONS.md`. The list is updated as measurements land.
