import { isActive, jobActiveTone, percent } from "../format";
import type { Job, Network } from "../types";

const ACTIVE_COLOR = {
  wifi: "var(--wifi)",
  ethernet: "var(--ethernet)",
  usb: "var(--usb)",
  extra: "var(--primary)",
} as const;

export function ChunkStrip({
  job,
  networks = [],
  tall,
}: {
  job: Job;
  networks?: Network[];
  tall?: boolean;
}) {
  const total = job.total ?? 0;
  const segs = job.segments ?? [];
  const running = isActive(job);
  const activeColor = running ? ACTIVE_COLOR[jobActiveTone(job, networks)] : "var(--text-tertiary)";
  const doneColor =
    job.state === "completed"
      ? "var(--success)"
      : job.state === "failed"
        ? "var(--error)"
        : running
          ? "var(--chunk-done)"
          : "var(--text-tertiary)";

  return (
    <div className={tall ? "chunk-bar tall" : "chunk-bar"} aria-label="Download progress">
      {total > 0 &&
        segs.length > 0 &&
        segs.map(([start, pos, end], index) => {
          const left = (start / total) * 100;
          const width = Math.max(((end - start) / total) * 100, 0.35);
          const fill = end > start ? ((pos - start) / (end - start)) * 100 : 0;
          const live = running && pos > start && pos < end;
          const color = live ? activeColor : doneColor;
          return (
            <span key={`${start}-${index}`} className="chunk-seg" style={{ left: `${left}%`, width: `${width}%` }}>
              {fill > 0 && <i style={{ width: `${Math.min(100, Math.max(0, fill))}%`, background: color }} />}
            </span>
          );
        })}
      {total > 0 && segs.length === 0 && (
        <span className="chunk-seg" style={{ left: 0, width: "100%" }}>
          <i
            style={{
              width: `${percent(job)}%`,
              background: doneColor,
            }}
          />
        </span>
      )}
    </div>
  );
}
