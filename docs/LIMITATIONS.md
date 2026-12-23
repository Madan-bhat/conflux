# Limitations

This file records what Conflux does not yet do, and what physics or the
current machine prevent. It is part of the product, not an apology.

## Hardware on the first development Mac

At audit time the Mac had one WAN IPv4 interface (`en0`) and loopback.
Dual-WAN aggregation cannot be measured until a second independent uplink is
connected (for example USB tethering with its own cellular path). Tests must
not print a combined Mbps figure for that case.

macOS can deliver an `en0`-pinned socket to a listener on `127.0.0.1`. A
loopback URL that shows bytes on both `lo0` and `en0` proves scheduler
assignment and file integrity. It does not prove two internet paths.

Two interfaces on the same home router still share one WAN. The UI must say
that clearly.

## Engine (current)

- HTTP, HTTPS, magnet links, and `.torrent` files are supported. FTP, HLS, and
  DASH are not.
- Torrent downloads fetch the file as pieces. Those pieces are published as
  the same chunk ranges the HTTP engine uses, so the chunk map can show which
  pieces are already on disk.
- A torrent session binds to one network device. HTTP downloads can split
  chunks across selected interfaces; torrents currently cannot. The first
  torrent started in a session chooses that device for later torrents until
  the app restarts.
- librqbit does not publish which pieces are in flight. The live chunk map
  therefore shows finished pieces. Pieces still being fetched stay pending
  until their hash checks out.
- DNS is not yet bound to the download interface.
- macOS interface bind is implemented. Linux and Windows bind paths are
  compiled as stubs that return a clear error until those ports land.
- Tail racing is omitted on purpose. A slow remainder is split when another
  worker is free. If every worker is busy, the last remainder waits.
- The desktop UI is a Tauri window over the engine. The browser extension is
  not started. The window can start more than one download at once; it does
  not yet keep a single-file queue.
- Benchmarks against aria2, Plexo, and Prism are not claimed until they are
  run.

## Platform

- Android USB tethering on macOS needs a separate RNDIS helper.
- Windows simultaneous Wi-Fi + Ethernet can be blocked by OS policy.
- Linux `SO_BINDTODEVICE` is unavailable on kernels before 5.7 without extra
  privilege.
