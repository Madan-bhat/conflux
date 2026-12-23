# Scheduling algorithm

## Inputs

For each enabled interface `i` the scheduler keeps:

- `bps_i`: EWMA of payload bytes per second
- `rtt_i`: EWMA of TCP+TLS connect time
- `fail_i`: recent failure score
- `limit_i`: user bytes/s cap, or unlimited
- `metered_i` and consent flag
- `alive_i`

For the origin:

- observed connection ceiling
- single-path flag
- range support

## Worker budget

```
usable = interfaces that are alive, selected, and (unmetered or consented)
if origin is single-path:
    usable = { best usable interface by bps, then rtt }

floor = 64 KiB/s so a new interface still receives a probe worker
weight_i = max(bps_i, floor) / (1 + rtt_i / 200ms) / (1 + fail_i)
budget = min(user_cap, origin_ceiling, 32 unless the user raised it)
n_i = at least 1 if the interface is usable and work remains
then distribute the remaining budget proportional to weight_i
```

A newly enabled interface starts with one worker and a conservative floor
until it has delivered bytes.

## Work assignment

Workers are not given fixed slices of the file.

When worker `w` on interface `i` is idle it calls `acquire`:

1. Largest unowned remainder
2. Else split the largest owned remainder at the 4 KiB-aligned midpoint
3. Else wait until a segment is released or the job ends

Because faster interfaces finish sooner, they call `acquire` more often and
therefore take more bytes. The connection-count share handles the other half
of the balance: a 100 Mbps path is allowed more simultaneous ranges than a
20 Mbps path, up to the origin ceiling.

## Rebalance

Every scheduler tick:

- Recompute `n_i`
- Spawn workers on interfaces below target
- Ask surplus workers to retire after their current range
- If an interface is disabled or dead, abort its workers and release segments

No tick copies bytes. Rebalance only changes ownership of unfinished ranges.

## Backoff

On timeout, reset, `5xx`, `429`:

```
delay = min(30s, 0.5s * 2^attempt) * (0.8 .. 1.2 jitter)
```

`Retry-After` wins when present, capped at 60 s.

A worker that made progress retries immediately once, then backs off if it
fails again.

## What the scheduler will not do

- It will not invent throughput for an idle interface.
- It will not send a metered interface traffic without consent.
- It will not keep a second public path after the origin has shown it accepts
  only one client address.
- It will not race two workers over the same unfinished range.
