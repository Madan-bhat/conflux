# Measured results

Date: 2026-12-22
Machine: Apple Silicon Mac, one WAN IPv4 interface (`en0`, Wi-Fi, `192.168.86.156`)
Build: debug (`cargo build`), not a release profile

These numbers are from this machine only. They are not a substitute for the
later aria2 / Plexo / Prism comparison.

## Integrity

`cargo test --workspace` passed:

- 6 engine unit tests
- 2 interface-bind tests
- 4 download integration tests (single connection, 8-way split, no-range
  fallback, resume)

Every completed download in those tests matched the origin SHA-256.

## Local origin, per-connection throttle

Origin: `conflux-testserver --size 4M --throttle 512K --seed 11`
Interface: `lo0`
File size: 4,194,304 bytes
SHA-256 of both outputs:
`2c4118941080a7696c78fbc3e3e51f7a5603d257ea32f747bcb231c229adba62`

| Mode | Wall time | Reported rate |
| --- | --- | --- |
| 1 connection | 8.88 s | 0.45 MiB/s |
| 8 connections | 1.33 s | 3.01 MiB/s |

The origin throttles each TCP connection to 512 KiB/s. Eight connections
finished sooner on this run. That is a multi-connection result on one
interface, not a multi-WAN result.

## Interface bind

- `lo0` connection to `127.0.0.1` used source address `127.0.0.1`
- `en0` connection to `192.168.86.156` used source address `192.168.86.156`
- Download of 1 MiB from `http://192.168.86.156:18766/file` on `en0` matched
  origin SHA-256 `37705764b5fe45c32e66c7652934489ed4dc56e2e2a0b24d2705f6790a0d962a`
  in 0.31 s

## Two named interfaces on a loopback URL

Command used `--interfaces lo0,en0` against `http://127.0.0.1:18766/file`.

Measured contribution:

- `lo0`: 524,288 bytes
- Wi-Fi (`en0`): 524,288 bytes
- Output hash matched the origin

macOS delivered the `en0`-pinned sockets to the local listener. Both named
interfaces carried bytes, and the file was intact. This run does **not**
show two independent internet uplinks, and it does **not** show a WAN
speedup. No second physical WAN adapter was attached.

## Not measured yet

- Dual-WAN throughput with USB tethering or a second ISP path
- aria2, Plexo, and Prism under the same origin
- Release-build CPU and memory on an 8 GB M1
- HTTPS against a public origin
