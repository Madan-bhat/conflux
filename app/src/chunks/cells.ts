import { isActive } from "../format";
import type { IfaceProgress, Job } from "../types";

export type CellState = "pending" | "active" | "done" | "retry";

export interface CellInfo {
  index: number;
  start: number;
  end: number;
  state: CellState;
  written: number;
}

export function cellInfo(job: Job, index: number, cells: number): CellInfo {
  const total = job.total ?? 0;
  const start = total ? (index / cells) * total : 0;
  const end = total ? ((index + 1) / cells) * total : 0;
  return {
    index,
    start,
    end,
    state: cellState(job, index, cells),
    written: cellWritten(job, start, end),
  };
}

export function cellState(job: Job, index: number, cells: number): CellState {
  const total = job.total ?? 0;
  if (!total) return "pending";
  const start = (index / cells) * total;
  const end = ((index + 1) / cells) * total;
  const segs = job.segments ?? [];
  if (
    job.state === "failed" &&
    segs.some(([s, pos, e]) => pos > s && pos < e && e > start && s < end)
  ) {
    return "retry";
  }
  let covered = 0;
  let headInCell = false;
  for (const [s, pos, e] of segs) {
    const overlapStart = Math.max(s, start);
    const overlapEnd = Math.min(e, end);
    if (overlapEnd <= overlapStart) continue;
    covered += Math.max(0, Math.min(pos, overlapEnd) - overlapStart);
    if (pos >= start && pos < end && pos >= s && pos < e) headInCell = true;
  }
  if (segs.length === 0) {
    const filled = (job.downloaded / total) * cells;
    if (index + 1 <= filled) return "done";
    if (isActive(job) && index < filled) return "active";
    return "pending";
  }
  if (covered >= end - start - 1) return "done";
  if (isActive(job) && (headInCell || covered > 0)) return "active";
  return "pending";
}

function cellWritten(job: Job, start: number, end: number): number {
  const segs = job.segments ?? [];
  if (segs.length === 0) {
    return Math.max(0, Math.min(job.downloaded, end) - start);
  }
  let covered = 0;
  for (const [s, pos, e] of segs) {
    const overlapStart = Math.max(s, start);
    const overlapEnd = Math.min(e, end);
    if (overlapEnd <= overlapStart) continue;
    covered += Math.max(0, Math.min(pos, overlapEnd) - overlapStart);
  }
  return covered;
}

export function countsFor(job: Job, cells: number): Record<CellState, number> {
  const counts: Record<CellState, number> = { pending: 0, active: 0, done: 0, retry: 0 };
  for (let i = 0; i < cells; i += 1) counts[cellState(job, i, cells)] += 1;
  return counts;
}

export function soleOwner(job: Job): IfaceProgress | null {
  const ifaces = job.iface ?? [];
  return ifaces.length === 1 ? ifaces[0] : null;
}

export const CHUNK_COLORS = {
  pending: "#27272A",
  done: "#D4D4D8",
  fresh: "#FAFAFA",
  active: "#FAFAFA",
  wifi: "#93B4E8",
  ethernet: "#A6D4BC",
  usb: "#B9A7E8",
  extra: "#94A3B8",
  retry: "#E58B8B",
} as const;

export function hexEnd(total: number): string {
  if (!total) return "0x00000000";
  return `0x${Math.max(0, total - 1).toString(16).toUpperCase().padStart(8, "0")}`;
}
