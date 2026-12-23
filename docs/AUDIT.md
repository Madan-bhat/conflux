# Repository audit

Date: 2026-12-22

This audit covers the two reference repositories named in the project brief.
Clones were inspected at:

- Plexo `main` (`anmolkapil/plexo`)
- Prism `main` (`FortoGraphy/prism-download-manager`)

## Licenses

| Project | License | Reuse |
| --- | --- | --- |
| Plexo | MIT, copyright 2026 Anmol Kapil | Legal to reuse with the copyright and permission notices. |
| Prism | MIT, copyright 2026 Jan Sechovec and Prism contributors | Legal to reuse with the copyright and permission notices. |
| Prism bundled tools | yt-dlp Unlicense; FFmpeg GPL/LGPL as a separate process; Inter/JetBrains Mono OFL | Later media work must keep those notices. FFmpeg must stay a separate process. |

Conflux is MIT. The first implementation is original Rust so we do not mix
Electron/Node code into a Tauri runtime, and so we do not ship a silent fork of
either product.

## Plexo

### What it is

Electron + React + TypeScript desktop app. Node.js is the production runtime.
The download engine lives in `src/main/download/` and the networking layer in
`src/main/network/`.

### Multi-network design

- Interfaces come from `os.networkInterfaces()`, then macOS `networksetup`,
  Windows `Get-NetAdapter`, and Linux adapter metadata.
- Each HTTP stream owns a `StreamConnection` bound to one interface.
- macOS: Node `localAddress` is treated as sufficient for routing.
- Linux: `SO_BINDTODEVICE` on an unprivileged socket (kernel 5.7+).
- Windows: `IP_UNICAST_IF` / `IPV6_UNICAST_IF` via koffi, then Node adopts the
  socket through an internal `tcp_wrap` handle. That path is Electron-specific.
- Happy Eyeballs races routes on one interface (RFC 8305).
- Proxy tunnels are also bound to the chosen interface.

### Download engine

- HTTP range downloads split into planned blocks (default max 8 MiB).
- Streams pull the next waiting block. Faster networks take more blocks.
- Near the end, idle streams may hedge a slow block (duplicate fetch) or split
  the remaining range.
- Concurrency starts at 8 streams per network and may double to 32, unless the
  server refuses extra connections or the disk falls behind.
- Torrents distribute peers across selected networks.
- Usenet NZB and Telegram downloads are also interface-aware.
- Pause/resume, schedules, per-network speed and data limits, browser bridge.

### Limitations for Conflux

- Production depends on Electron and Node.js, which this project forbids.
- Windows device binding uses private Node APIs.
- Hedge racing writes the same bytes twice. The brief asks to avoid redundant
  downloads.
- Interface monitor polls every second.
- Crash reporting uses Sentry. The brief requires no telemetry.
- Planned fixed blocks are weaker than Prism-style midpoint splitting when one
  connection is much slower than the others.

### What we take as design knowledge, not code

- Bind each connection to a real OS interface, not only to a source address on
  Windows and Linux.
- Label USB tethering separately from Wi-Fi and Ethernet.
- Warn that two adapters on the same router do not add WAN bandwidth.
- Allow enabling and disabling networks during a download.
- Per-interface speed limits and data allowances.

## Prism

### What it is

Rust workspace with a Tauri 2 shell, React UI, SQLite, native-messaging host,
and a configurable test server. This stack matches the Conflux brief.

### Download engine (`crates/prism-engine`)

- Probe with `GET` + `Range: bytes=0-`. A `206` proves range support and becomes
  worker 0's stream.
- Dynamic segmentation: an idle worker splits the largest remaining owned range
  at a 4 KiB-aligned midpoint.
- Optional tail racing when a remainder cannot be split.
- One HTTP/1.1 client per worker so each segment is a separate TCP connection.
- Positional writes into a preallocated part file. No final assemble/copy.
- Resume validates ETag, Last-Modified, and size with `If-Range`.
- Checkpoint after `fsync`, so persisted state never claims unwritten bytes.
- Host connection limits, exponential backoff, token-bucket speed limits.
- FTP/FTPS, HLS, DASH, optional checksums.
- TLS uses rustls and the platform verifier. Certificate checks stay on.

### Application core

- SQLite WAL, queues, scheduler, categories, clipboard monitor, grabber.
- librqbit for BitTorrent.
- yt-dlp + FFmpeg as managed subprocesses.
- Loopback IPC with a bearer token for the browser host.

### Limitations for Conflux

- No multi-interface bind or bandwidth aggregation.
- Prism's UI language is liquid-glass. The Conflux brief asks for a different
  original visual direction.
- Tail racing is a deliberate Prism choice; Conflux prefers split-only
  rebalancing unless a later measurement shows a remaining tail problem.

### What we take as design knowledge, not code

- Rust engine crate with no UI dependency.
- Midpoint work stealing so every connection stays busy.
- Direct positional writes and crash-safe checkpoints.
- Server-aware connection counts.
- Tauri 2 + React as the later desktop shell.
- A local test server with throttle, drops, and range toggles.

## Legal and technical reuse decision

| Component | Reuse? | Reason |
| --- | --- | --- |
| Plexo TypeScript engine | No | Electron/Node runtime; brief requires Rust. |
| Plexo Windows `tcp_wrap` bind | No | Private Node API. Reimplement with Winsock. |
| Plexo UI | No | Different product and visual direction. |
| Prism engine source | Not in v1 | MIT would allow it, but Conflux needs interface-bound sockets inside the HTTP stack. A thin wrap of Prism would still be single-path. |
| Prism Tauri patterns | Later, independently | Same public stack, original UI and IPC. |
| Algorithm ideas | Yes | Documented, reimplemented. |

## Platform networking challenges

### macOS (first target)

- Source-address `bind()` often selects the interface that owns that address.
  It is not a complete pin. Conflux also sets `IP_BOUND_IF` / `IPV6_BOUND_IF`.
- Device names (`en0`) are opaque. Hardware port names come from
  `networksetup -listallhardwareports`.
- Android USB tethering needs a userspace RNDIS helper; macOS has no inbox
  driver. iPhone USB appears as its own adapter when enabled.
- `utun*` interfaces are common even without a user VPN (system network
  extensions). Treating every `utun` as a WAN path would be wrong. Treating
  every `utun` default route as a leak risk is also wrong without checking
  whether IPv4 default traffic actually leaves through it.
- Local delivery to the machine's own LAN address is routed through `lo0`.
  A bind test against the host's own address does not prove WAN egress.

### Windows (later)

- Source bind does not pin the outgoing adapter. Use `IP_UNICAST_IF`.
- Windows may disable Wi-Fi when Ethernet connects. Simultaneous adapters need
  an OS policy change, which the UI must explain.
- Adapter identity should use LUID / interface index, not a transient name.

### Linux (later)

- `SO_BINDTODEVICE` needs kernel 5.7+ for unprivileged use. Older kernels fall
  back to source bind and must report reduced isolation.
- Predictable names (`wlp*`, `enx*`) help classification.

### Shared across platforms

- Two interfaces that share one upstream cannot add WAN throughput.
- A VPN default route plus a bind to a physical NIC can leak around the VPN.
  Default policy: if the IPv4 default route is a tunnel, do not send download
  traffic out physical interfaces unless the user opts in.
- Metered USB tethers need explicit consent.
- DNS must follow the same path as the connection, or a lookup can leak.
- Servers that pin a session to one client IP will reject a second public
  address. Detect that and fall back to one interface.
- TLS verification stays on for every interface.

## Current machine during this audit

Observed on the development MacBook:

- WAN IPv4: `en0` `192.168.86.156`, default gateway `192.168.86.1`
- Loopback: `lo0`
- `utun0`–`utun3` up with link-local IPv6 only
- IPv6 default routes currently point at those `utun` devices
- No second physical WAN adapter was present

A real dual-WAN speedup cannot be measured on this machine until a second
independent uplink is attached. Tests must report that limitation instead of
inventing a combined Mbps figure.
